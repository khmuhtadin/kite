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
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| panic!("providers.json: {e}")),
        Err(_) => Vec::new(),
    }
}

fn store(list: &[Provider]) {
    std::fs::write(path(), serde_json::to_string_pretty(list).unwrap()).unwrap();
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
