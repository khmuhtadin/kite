//! Memory in Settings: list, search, add, edit and delete kite.db memory notes (`kite.memory`).
use crate::{agent_runner, store_glue};
use serde_json::{json, Value as Json};
use std::sync::Mutex;

/// The last `memory_list` query: edits republish the same view.
static QUERY: Mutex<String> = Mutex::new(String::new());

/// `memory_list` arg: string? (search words; nil or "" = newest first).
pub fn list(query: Option<&str>) {
    if let Some(q) = query {
        *QUERY.lock().unwrap() = q.to_string();
    }
    publish();
}

pub fn add(text: &str, tags: &str) {
    if !text.trim().is_empty() {
        store_glue::with(|s| s.memory_write(text.trim(), tags.trim()));
    }
    publish();
}

pub fn edit(id: i64, text: &str, tags: &str) {
    store_glue::with(|s| s.memory_update(id, text.trim(), tags.trim()));
    publish();
}

pub fn delete(id: i64) {
    store_glue::with(|s| s.memory_delete(id));
    publish();
}

fn publish() {
    let q = QUERY.lock().unwrap().clone();
    let found = store_glue::with(|s| if q.trim().is_empty() { s.memory_list(500) } else { s.memory_search(&q, 200) }).unwrap_or_default();
    let list: Vec<Json> = found.iter().map(|m| json!({"id": m.id, "text": m.text, "tags": m.tags, "created": m.created_at})).collect();
    agent_runner::set_shared("kite.memory", json!({"query": q, "entries": list}));
}
