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
            (name == "Default" || name.starts_with("Profile ")) && has_data(p)
        })
        .collect();
    found.sort();
    if has_data(&root) {
        found.push(root);
    }
    found
}

/// A profile folder Kite can import from: some profiles keep bookmarks or logins but no history yet.
fn has_data(dir: &Path) -> bool {
    ["History", "Bookmarks", "Login Data", "Cookies", "Network/Cookies"].iter().any(|f| dir.join(f).exists())
}

/// A Chromium browser's app folder (`~/Library/Application Support/<dir>`): Arc's sidebar and Ask's app.json
/// are next to (or above) its profiles.
pub fn root(id: &str) -> Option<PathBuf> {
    let (_, _, dir) = BROWSERS.iter().find(|b| b.0 == id)?;
    Some(home().join("Library/Application Support").join(dir))
}

/// Its folder is there but macOS keeps it from Kite (Chrome, Brave and Edge ask for Full Disk Access).
fn locked(id: &str) -> bool {
    root(id).is_some_and(|r| std::fs::read_dir(r).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied))
}

/// Profiles to import from, or why there are none.
fn found(id: &str, name: &str) -> anyhow::Result<Vec<PathBuf>> {
    if locked(id) {
        anyhow::bail!("macOS keeps {name}'s folder from Kite. Turn on Kite in System Settings › Privacy & Security › Full Disk Access, then import again.");
    }
    let list = profiles(id);
    if list.is_empty() {
        anyhow::bail!("No {name} profile on this Mac");
    }
    Ok(list)
}

/// `kite.browsers`: the browsers with a profile on disk.
pub fn publish_browsers() {
    let list: Vec<Json> = BROWSERS
        .iter()
        .filter(|(id, ..)| !profiles(id).is_empty() || locked(id))
        .map(|(id, name, _)| json!({"id": id, "name": name, "cookies": true}))
        .chain(crate::import_more::browsers())
        .collect();
    agent_runner::set_shared("kite.browsers", Json::Array(list));
}

/// For `kite_list_importable`: each browser with a profile on disk, and its profile folders.
pub fn importable() -> Json {
    let list: Vec<Json> = BROWSERS
        .iter()
        .map(|(id, name, _)| (id, name, profiles(id)))
        .filter(|(.., found)| !found.is_empty())
        .map(|(id, name, found)| {
            let names: Vec<String> = found.iter().map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect();
            json!({"id": id, "name": name, "profiles": names})
        })
        .collect();
    Json::Array(list)
}

/// Import every profile's bookmarks and history on a worker thread; a notice tells the counts.
pub fn import(from: String) {
    if crate::import_more::handles(&from) {
        return crate::import_more::import(from);
    }
    std::thread::spawn(move || {
        let notice = match import_now(&from) {
            Ok(done) => json!({"text": done, "kind": "success"}),
            Err(e) => json!({"text": format!("{e:#}"), "kind": "error"}),
        };
        main_thread::run(move || agent_runner::notice(notice));
    });
}

/// Import now (a worker thread). Returns "Imported N bookmarks and M history entries from <name>".
pub fn import_now(from: &str) -> anyhow::Result<String> {
    let Some((_, name, _)) = BROWSERS.iter().find(|b| b.0 == from) else { anyhow::bail!("Kite cannot import from {from}") };
    let bookmarks = import_bookmarks(from)?;
    let visits = import_history(from)?;
    Ok(format!("Imported {bookmarks} bookmarks and {visits} history entries from {name}"))
}

/// Every profile's Bookmarks file, plus Arc's pinned tabs and Favorites and Ask's own bookmarks (neither keeps
/// them in a Bookmarks file). Returns how many were new.
pub fn import_bookmarks(from: &str) -> anyhow::Result<usize> {
    let name = BROWSERS.iter().find(|b| b.0 == from).map_or(from, |b| b.1);
    let mut n = 0;
    for dir in found(from, name)? {
        let marks = dir.join("Bookmarks");
        if marks.exists() {
            n += store_glue::with_mut(|s| s.import_chrome_bookmarks(&marks))
                .ok_or_else(|| anyhow::anyhow!("Could not import {}", marks.display()))?;
        }
    }
    let extra = match from {
        "arc" => root(from).map(|r| r.parent().unwrap().join("StorableSidebar.json")),
        "ask" => root(from).map(|r| r.join("app.json")),
        _ => None,
    };
    if let Some(file) = extra.filter(|f| f.exists()) {
        let text = std::fs::read_to_string(&file)?;
        let list = if from == "arc" { kite_store::import_more::arc_sidebar(&text) } else { kite_store::import_more::ask_bookmarks(&text) };
        n += store_glue::with_mut(|s| s.import_bookmark_list(&list)).ok_or_else(|| anyhow::anyhow!("Could not import {}", file.display()))?;
    }
    Ok(n)
}

/// Every profile's History. Returns how many visits were new.
pub fn import_history(from: &str) -> anyhow::Result<usize> {
    let name = BROWSERS.iter().find(|b| b.0 == from).map_or(from, |b| b.1);
    let mut n = 0;
    for dir in found(from, name)? {
        let history = dir.join("History");
        if history.exists() {
            n += store_glue::with_mut(|s| s.import_chrome_history(&history))
                .ok_or_else(|| anyhow::anyhow!("Could not import {}", history.display()))?;
        }
    }
    Ok(n)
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

pub const KITE_BROWSER: &str = include_str!("../skills/kite-browser/SKILL.md");
/// What Kite is and how to change it (the `kite_*` tools), for every agent Kite runs.
const KITE: &str = include_str!("../skills/kite/SKILL.md");

/// `~/Kite`: Claude Code loads it as a plugin (`--plugin-dir`), so its `skills/` folder. With a throwaway data
/// folder (`KITE_DATA_DIR`: tests) it is `Kite` in there, so a test run leaves the user's ~/Kite alone.
pub fn plugin_dir() -> PathBuf {
    match std::env::var_os("KITE_DATA_DIR") {
        Some(data) => PathBuf::from(data).join("Kite"),
        None => home().join("Kite"),
    }
}

/// Write the built-in skills (each launch: they ship with Kite).
pub fn install_skills() {
    for (name, text) in [("kite-browser", KITE_BROWSER), ("kite", KITE)] {
        let dir = plugin_dir().join("skills").join(name);
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join("SKILL.md"), text)) {
            eprintln!("kite: skills: {e}");
        }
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
