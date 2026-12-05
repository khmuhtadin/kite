//! `prefs.json` in the data folder: small UI settings (appearance, shortcut preset, show click
//! target). One JSON object; each set writes the file.
use serde_json::{Map, Value as Json};
use std::sync::Mutex;

static PREFS: Mutex<Option<Map<String, Json>>> = Mutex::new(None);

fn path() -> std::path::PathBuf {
    crate::data_dir().join("prefs.json")
}

fn with<R>(f: impl FnOnce(&mut Map<String, Json>) -> R) -> R {
    let mut guard = PREFS.lock().unwrap();
    let map = guard.get_or_insert_with(|| {
        std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    });
    f(map)
}

/// The saved value, or Null.
pub fn get(key: &str) -> Json {
    with(|m| m.get(key).cloned().unwrap_or(Json::Null))
}

pub fn set(key: &str, value: Json) {
    let text = with(|m| {
        m.insert(key.to_string(), value);
        serde_json::to_string_pretty(m).unwrap()
    });
    if let Err(e) = std::fs::write(path(), text) {
        eprintln!("kite: prefs.json: {e}");
    }
}
