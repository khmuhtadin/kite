//! Kite's Bin in Settings (`kite.bin`): what agents deleted, restore it or empty the Bin. Items older
//! than 30 days are purged at launch (and every day Kite stays open). See kite_agents::bin.
use crate::{agent_runner, main_thread};
use kite_agents::bin;
use serde_json::{json, Value as Json};
use std::time::Duration;

pub fn publish() {
    let list: Vec<Json> = bin::list(&bin::root())
        .into_iter()
        .map(|e| {
            let name = std::path::Path::new(&e.original).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            json!({"id": e.id, "name": name, "original": e.original, "deleted_at": e.deleted_at})
        })
        .collect();
    agent_runner::set_shared("kite.bin", Json::Array(list));
}

pub fn start() {
    std::thread::spawn(|| loop {
        let n = bin::purge(&bin::root(), bin::KEEP_DAYS);
        if n > 0 {
            eprintln!("kite: bin: purged {n} items older than {} days", bin::KEEP_DAYS);
        }
        main_thread::run(publish);
        std::thread::sleep(Duration::from_secs(24 * 3600));
    });
}

pub fn restore(id: &str) {
    let notice = match bin::restore(&bin::root(), id) {
        Ok(p) => json!({"text": format!("Restored {}", p.display()), "kind": "success"}),
        Err(e) => json!({"text": format!("Could not restore: {e:#}"), "kind": "error"}),
    };
    agent_runner::notice(notice);
    publish();
}

pub fn empty() {
    let n = bin::empty(&bin::root());
    agent_runner::notice(json!({"text": format!("Deleted {n} items for good"), "kind": "info"}));
    publish();
}
