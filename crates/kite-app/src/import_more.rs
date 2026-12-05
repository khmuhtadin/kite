//! Importing from Safari (needs Full Disk Access), Firefox and Zen. The Chromium family is in
//! library.rs; cookies in cookies_import.rs.
use crate::{agent_runner, main_thread, store_glue};
use kite_store::import_more::{firefox_profiles, safari_bookmarks};
use serde_json::{json, Value as Json};
use std::path::PathBuf;

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap())
}

fn safari_dir() -> PathBuf {
    home().join("Library/Safari")
}

/// (id, name, Firefox-style root under Application Support).
const GECKO: &[(&str, &str, &str)] = &[("firefox", "Firefox", "Firefox"), ("zen", "Zen", "zen")];

fn gecko_profiles(id: &str) -> Vec<PathBuf> {
    let Some((_, _, dir)) = GECKO.iter().find(|b| b.0 == id) else { return Vec::new() };
    firefox_profiles(&home().join("Library/Application Support").join(dir))
}

/// Entries for `kite.browsers` (Safari is listed when its folder exists, readable or not).
pub fn browsers() -> Vec<Json> {
    let mut out = Vec::new();
    if safari_dir().exists() {
        out.push(json!({"id": "safari", "name": "Safari", "cookies": false}));
    }
    for (id, name, _) in GECKO {
        if !gecko_profiles(id).is_empty() {
            out.push(json!({"id": id, "name": name, "cookies": false}));
        }
    }
    out
}

pub fn handles(id: &str) -> bool {
    id == "safari" || GECKO.iter().any(|b| b.0 == id)
}

/// Import on a worker thread; a notice tells the counts (or how to give Kite Full Disk Access).
pub fn import(from: String) {
    std::thread::spawn(move || {
        let name = name(&from);
        let notice = match import_now(&from) {
            Ok((marks, visits)) => {
                json!({"text": format!("Imported {marks} bookmarks and {visits} history entries from {name}"), "kind": "success"})
            }
            Err(e) => json!({"text": format!("{e:#}"), "kind": "error"}),
        };
        main_thread::run(move || agent_runner::notice(notice));
    });
}

pub fn name(id: &str) -> &'static str {
    if id == "safari" {
        return "Safari";
    }
    GECKO.iter().find(|b| b.0 == id).map(|b| b.1).unwrap_or("?")
}

/// Bookmarks and history now (a worker thread): (new bookmarks, new visits).
pub fn import_now(id: &str) -> anyhow::Result<(usize, usize)> {
    if id == "safari" {
        return import_safari();
    }
    let (mut marks, mut visits) = (0, 0);
    for dir in gecko_profiles(id) {
        let (b, v) = store_glue::with_mut(|s| s.import_firefox(&dir.join("places.sqlite")))
            .ok_or_else(|| anyhow::anyhow!("Could not import {}", dir.display()))?;
        marks += b;
        visits += v;
    }
    Ok((marks, visits))
}

fn import_safari() -> anyhow::Result<(usize, usize)> {
    let history = safari_dir().join("History.db");
    // Without Full Disk Access, macOS refuses even opening the file (EPERM).
    if let Err(e) = std::fs::File::open(&history) {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            let _ = std::process::Command::new("open")
                .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
                .spawn();
            anyhow::bail!("Safari's history is protected by macOS. Turn on Kite in System Settings > Privacy & Security > Full Disk Access, then import again.");
        }
        anyhow::bail!("Could not read Safari history: {e}");
    }
    let visits = store_glue::with_mut(|s| s.import_safari_history(&history)).ok_or_else(|| anyhow::anyhow!("Could not import Safari history"))?;
    let out = std::process::Command::new("plutil")
        .args(["-convert", "xml1", "-o", "-"])
        .arg(safari_dir().join("Bookmarks.plist"))
        .output();
    let xml = match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).into_owned(),
        _ => String::new(),
    };
    let list = safari_bookmarks(&xml);
    let marks = store_glue::with_mut(|s| s.import_bookmark_list(&list)).unwrap_or(0);
    Ok((marks, visits))
}
