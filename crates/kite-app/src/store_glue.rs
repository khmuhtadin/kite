//! kite.db (`kite_store`): history, the tab session, chats. One connection
//! behind a lock, used from the main thread and agent threads.
use kite_store::Store;
use serde_json::Value;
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

/// A page's title changed after its visit was recorded.
pub fn visit_title(url: &str, title: &str) {
    if url.starts_with("http") && !title.is_empty() {
        with(|s| s.set_visit_title(url, title));
    }
}

/// The open tabs, spaces, folders and archive, to reopen at the next launch
/// (tabs.rs keeps `SESSION` current).
pub fn save_session() {
    if !crate::tabs::RESTORED.load(std::sync::atomic::Ordering::Acquire) {
        return;
    }
    let session = crate::tabs::SESSION.lock().unwrap().clone();
    let mut last = SAVED.lock().unwrap();
    if !session.is_null() && *last != session {
        if with(|s| s.save_session(&session)).is_some() {
            *last = session;
        }
    }
}

/// The session last written: the timer only writes when it changed.
static SAVED: std::sync::Mutex<Value> = std::sync::Mutex::new(Value::Null);

/// Saves the session every 15 s while Kite runs, so a crash loses at most that much.
pub fn start_session_timer() {
    crate::engine::run_after(std::time::Duration::from_secs(15), || {
        save_session();
        start_session_timer();
    });
}

/// What `save_session` saved (Null: nothing yet).
pub fn saved_session() -> Value {
    with(|s| s.load_session()).flatten().unwrap_or(Value::Null)
}
