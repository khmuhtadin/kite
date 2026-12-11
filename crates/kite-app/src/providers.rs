//! OpenAI-compatible providers: `providers.json` (name, base URL, model) and
//! each API key in the macOS Keychain (Security.framework, service "Kite"; the
//! key never goes through argv).
use security_framework::passwords;
use serde::{Deserialize, Serialize};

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
}

pub fn key(name: &str) -> Option<String> {
    let bytes = passwords::get_generic_password(SERVICE, name).ok()?;
    String::from_utf8(bytes).ok()
}
