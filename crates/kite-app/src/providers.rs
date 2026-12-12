//! OpenAI-compatible providers: `providers.json` (name, base URL, model) and
//! each API key in the macOS Keychain (Security.framework, service "Kite"; the
//! key never goes through argv). Each provider's `/models` list is cached in memory.
use kite_agents::AgentModel;
use security_framework::passwords;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Mutex;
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

pub fn save(p: Provider, api_key: Option<&str>) {
    let mut list = load();
    list.retain(|x| x.name != p.name);
    if let Some(key) = api_key.filter(|k| !k.is_empty()) {
        if let Err(e) = passwords::set_generic_password(SERVICE, &p.name, key.as_bytes()) {
            eprintln!("kite: could not save the key for {} in the Keychain: {e}", p.name);
        }
    }
    list.push(p);
    store(&list);
}

pub fn remove(name: &str) {
    let mut list = load();
    list.retain(|x| x.name != name);
    store(&list);
    let _ = passwords::delete_generic_password(SERVICE, name);
    LISTS.lock().unwrap().remove(name);
}

pub fn key(name: &str) -> Option<String> {
    let bytes = passwords::get_generic_password(SERVICE, name).ok()?;
    String::from_utf8(bytes).ok()
}

/// Provider name -> its `/models` list, as last fetched.
static LISTS: Mutex<BTreeMap<String, Vec<AgentModel>>> = Mutex::new(BTreeMap::new());

/// Provider `name`'s models: its saved model first, then the rest of its fetched list.
pub fn models(name: &str) -> Vec<AgentModel> {
    let Some(p) = load().into_iter().find(|p| p.name == name) else {
        return Vec::new();
    };
    let list = LISTS.lock().unwrap().get(name).cloned().unwrap_or_default();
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
    let Some(p) = load().into_iter().find(|p| p.name == name) else {
        return;
    };
    match fetch(&p.base_url, key(name).as_deref()) {
        Ok(list) => {
            LISTS.lock().unwrap().insert(p.name, list);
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
        ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(10))).build().into();
    let mut req = http.get(&url);
    if let Some(k) = api_key {
        req = req.header("Authorization", &format!("Bearer {k}"));
    }
    let resp = req.call()?;
    let status = resp.status();
    let text = resp.into_body().read_to_string()?;
    if !status.is_success() {
        anyhow::bail!("{url} {status}: {text}");
    }
    Ok(parse(&serde_json::from_str(&text)?))
}

/// A `/models` reply's `data: [{id, name?}]`, in its order. Gemini's ids come as `models/<id>`; chat takes the bare id.
fn parse(v: &Value) -> Vec<AgentModel> {
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m["id"].as_str()?.trim_start_matches("models/").to_string();
            let name = m["name"].as_str().unwrap_or(&id).to_string();
            Some(AgentModel { id, name })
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
        assert_eq!(parse(&v), want);
    }

    #[test]
    fn saved_model_first() {
        let list = vec![m("a", "A"), m("b", "B"), m("c", "C")];
        assert_eq!(with_default("b", list.clone()), [m("b", "B"), m("a", "A"), m("c", "C")]);
        assert_eq!(with_default("x", list), [m("x", "x"), m("a", "A"), m("b", "B"), m("c", "C")]);
        assert_eq!(with_default("x", Vec::new()), [m("x", "x")]);
    }
}
