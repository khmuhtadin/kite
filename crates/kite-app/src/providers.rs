//! OpenAI-compatible providers: `providers.json` (name, base URL, model) and
//! each API key in the macOS Keychain (Security.framework, service "Kite"; the
//! key never goes through argv). Each provider's `/models` list is cached in memory.
use kite_agents::AgentModel;
use security_framework::passwords;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Serialize, Deserialize)]
pub struct Provider {
    pub name: String,
    pub base_url: String,
    pub model: String,
}

const SERVICE: &str = "Kite";

fn path() -> std::path::PathBuf {
    crate::data_dir().join("providers.json")
}

pub fn load() -> Vec<Provider> {
    match std::fs::read_to_string(path()) {
        // Damaged: kept aside as providers.json.bad; the API keys stay in the Keychain.
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            eprintln!("kite: providers.json: {e}, moved to providers.json.bad");
            let _ = std::fs::rename(path(), path().with_extension("json.bad"));
            Vec::new()
        }),
        Err(_) => Vec::new(),
    }
}

/// Written whole or not at all (a temporary file, then a rename): a half-written file would stop Kite from starting.
fn store(list: &[Provider]) {
    let tmp = path().with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(list).unwrap()).unwrap();
    std::fs::rename(&tmp, path()).unwrap();
}

pub fn save(p: Provider, api_key: Option<&str>) -> bool {
    let mut lists = LISTS.lock().unwrap();
    let mut list = load();
    let changed = !list.iter().any(|old| old.name == p.name && old.base_url.trim_end_matches('/') == p.base_url.trim_end_matches('/'));
    if let Some(key) = api_key.filter(|k| !k.is_empty()) {
        if let Err(e) = passwords::set_generic_password(SERVICE, &p.name, key.as_bytes()) {
            eprintln!("kite: could not save the key for {} in the Keychain: {e}", p.name);
            return false;
        }
        lists.remove(&p.name);
    } else if changed && key(&p.name).is_some() {
        // A name is not authorization to send an existing secret to a different endpoint.
        return false;
    }
    if changed {
        lists.remove(&p.name);
    }
    list.retain(|x| x.name != p.name);
    list.push(p);
    store(&list);
    true
}

pub fn remove(name: &str) {
    let mut lists = LISTS.lock().unwrap();
    let mut list = load();
    list.retain(|x| x.name != name);
    store(&list);
    let _ = passwords::delete_generic_password(SERVICE, name);
    lists.remove(name);
}

pub fn key(name: &str) -> Option<String> {
    let bytes = passwords::get_generic_password(SERVICE, name).ok()?;
    String::from_utf8(bytes).ok()
}

/// Keep the last successful list while refreshing. A superseded request must never
/// repopulate a removed provider or replace the list for a new endpoint or key.
#[derive(Default)]
struct Cached {
    request: Arc<()>,
    models: Vec<AgentModel>,
}

static LISTS: Mutex<BTreeMap<String, Cached>> = Mutex::new(BTreeMap::new());

pub fn listed(name: &str) -> bool {
    LISTS.lock().unwrap().get(name).is_some_and(|c| !c.models.is_empty())
}

/// Provider `name`'s models: its saved model first, then the rest of its fetched list.
pub fn models(name: &str) -> Vec<AgentModel> {
    let Some(p) = load().into_iter().find(|p| p.name == name) else {
        return Vec::new();
    };
    let list = LISTS.lock().unwrap().get(name).map(|c| c.models.clone()).unwrap_or_default();
    with_default(&p.model, list)
}

fn with_default(model: &str, list: Vec<AgentModel>) -> Vec<AgentModel> {
    let first = list.iter().find(|m| m.id == model).cloned().unwrap_or(AgentModel { id: model.into(), name: model.into() });
    let mut out = vec![first];
    out.extend(list.into_iter().filter(|m| m.id != model));
    out
}

/// Fetch provider `name`'s `/models` into the cache (blocking, up to 10 s: call it off the main thread).
pub fn refresh(name: &str) {
    let request = Arc::new(());
    let (url, token) = {
        let mut lists = LISTS.lock().unwrap();
        let Some(p) = load().into_iter().find(|p| p.name == name) else { return };
        lists.entry(name.into()).or_default().request = request.clone();
        (p.base_url, key(name))
    };
    match fetch(&url, token.as_deref()) {
        Ok(list) => {
            if let Some(c) = LISTS.lock().unwrap().get_mut(name).filter(|c| Arc::ptr_eq(&c.request, &request)) {
                c.models = list;
            }
        }
        Err(e) => eprintln!("kite: models of {name}: {e:#}"),
    }
}

