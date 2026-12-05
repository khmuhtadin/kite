//! kite.db (`kite_store`): history, the tab session, chats. One connection
//! behind a lock, used from the main thread and agent threads.
use kite_store::Store;
use serde_json::{json, Value};
use std::{path::Path, sync::Mutex};

static STORE: Mutex<Option<Store>> = Mutex::new(None);

pub fn open(path: &Path) {
    let store = Store::open(path).unwrap_or_else(|e| panic!("cannot open {}: {e}", path.display()));
    *STORE.lock().unwrap() = Some(store);
}

/// Run `f` on the store; errors are logged and give None.
pub fn with<R>(f: impl FnOnce(&Store) -> anyhow::Result<R>) -> Option<R> {
    let guard = STORE.lock().unwrap();
    match f(guard.as_ref()?) {
        Ok(r) => Some(r),
        Err(e) => {
            eprintln!("kite: store: {e:#}");
            None
        }
    }
}

/// `with` for the calls that need `&mut Store` (imports, in one transaction).
pub fn with_mut<R>(f: impl FnOnce(&mut Store) -> anyhow::Result<R>) -> Option<R> {
    let mut guard = STORE.lock().unwrap();
    match f(guard.as_mut()?) {
        Ok(r) => Some(r),
        Err(e) => {
            eprintln!("kite: store: {e:#}");
            None
        }
    }
}

/// A committed navigation (the page finished loading).
pub fn visit(url: &str, title: &str) {
    if url.starts_with("http") {
        with(|s| s.add_visit(url, title));
    }
}

/// The open tabs, to reopen at the next launch.
pub fn save_session() {
    let tabs = crate::tabs::SNAPSHOT.lock().unwrap().clone();
    let urls: Vec<&str> = tabs.iter().map(|t| t.url.as_str()).collect();
    let active = tabs.iter().position(|t| t.active).unwrap_or(0);
    with(|s| s.save_session(&json!({"tabs": urls, "active": active})));
}

/// The saved tabs (URLs) and which one was active.
pub fn saved_session() -> (Vec<String>, usize) {
    let v = with(|s| s.load_session()).flatten().unwrap_or(Value::Null);
    let urls = v["tabs"].as_array().into_iter().flatten().filter_map(|u| u.as_str().map(String::from)).collect();
    (urls, v["active"].as_u64().unwrap_or(0) as usize)
}

/// kite-mcp's `memory_search` / `memory_write` on kite.db.
pub struct KiteMemory;

impl kite_mcp::Memory for KiteMemory {
    fn search(&self, query: &str) -> anyhow::Result<Vec<(String, String)>> {
        let found = with(|s| s.memory_search(query, 20)).ok_or_else(|| anyhow::anyhow!("memory search failed"))?;
        Ok(found.into_iter().map(|m| (m.text, m.tags)).collect())
    }

    fn write(&self, text: &str, tags: &str) -> anyhow::Result<()> {
        with(|s| s.memory_write(text, tags)).ok_or_else(|| anyhow::anyhow!("memory write failed"))?;
        Ok(())
    }
}
