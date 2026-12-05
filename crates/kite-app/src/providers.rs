//! OpenAI-compatible providers: `providers.json` (name, base URL, model) and
//! each API key in the macOS Keychain (`security`, service "Kite").
use serde::{Deserialize, Serialize};
use std::process::{Command, Stdio};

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
        let ok = Command::new("/usr/bin/security")
            .args(["add-generic-password", "-U", "-s", SERVICE, "-a", &p.name, "-w", key])
            .stdout(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            eprintln!("kite: could not save the key for {} in the Keychain", p.name);
        }
    }
    list.push(p);
    store(&list);
}

pub fn remove(name: &str) {
    let mut list = load();
    list.retain(|x| x.name != name);
    store(&list);
    let _ = Command::new("/usr/bin/security")
        .args(["delete-generic-password", "-s", SERVICE, "-a", name])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

pub fn key(name: &str) -> Option<String> {
    let out = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-s", SERVICE, "-a", name, "-w"])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string())
}