/// `refresh` every saved provider, one after another.
pub fn refresh_all() {
    for p in load() {
        refresh(&p.name);
    }
}

/// `GET {base_url}/models` (OpenAI-compatible), the key as a bearer token when there is one.
fn fetch(base_url: &str, api_key: Option<&str>) -> anyhow::Result<Vec<AgentModel>> {
    let url = format!("{}/models", base_url.trim_end_matches('/'));
    let http: ureq::Agent =
        ureq::Agent::config_builder().http_status_as_error(false).max_redirects(0).timeout_global(Some(Duration::from_secs(10))).build().into();
    let mut req = http.get(&url);
    if let Some(k) = api_key {
        req = req.header("Authorization", &format!("Bearer {k}"));
    }
    let resp = req.call()?;
    let status = resp.status();
    if !status.is_success() {
        // Do not log response bodies, which can echo credentials.
        anyhow::bail!("model list returned {status}");
    }
    let text = resp.into_body().read_to_string()?;
    let gemini = base_url.starts_with("https://generativelanguage.googleapis.com/");
    Ok(parse(&serde_json::from_str(&text)?, gemini))
}

/// A `/models` reply's `data: [{id, name?}]`, in its order. Gemini's ids come as `models/<id>`; chat takes the bare id.
fn parse(v: &Value, gemini: bool) -> Vec<AgentModel> {
    let mut seen = HashSet::new();
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let raw = m["id"].as_str()?.trim();
            let id = if gemini { raw.strip_prefix("models/").unwrap_or(raw) } else { raw };
            if id.is_empty() || !seen.insert(id) {
                return None;
            }
            let name = m["name"].as_str().or_else(|| m["display_name"].as_str()).filter(|n| !n.trim().is_empty()).unwrap_or(id);
            Some(AgentModel { id: id.into(), name: name.into() })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: &str, name: &str) -> AgentModel {
        AgentModel { id: id.into(), name: name.into() }
    }

    #[test]
    fn parse_models_reply() {
        let v: Value = serde_json::from_str(
            r#"{"object":"list","data":[{"id":"gpt-6.2-sol","object":"model"},{"id":"anthropic/claude-sonnet-5.5","name":"Anthropic: Claude Sonnet 5.5"},{"id":"models/gemini-4-hydrogen"},{"object":"model"}]}"#,
        )
        .unwrap();
        let want = [m("gpt-6.2-sol", "gpt-6.2-sol"), m("anthropic/claude-sonnet-5.5", "Anthropic: Claude Sonnet 5.5"), m("gemini-4-hydrogen", "gemini-4-hydrogen")];
        assert_eq!(parse(&v, true), want);
        assert_eq!(parse(&v, false)[2].id, "models/gemini-4-hydrogen");
    }

    #[test]
    fn models_endpoint_sends_only_a_bearer_header_and_keeps_exact_ids() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/v1/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let headers: Vec<_> = BufReader::new(&conn).lines().map(Result::unwrap).take_while(|s| !s.is_empty()).collect();
            assert_eq!(headers[0], "GET /v1/models HTTP/1.1");
            assert!(headers.iter().any(|s| s.eq_ignore_ascii_case("Authorization: Bearer fixture")));
            let body = r#"{"data":[{"id":"models/a","display_name":"Alpha"},{"id":"models/a"},{"id":" "},{"id":"b","name":""}]}"#;
            write!(conn, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        assert_eq!(fetch(&base, Some("fixture")).unwrap(), [m("models/a", "Alpha"), m("b", "b")]);
        server.join().unwrap();
    }

    #[test]
    fn saved_model_first() {
        let list = vec![m("a", "A"), m("b", "B"), m("c", "C")];
        assert_eq!(with_default("b", list.clone()), [m("b", "B"), m("a", "A"), m("c", "C")]);
        assert_eq!(with_default("x", list), [m("x", "x"), m("a", "A"), m("b", "B"), m("c", "C")]);
        assert_eq!(with_default("x", Vec::new()), [m("x", "x")]);
    }
}
