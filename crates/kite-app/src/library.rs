//! The user's library outside chats: importing another browser's bookmarks
//! and history (`import_browser`), omnibox suggestions (`suggest`), and the
//! skills folder `~/Kite/skills/<name>/SKILL.md` (Claude's format).
use crate::{agent_runner, main_thread, store_glue};
use serde_json::{json, Value as Json};
use std::path::{Path, PathBuf};

/// (id, name, folder under ~/Library/Application Support) of Chromium browsers Kite imports from.
pub const BROWSERS: &[(&str, &str, &str)] = &[
    ("chrome", "Chrome", "Google/Chrome"),
    ("arc", "Arc", "Arc/User Data"),
    ("aside", "Aside", "Aside"),
    ("ask", "Ask", "AskBrowser"),
    ("brave", "Brave", "BraveSoftware/Brave-Browser"),
    ("dia", "Dia", "Dia/User Data"),
    ("comet", "Comet", "Comet"),
    ("helium", "Helium", "net.imput.helium"),
    ("vivaldi", "Vivaldi", "Vivaldi"),
    ("opera", "Opera", "com.operasoftware.Opera"),
    ("edge", "Edge", "Microsoft Edge"),
];

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap())
}

/// A browser's profile folders: `Default` and every `Profile N` (Opera: the folder itself).
pub fn profiles(id: &str) -> Vec<PathBuf> {
    let Some((_, _, dir)) = BROWSERS.iter().find(|b| b.0 == id) else { return Vec::new() };
    let root = home().join("Library/Application Support").join(dir);
    let mut found: Vec<PathBuf> = std::fs::read_dir(&root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            (name == "Default" || name.starts_with("Profile ")) && p.join("History").exists()
        })
        .collect();
    found.sort();
    if root.join("History").exists() {
        found.push(root);
    }
    found
}

/// `kite.browsers`: the browsers with a profile on disk.
pub fn publish_browsers() {
    let list: Vec<Json> = BROWSERS
        .iter()
        .filter(|(id, ..)| !profiles(id).is_empty())
        .map(|(id, name, _)| json!({"id": id, "name": name, "cookies": true}))
        .chain(crate::import_more::browsers())
        .collect();
    agent_runner::set_shared("kite.browsers", Json::Array(list));
}

/// Import every profile's bookmarks and history on a worker thread; a notice tells the counts.
pub fn import(from: String) {
    if crate::import_more::handles(&from) {
        return crate::import_more::import(from);
    }
    let name = BROWSERS.iter().find(|b| b.0 == from).map(|b| b.1).unwrap_or("?").to_string();
    std::thread::spawn(move || {
        let (mut bookmarks, mut visits) = (0, 0);
        let mut failed = None;
        for dir in profiles(&from) {
            let marks = dir.join("Bookmarks");
            if marks.exists() {
                match store_glue::with_mut(|s| s.import_chrome_bookmarks(&marks)) {
                    Some(n) => bookmarks += n,
                    None => failed = Some(marks),
                }
            }
            match store_glue::with_mut(|s| s.import_chrome_history(&dir.join("History"))) {
                Some(n) => visits += n,
                None => failed = Some(dir.join("History")),
            }
        }
        let notice = match failed {
            Some(p) => json!({"text": format!("Could not import {}", p.display()), "kind": "error"}),
            None => json!({"text": format!("Imported {bookmarks} bookmarks and {visits} history entries from {name}"), "kind": "success"}),
        };
        main_thread::run(move || agent_runner::notice(notice));
    });
}

/// `kite.suggestions` for what is typed in the omnibox: bookmarks, then history, one row per URL.
pub fn suggest(text: &str) {
    let mut list: Vec<Json> = Vec::new();
    if !text.trim().is_empty() {
        let marks = store_glue::with(|s| s.search_bookmarks(text, 3)).unwrap_or_default();
        let visits = store_glue::with(|s| s.search_history(text, 30)).unwrap_or_default();
        let rows = marks
            .into_iter()
            .map(|b| (b.title, b.url, "bookmark"))
            .chain(visits.into_iter().map(|v| (v.title, v.url, "history")));
        for (title, url, kind) in rows {
            if list.len() == 6 {
                break;
            }
            if !list.iter().any(|s| s["url"] == url.as_str()) {
                let title = if title.is_empty() { url.clone() } else { title };
                list.push(json!({"title": title, "url": url, "kind": kind}));
            }
        }
    }
    agent_runner::set_shared("kite.suggestions", Json::Array(list));
}

// --- Skills ---

const KITE_BROWSER: &str = include_str!("../skills/kite-browser/SKILL.md");

/// `~/Kite`: Claude Code loads it as a plugin (`--plugin-dir`), so its `skills/` folder.
pub fn plugin_dir() -> PathBuf {
    home().join("Kite")
}

/// Write the built-in skills (each launch: they ship with Kite).
pub fn install_skills() {
    let dir = plugin_dir().join("skills/kite-browser");
    if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join("SKILL.md"), KITE_BROWSER)) {
        eprintln!("kite: skills: {e}");
    }
}

/// One line naming every skill, for agents that don't read the skills folder themselves.
pub fn skills_index() -> String {
    let mut found: Vec<PathBuf> = std::fs::read_dir(plugin_dir().join("skills"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("SKILL.md"))
        .filter(|p| p.exists())
        .collect();
    found.sort();
    let items: Vec<String> = found.iter().filter_map(|p| skill_line(p)).collect();
    if items.is_empty() {
        return String::new();
    }
    format!("Skills (read a skill's SKILL.md before a task it covers): {}\n", items.join("; "))
}

/// `name (path): description` from a SKILL.md's front matter.
fn skill_line(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let front = text.strip_prefix("---\n")?.split("\n---").next()?;
    let field = |key: &str| front.lines().find_map(|l| l.strip_prefix(key)).map(|v| v.trim().to_string());
    Some(format!("{} ({}): {}", field("name:")?, path.display(), field("description:").unwrap_or_default()))
}
