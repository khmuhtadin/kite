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

#[path = "provider_check.rs"]
mod provider_check;
pub(crate) use provider_check::{prepare_check, CheckStatus};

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

// Keep the existing service and account, but store the approved endpoint *with* each
// new key. Editing providers.json must not move it. A NUL prefix cannot be a bearer token.
const BOUND_KEY: &[u8] = b"\0Kite.Provider.1\0";
const NOT_FOUND: i32 = -25300; // errSecItemNotFound; a locked Keychain is NOT an empty one.

fn encode_key(p: &Provider, secret: &str) -> Vec<u8> {
    [BOUND_KEY, p.base_url.trim_end_matches('/').as_bytes(), b"\0", secret.as_bytes()].concat()
}

fn decode_key<'a>(p: &Provider, bytes: &'a [u8]) -> Option<&'a str> {
    let raw = if let Some(bound) = bytes.strip_prefix(BOUND_KEY) {
        bound.strip_prefix(p.base_url.trim_end_matches('/').as_bytes())?.strip_prefix(b"\0")?
    } else {
        // Pre-binding items remain usable. Never change the endpoint under an existing key.
        bytes
    };
    std::str::from_utf8(raw).ok().filter(|s| !s.is_empty() && !s.contains('\0'))
}

fn store_key(p: &Provider, secret: &str) -> bool {
    if p.base_url.contains('\0') || p.name.contains('\0') || secret.is_empty() || secret.contains('\0') {
        return false;
    }
    let mut bytes = encode_key(p, secret);
    let written = passwords::set_generic_password(SERVICE, &p.name, &bytes).is_ok();
    bytes.fill(0);
    std::hint::black_box(&bytes);
    written
}

fn read_key(p: &Provider) -> Option<String> {
    let mut bytes = passwords::get_generic_password(SERVICE, &p.name).ok()?;
    let key = decode_key(p, &bytes).map(String::from);
    bytes.fill(0);
    std::hint::black_box(&bytes);
    key
}

// Duplicate names are ambiguous: never authorize or resolve a secret for them.
fn registered(list: &[Provider], name: &str) -> Option<Provider> {
    let mut matches = list.iter().filter(|p| p.name == name);
    let p = matches.next()?;
    matches.next().is_none().then(|| p.clone())
}

pub fn save(p: Provider, api_key: Option<&str>) -> bool {
    let mut state = REGISTRY.lock().unwrap();
    let mut list = load();
    let same = registered(&list, &p.name).is_some_and(|old| old.base_url.trim_end_matches('/') == p.base_url.trim_end_matches('/'));
    let new_key = api_key.filter(|k| !k.is_empty());
    if let Some(key) = new_key {
        if !store_key(&p, key) {
            return false;
        }
    } else if !same && !matches!(passwords::get_generic_password(SERVICE, &p.name), Err(e) if e.code() == NOT_FOUND) {
        // A name is not authorization to send an existing secret to a different endpoint.
        return false;
    }
    if !same || new_key.is_some() {
        state.lists.remove(&p.name);
    }
    list.retain(|x| x.name != p.name);
    list.push(p);
    store(&list);
    state.version += 1;
    true
}

pub fn remove(name: &str) {
    let mut state = REGISTRY.lock().unwrap();
    let mut list = load();
    list.retain(|x| x.name != name);
    store(&list);
    let _ = passwords::delete_generic_password(SERVICE, name);
    state.lists.remove(name);
    state.version += 1;
}

pub fn key(name: &str) -> Option<String> {
    let _guard = REGISTRY.lock().unwrap();
    read_key(&registered(&load(), name)?)
}

/// Only give a chat the key paired with the endpoint it actually intends to call.
pub(crate) fn key_for(p: &Provider) -> Option<String> {
    let _guard = REGISTRY.lock().unwrap();
    let current = registered(&load(), &p.name)?;
    if current.base_url != p.base_url || current.model != p.model {
        return None;
    }
    read_key(&current)
}

/// Keep the last successful list while refreshing. A superseded request must never
/// repopulate a removed provider or replace the list for a new endpoint or key.
#[derive(Default)]
struct Cached {
    request: Arc<()>,
    models: Vec<AgentModel>,
}

// One generation for the local registry, not the downloaded model catalog. A change
// invalidates pending approvals, including remove/re-add of an identical registration.
struct Registry {
    version: u64,
    lists: BTreeMap<String, Cached>,
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry { version: 1, lists: BTreeMap::new() });

pub fn listed(name: &str) -> bool {
    REGISTRY.lock().unwrap().lists.get(name).is_some_and(|c| !c.models.is_empty())
}

/// Provider `name`'s models: its saved model first, then the rest of its fetched list.
pub fn models(name: &str) -> Vec<AgentModel> {
    let Some(p) = load().into_iter().find(|p| p.name == name) else {
        return Vec::new();
    };
    let list = REGISTRY.lock().unwrap().lists.get(name).map(|c| c.models.clone()).unwrap_or_default();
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
        let mut state = REGISTRY.lock().unwrap();
        let Some(p) = registered(&load(), name) else { return };
        state.lists.entry(name.into()).or_default().request = request.clone();
        let token = read_key(&p);
        (p.base_url, token)
    };
    match fetch(&url, token.as_deref()) {
        Ok(list) => {
            if let Some(c) = REGISTRY.lock().unwrap().lists.get_mut(name).filter(|c| Arc::ptr_eq(&c.request, &request)) {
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
        let mut value = ureq::http::HeaderValue::from_str(&format!("Bearer {k}")).map_err(|_| anyhow::anyhow!("invalid provider credential"))?;
        value.set_sensitive(true);
        req = req.header("Authorization", value);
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
    fn a_bound_key_cannot_follow_an_edited_endpoint() {
        let p = Provider { name: "OpenAI".into(), base_url: "https://api.openai.com/v1".into(), model: "model".into() };
        let bytes = encode_key(&p, "fake-credential");
        assert_eq!(decode_key(&p, &bytes), Some("fake-credential"));
        assert_eq!(decode_key(&p, b"legacy-fixture"), Some("legacy-fixture"));
        for url in ["https://api.openai.com", "https://api.openai.com/v12", "https://api.openai.com/v1/other", "https://example.invalid/v1"] {
            let changed = Provider { base_url: url.into(), ..p.clone() };
            assert_eq!(decode_key(&changed, &bytes), None);
        }
        assert!(registered(&[p.clone(), p], "OpenAI").is_none());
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
