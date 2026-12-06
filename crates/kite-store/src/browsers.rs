//! Reading another browser's profiles for the per-profile import (kite-app import_engine.rs): each profile's name,
//! email and avatar, counts read cheaply (no decryption), its tabs (Arc's spaces, pinned tabs and Favorites; Ask's
//! spaces; a Chromium profile's last session) and the browser's app icon. Nothing here writes to the browser's files.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

/// A profile of another browser.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceProfile {
    /// Chromium: its folder name ("Default", "Profile 3"). Firefox: its `Path` in profiles.ini. Safari: "default".
    pub id: String,
    /// The browser's own name for it.
    pub name: String,
    pub email: Option<String>,
    /// Its picture (Chromium's "Google Profile Picture.png").
    pub avatar: Option<PathBuf>,
    /// A Kite colour name from the profile's own colour, when it has one.
    pub color: Option<String>,
    pub dir: PathBuf,
}

/// What a profile holds. Keys of `kite.import_sources[].profiles[].counts`.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Counts {
    pub bookmarks: usize,
    pub history: usize,
    pub passwords: usize,
    pub cookies: usize,
    pub extensions: usize,
    pub pinned: usize,
    pub spaces: usize,
    pub open_tabs: usize,
}

/// A tab, or a folder of them.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Tab { url: String, title: String },
    Folder { name: String, children: Vec<Node> },
}

impl Node {
    fn tab(url: &str, title: &str) -> Node {
        Node::Tab { url: url.to_string(), title: title.to_string() }
    }

    /// How many tabs, in folders too.
    pub fn count(nodes: &[Node]) -> usize {
        nodes.iter().map(|n| if let Node::Folder { children, .. } = n { Node::count(children) } else { 1 }).sum()
    }
}

/// A space of another browser (Arc, Ask): its pinned tabs (with folders) and the tabs open in it.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceSpace {
    pub name: String,
    /// A Kite space icon (Tabtools.ICONS).
    pub icon: String,
    /// A Kite colour name.
    pub color: String,
    pub pinned: Vec<Node>,
    pub tabs: Vec<Node>,
}

/// One profile's tabs: Favorites and pinned tabs (Kite's pinned grid), its spaces, and open tabs not in a space.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Layout {
    pub favorites: Vec<Node>,
    pub spaces: Vec<SourceSpace>,
    pub open_tabs: Vec<Node>,
}

impl Layout {
    /// Favorites and every space's pinned tabs.
    pub fn pinned(&self) -> usize {
        Node::count(&self.favorites) + self.spaces.iter().map(|s| Node::count(&s.pinned)).sum::<usize>()
    }

    pub fn open(&self) -> usize {
        Node::count(&self.open_tabs) + self.spaces.iter().map(|s| Node::count(&s.tabs)).sum::<usize>()
    }
}

// ---------------------------------------------------------------- profiles

/// A Chromium profile folder with something to import.
fn has_data(dir: &Path) -> bool {
    ["History", "Bookmarks", "Login Data", "Cookies", "Network/Cookies"].iter().any(|f| dir.join(f).exists())
}

/// Every profile of a Chromium browser's user data folder, named as the browser names them (`Local State`
/// profile.info_cache). A browser that keeps its one profile in the folder itself (Opera) has it as ".".
pub fn chromium_profiles(root: &Path) -> Vec<SourceProfile> {
    let state: Value = std::fs::read(root.join("Local State")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let cache = &state["profile"]["info_cache"];
    let mut dirs: Vec<String> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| (n == "Default" || n.starts_with("Profile ")) && has_data(&root.join(n)))
        .collect();
    dirs.sort_by_key(|d| (d != "Default", d.trim_start_matches("Profile ").parse::<u32>().unwrap_or(0)));
    if dirs.is_empty() && has_data(root) {
        dirs.push(".".into());
    }
    dirs.into_iter()
        .map(|id| {
            let info = &cache[&id];
            let dir = root.join(&id);
            let name = match info["name"].as_str().unwrap_or("") {
                // Arc's and Ask's default profile.
                "" | "Your Chromium" => "Default".to_string(),
                n => n.to_string(),
            };
            let email = info["user_name"].as_str().filter(|e| !e.is_empty()).map(String::from);
            let avatar = info["gaia_picture_file_name"].as_str().filter(|f| !f.is_empty()).map(|f| dir.join(f)).filter(|p| p.exists());
            // ARGB as a signed 32-bit number.
            let color = info["profile_highlight_color"].as_i64().map(|c| {
                let c = c as u32;
                kite_color(((c >> 16) & 255) as f64 / 255.0, ((c >> 8) & 255) as f64 / 255.0, (c & 255) as f64 / 255.0).to_string()
            });
            SourceProfile { id, name, email, avatar, color, dir }
        })
        .collect()
}

/// Every profile of a Firefox-style `profiles.ini` in `root` (Firefox, Zen) that has a `places.sqlite`.
pub fn gecko_profiles(root: &Path) -> Vec<SourceProfile> {
    let ini = std::fs::read_to_string(root.join("profiles.ini")).unwrap_or_default();
    let mut out: Vec<SourceProfile> = Vec::new();
    let (mut name, mut path, mut relative) = (None::<String>, None::<String>, true);
    for line in ini.lines().chain(std::iter::once("[end]")) {
        let line = line.trim();
        if line.starts_with('[') {
            if let Some(p) = path.take() {
                let dir = if relative { root.join(&p) } else { PathBuf::from(&p) };
                if dir.join("places.sqlite").exists() && !out.iter().any(|o| o.dir == dir) {
                    let name = name.clone().unwrap_or_else(|| p.clone());
                    out.push(SourceProfile { id: p, name, email: None, avatar: None, color: None, dir });
                }
            }
            (name, relative) = (None, true);
        } else if let Some(v) = line.strip_prefix("Name=") {
            name = Some(v.to_string());
        } else if let Some(v) = line.strip_prefix("Path=") {
            path = Some(v.to_string());
        } else if let Some(v) = line.strip_prefix("IsRelative=") {
            relative = v == "1";
        }
    }
    out
}

// ---------------------------------------------------------------- counts

/// An sqlite file opened read-only without locking it (the browser may be running): for counts only.
fn open_readonly(path: &Path) -> anyhow::Result<Connection> {
    let uri = format!("file:{}?immutable=1", path.to_str().ok_or_else(|| anyhow::anyhow!("path is not text"))?.replace('%', "%25").replace('?', "%3f").replace('#', "%23"));
    Ok(Connection::open_with_flags(uri, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI)?)
}

/// `SELECT COUNT(*) ...` on an sqlite file; 0 when it is missing or unreadable.
pub fn count_rows(path: &Path, sql: &str) -> usize {
    if !path.exists() {
        return 0;
    }
    open_readonly(path).and_then(|db| Ok(db.query_row(sql, [], |r| r.get::<_, i64>(0))?)).map_or(0, |n| n as usize)
}

/// The Cookies file of a Chromium profile (newer ones keep it under Network/).
pub fn chromium_cookies_file(dir: &Path) -> Option<PathBuf> {
    [dir.join("Network/Cookies"), dir.join("Cookies")].into_iter().find(|p| p.exists())
}

/// Counts of a Chromium profile, with its tabs from `layout`.
pub fn chromium_counts(dir: &Path, layout: &Layout) -> Counts {
    let marks = dir.join("Bookmarks");
    Counts {
        bookmarks: if marks.exists() { chrome_bookmarks(&marks).len() } else { 0 },
        history: count_rows(&dir.join("History"), "SELECT COUNT(*) FROM urls WHERE last_visit_time > 0"),
        passwords: count_rows(&dir.join("Login Data"), "SELECT COUNT(*) FROM logins WHERE blacklisted_by_user = 0"),
        cookies: chromium_cookies_file(dir).map_or(0, |f| count_rows(&f, "SELECT COUNT(*) FROM cookies")),
        extensions: crate::import_more::chrome_extensions(dir).len(),
        pinned: layout.pinned(),
        spaces: layout.spaces.len(),
        open_tabs: layout.open(),
    }
}

/// Counts of a Firefox or Zen profile.
pub fn gecko_counts(dir: &Path) -> Counts {
    let places = dir.join("places.sqlite");
    Counts {
        bookmarks: count_rows(&places, "SELECT COUNT(*) FROM moz_bookmarks b JOIN moz_places p ON p.id = b.fk WHERE b.type = 1 AND p.url NOT LIKE 'place:%'"),
        history: count_rows(&places, "SELECT COUNT(*) FROM moz_places WHERE last_visit_date > 0 AND url LIKE 'http%'"),
        cookies: count_rows(&dir.join("cookies.sqlite"), "SELECT COUNT(*) FROM moz_cookies"),
        ..Counts::default()
    }
}

// ---------------------------------------------------------------- bookmarks

/// (url, title, folder) of a Chromium `Bookmarks` file. The bookmark bar is "Bookmarks Bar" (Kite's top level),
/// the rest "Other Bookmarks" and "Mobile Bookmarks", whatever the browser's language calls them.
pub fn chrome_bookmarks(path: &Path) -> Vec<(String, String, String)> {
    let json: Value = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut out = Vec::new();
    for (key, folder) in [("bookmark_bar", "Bookmarks Bar"), ("other", "Other Bookmarks"), ("synced", "Mobile Bookmarks")] {
        for child in json["roots"][key]["children"].as_array().into_iter().flatten() {
            walk_bookmarks(child, folder, &mut out);
        }
    }
    out
}

fn walk_bookmarks(node: &Value, folder: &str, out: &mut Vec<(String, String, String)>) {
    let name = node["name"].as_str().unwrap_or("");
    match node["type"].as_str() {
        Some("url") => {
            if let Some(url) = node["url"].as_str() {
                out.push((url.to_string(), name.to_string(), folder.to_string()));
            }
        }
        Some("folder") => {
            for child in node["children"].as_array().into_iter().flatten() {
                walk_bookmarks(child, &format!("{folder}/{name}"), out);
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- colours and icons

/// The Kite colour (Tabtools) nearest to an RGB colour (0..1), by hue.
pub fn kite_color(r: f64, g: f64, b: f64) -> &'static str {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    if max - min < 0.12 {
        return "gray";
    }
    let d = max - min;
    let hue = if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    match hue {
        h if h < 15.0 => "red",
        h if h < 40.0 => "orange",
        h if h < 70.0 => "yellow",
        h if h < 165.0 => "green",
        h if h < 255.0 => "blue",
        h if h < 295.0 => "purple",
        h if h < 345.0 => "pink",
        _ => "red",
    }
}

/// `#D9B77E` as RGB (0..1).
fn hex_rgb(hex: &str) -> Option<(f64, f64, f64)> {
    let h = hex.strip_prefix('#')?;
    let v = u32::from_str_radix(h.get(..6)?, 16).ok()?;
    Some((((v >> 16) & 255) as f64 / 255.0, ((v >> 8) & 255) as f64 / 255.0, (v & 255) as f64 / 255.0))
}

/// The PNG an app's `.icns` holds at 128 points (or the nearest size it has): `ic07` 128, `ic08` 256, `ic13` 256
/// (128@2x), `ic09` 512, `ic14` 512, `ic10` 1024. None when it has no PNG.
pub fn icns_png(icns: &[u8]) -> Option<Vec<u8>> {
    if icns.get(..4)? != b"icns" {
        return None;
    }
    const PREFERENCE: [&[u8; 4]; 7] = [b"ic07", b"ic13", b"ic08", b"ic14", b"ic09", b"ic10", b"ic12"];
    let mut found: Vec<(usize, &[u8])> = Vec::new();
    let mut i = 8;
    while i + 8 <= icns.len() {
        let kind = &icns[i..i + 4];
        let len = u32::from_be_bytes(icns[i + 4..i + 8].try_into().ok()?) as usize;
        if len < 8 || i + len > icns.len() {
            break;
        }
        let data = &icns[i + 8..i + len];
        if let Some(rank) = PREFERENCE.iter().position(|p| p.as_slice() == kind) {
            if data.starts_with(b"\x89PNG") {
                found.push((rank, data));
            }
        }
        i += len;
    }
    found.into_iter().min_by_key(|(rank, _)| *rank).map(|(_, data)| data.to_vec())
}

/// An app bundle's icon file (`CFBundleIconFile` in its Info.plist, as XML or binary: read with `plutil`).
pub fn app_icon_file(app: &Path) -> Option<PathBuf> {
    let out = std::process::Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleIconFile", "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .ok()?;
    let name = String::from_utf8(out.stdout).ok()?.trim().to_string();
    if !out.status.success() || name.is_empty() {
        return None;
    }
    let file = if name.ends_with(".icns") { name } else { format!("{name}.icns") };
    Some(app.join("Contents/Resources").join(file)).filter(|p| p.exists())
}

// ---------------------------------------------------------------- Arc

/// Arc's `StorableSidebar.json`: each Arc profile's (by folder name) spaces (pinned tabs with their folders, and
/// the tabs open in it) and Favorites.
pub fn arc_layouts(json: &str) -> HashMap<String, Layout> {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let mut out: HashMap<String, Layout> = HashMap::new();
    for container in v["sidebar"]["containers"].as_array().into_iter().flatten() {
        let items: HashMap<&str, &Value> =
            container["items"].as_array().into_iter().flatten().filter_map(|i| Some((i["id"].as_str()?, i))).collect();
        for space in container["spaces"].as_array().into_iter().flatten().filter(|s| s.is_object()) {
            // ["pinned", <id>, "unpinned", <id>]
            let ids: Vec<&str> = space["containerIDs"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect();
            let part = |name: &str| ids.iter().position(|x| *x == name).and_then(|i| ids.get(i + 1)).map(|id| arc_nodes(&items, id)).unwrap_or_default();
            let palette = &space["customInfo"]["windowTheme"]["primaryColorPalette"]["midTone"];
            let color = match (palette["red"].as_f64(), palette["green"].as_f64(), palette["blue"].as_f64()) {
                (Some(r), Some(g), Some(b)) => kite_color(r, g, b),
                _ => "blue",
            };
            let name = space["title"].as_str().filter(|t| !t.is_empty()).unwrap_or("Space");
            out.entry(arc_profile(&space["profile"])).or_default().spaces.push(SourceSpace {
                name: name.to_string(),
                icon: "circle".into(),
                color: color.into(),
                pinned: part("pinned"),
                tabs: part("unpinned"),
            });
        }
        // [{profile}, <id>, {profile}, <id>]
        let top: Vec<&Value> = container["topAppsContainerIDs"].as_array().into_iter().flatten().collect();
        for pair in top.chunks(2) {
            if let [profile, Value::String(id)] = pair {
                out.entry(arc_profile(profile)).or_default().favorites.extend(arc_nodes(&items, id));
            }
        }
    }
    out
}

/// `{"default": true}` → "Default"; `{"custom": {"_0": {"directoryBasename": "Profile 3"}}}` → "Profile 3".
fn arc_profile(v: &Value) -> String {
    v["custom"]["_0"]["directoryBasename"].as_str().unwrap_or("Default").to_string()
}

fn arc_nodes(items: &HashMap<&str, &Value>, id: &str) -> Vec<Node> {
    let Some(node) = items.get(id) else { return Vec::new() };
    let mut out = Vec::new();
    for child in node["childrenIds"].as_array().into_iter().flatten().filter_map(|c| c.as_str()) {
        let Some(item) = items.get(child) else { continue };
        let data = &item["data"];
        if let Some(url) = data["tab"]["savedURL"].as_str().filter(|u| u.starts_with("http")) {
            let title = item["title"].as_str().filter(|t| !t.is_empty()).or(data["tab"]["savedTitle"].as_str()).unwrap_or("");
            out.push(Node::tab(url, title));
        } else if data["list"].is_object() {
            let name = item["title"].as_str().filter(|t| !t.is_empty()).unwrap_or("Folder");
            out.push(Node::Folder { name: name.to_string(), children: arc_nodes(items, child) });
        }
    }
    out
}

// ---------------------------------------------------------------- Ask

/// Ask's `app.json` (one profile): its spaces, each with its pinned tabs (`pin`: the pinned page, a URL) and open
/// tabs, tab groups as folders.
pub fn ask_layout(json: &str) -> Layout {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let bar = &v["left_sidebar"];
    let group_name = |id: &Value| {
        bar["groups"].as_array().into_iter().flatten().find(|g| g["id"] == *id).and_then(|g| g["name"].as_str()).unwrap_or("Group").to_string()
    };
    let mut layout = Layout::default();
    for s in bar["spaces"].as_array().into_iter().flatten() {
        let icon = match s["icon"].as_str() {
            Some("house") | Some("home") => "home",
            Some("globe") => "globe",
            _ => "circle",
        };
        let color = s["color"].as_str().and_then(hex_rgb).map_or("blue", |(r, g, b)| kite_color(r, g, b));
        let mut space = SourceSpace {
            name: s["name"].as_str().unwrap_or("Space").to_string(),
            icon: icon.into(),
            color: color.into(),
            pinned: Vec::new(),
            tabs: Vec::new(),
        };
        for t in bar["tabs"].as_array().into_iter().flatten().filter(|t| t["space"] == s["id"]) {
            let pin = t["pin"].as_str().or(t["pin"].as_bool().filter(|p| *p).and(t["url"].as_str()));
            let Some(url) = pin.or(t["url"].as_str()).filter(|u| u.starts_with("http")) else { continue };
            let node = Node::tab(url, t["title"].as_str().unwrap_or(""));
            let list = if pin.is_some() { &mut space.pinned } else { &mut space.tabs };
            if t["group"].is_null() {
                list.push(node);
                continue;
            }
            let name = group_name(&t["group"]);
            match list.iter_mut().find(|n| matches!(n, Node::Folder { name: f, .. } if *f == name)) {
                Some(Node::Folder { children, .. }) => children.push(node),
                _ => list.push(Node::Folder { name, children: vec![node] }),
            }
        }
        layout.spaces.push(space);
    }
    layout
}

/// The bookmarks of Ask's `app.json` (its pinned tabs are in `ask_layout`): (url, title, folder) with folder
/// "Bookmarks Bar[/<folder>]".
pub fn ask_bookmarks(json: &str) -> Vec<(String, String, String)> {
    let v: Value = serde_json::from_str(json).unwrap_or_default();
    let mut out = Vec::new();
    for b in v["bookmarks"].as_array().into_iter().flatten() {
        let Some(url) = b["url"].as_str() else { continue };
        let folder = match b["folder"].as_str().filter(|f| !f.is_empty()) {
            Some(f) => format!("Bookmarks Bar/{f}"),
            None => "Bookmarks Bar".to_string(),
        };
        out.push((url.to_string(), b["title"].as_str().unwrap_or("").to_string(), folder));
    }
    out
}

// ---------------------------------------------------------------- Chromium sessions

/// A Chromium profile's last session (the newest `Sessions/Session_*`): pinned tabs as favorites, the rest as open
/// tabs, in window and tab order. Closed tabs and windows are left out.
pub fn chromium_session(dir: &Path) -> Layout {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir.join("Sessions"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Session_")))
        .collect();
    files.sort();
    let Some(file) = files.pop() else { return Layout::default() };
    std::fs::read(&file).map(|b| parse_snss(&b)).unwrap_or_default()
}

/// Session commands (components/sessions session_service_commands.cc).
const SET_TAB_WINDOW: u8 = 0;
const SET_TAB_INDEX_IN_WINDOW: u8 = 2;
const UPDATE_TAB_NAVIGATION: u8 = 6;
const SET_SELECTED_NAVIGATION_INDEX: u8 = 7;
const SET_PINNED_STATE: u8 = 12;
const TAB_CLOSED: u8 = 16;
const WINDOW_CLOSED: u8 = 17;

fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The tabs of an SNSS session file: `SNSS`, a version, then records (u16 size, u8 command, payload).
pub fn parse_snss(data: &[u8]) -> Layout {
    if data.get(..4) != Some(b"SNSS") {
        return Layout::default();
    }
    #[derive(Default)]
    struct Tab {
        navs: HashMap<i32, (String, String)>,
        selected: Option<i32>,
        pinned: bool,
        window: i32,
        index: i32,
        closed: bool,
    }
    let mut tabs: HashMap<i32, Tab> = HashMap::new();
    let mut closed_windows: Vec<i32> = Vec::new();
    let mut i = 8;
    while i + 2 <= data.len() {
        let size = u16::from_le_bytes([data[i], data[i + 1]]) as usize;
        i += 2;
        let Some(record) = data.get(i..i + size) else { break };
        i += size;
        let Some((&command, p)) = record.split_first() else { continue };
        match command {
            UPDATE_TAB_NAVIGATION => {
                // A pickle: u32 payload size, tab id, index, url (i32 length, bytes padded to 4), title (i32 length
                // in UTF-16 units, padded to 4).
                let (Some(tab), Some(index), Some(len)) = (i32_at(p, 4), i32_at(p, 8), i32_at(p, 12)) else { continue };
                let Ok(len) = usize::try_from(len) else { continue };
                let Some(url) = p.get(16..).and_then(|rest| rest.get(..len)) else { continue };
                let at = 16 + len.div_ceil(4) * 4;
                let title = i32_at(p, at)
                    .and_then(|n| usize::try_from(n).ok())
                    .and_then(|n| p.get(at + 4..).and_then(|rest| rest.get(..n.checked_mul(2)?)))
                    .map(|b| String::from_utf16_lossy(&b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()))
                    .unwrap_or_default();
                tabs.entry(tab).or_default().navs.insert(index, (String::from_utf8_lossy(url).into_owned(), title));
            }
            SET_SELECTED_NAVIGATION_INDEX => {
                if let (Some(tab), Some(index)) = (i32_at(p, 0), i32_at(p, 4)) {
                    tabs.entry(tab).or_default().selected = Some(index);
                }
            }
            SET_PINNED_STATE => {
                if let (Some(tab), Some(&on)) = (i32_at(p, 0), p.get(4)) {
                    tabs.entry(tab).or_default().pinned = on != 0;
                }
            }
            SET_TAB_WINDOW => {
                if let (Some(window), Some(tab)) = (i32_at(p, 0), i32_at(p, 4)) {
                    tabs.entry(tab).or_default().window = window;
                }
            }
            SET_TAB_INDEX_IN_WINDOW => {
                if let (Some(tab), Some(index)) = (i32_at(p, 0), i32_at(p, 4)) {
                    tabs.entry(tab).or_default().index = index;
                }
            }
            TAB_CLOSED => {
                if let Some(tab) = i32_at(p, 0) {
                    tabs.entry(tab).or_default().closed = true;
                }
            }
            WINDOW_CLOSED => closed_windows.extend(i32_at(p, 0)),
            _ => {}
        }
    }
    let mut open: Vec<&Tab> = tabs.values().filter(|t| !t.closed && !closed_windows.contains(&t.window) && !t.navs.is_empty()).collect();
    open.sort_by_key(|t| (t.window, t.index));
    let mut layout = Layout::default();
    for t in open {
        let at = t.selected.filter(|s| t.navs.contains_key(s)).unwrap_or_else(|| *t.navs.keys().max().unwrap());
        let (url, title) = &t.navs[&at];
        if !url.starts_with("http") {
            continue;
        }
        let list = if t.pinned { &mut layout.favorites } else { &mut layout.open_tabs };
        list.push(Node::tab(url, title));
    }
    layout
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal valid PNG (1×1, transparent).
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00,
        0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78,
        0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44,
        0xAE, 0x42, 0x60, 0x82,
    ];

    fn icns(entries: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
        let body: Vec<u8> = entries
            .iter()
            .flat_map(|(kind, data)| [kind.to_vec(), ((data.len() + 8) as u32).to_be_bytes().to_vec(), data.to_vec()].concat())
            .collect();
        [b"icns".to_vec(), ((body.len() + 8) as u32).to_be_bytes().to_vec(), body].concat()
    }

    #[test]
    fn icon_from_an_icns() {
        let mut big = PNG.to_vec();
        big.push(1);
        let file = icns(&[(b"ic04", b"ARGBxxxx"), (b"ic10", &big), (b"ic07", PNG), (b"ic09", b"\0\0\0\x0cjP  ")]);
        assert_eq!(icns_png(&file).as_deref(), Some(PNG), "ic07 (128 points) first");
        assert_eq!(icns_png(&icns(&[(b"ic10", &big)])).as_deref(), Some(big.as_slice()));
        assert_eq!(icns_png(&icns(&[(b"ic04", b"ARGBxxxx")])), None, "no PNG");
        assert_eq!(icns_png(b"nope"), None);
        // A real app's, when this Mac has Safari.
        if let Some(file) = app_icon_file(Path::new("/Applications/Safari.app")) {
            assert!(icns_png(&std::fs::read(file).unwrap()).unwrap().starts_with(b"\x89PNG"));
        }
    }

    #[test]
    fn colours() {
        assert_eq!(kite_color(0.95, 0.37, 0.42), "red");
        assert_eq!(kite_color(0.2, 0.4, 0.95), "blue");
        assert_eq!(kite_color(0.3, 0.8, 0.3), "green");
        assert_eq!(kite_color(0.5, 0.5, 0.52), "gray");
        assert_eq!(kite_color(0.85, 0.72, 0.49), "orange");
    }

    /// A Chromium user data folder: Local State and two profiles.
    fn chromium_fixture(root: &Path) {
        std::fs::write(
            root.join("Local State"),
            r#"{"profile":{"info_cache":{
                "Default":{"name":"Your Chromium","user_name":""},
                "Profile 3":{"name":"Work","user_name":"me@work.com","gaia_picture_file_name":"Google Profile Picture.png","profile_highlight_color":-14575885}}}}"#,
        )
        .unwrap();
        for p in ["Default", "Profile 3", "Profile 10", "System Profile"] {
            std::fs::create_dir_all(root.join(p)).unwrap();
        }
        std::fs::write(root.join("Profile 3/Google Profile Picture.png"), PNG).unwrap();
        let marks = r#"{"roots":{
            "bookmark_bar":{"type":"folder","name":"Barre de favoris","children":[
                {"type":"url","name":"Rust","url":"https://rust-lang.org/"},
                {"type":"folder","name":"Dev","children":[{"type":"url","name":"Docs","url":"https://docs.rs/"}]}]},
            "other":{"type":"folder","name":"Autres","children":[{"type":"url","name":"Ex","url":"https://example.com/"}]},
            "synced":{"type":"folder","name":"Mobile","children":[]}}}"#;
        std::fs::write(root.join("Profile 3/Bookmarks"), marks).unwrap();
        std::fs::write(root.join("Default/Bookmarks"), r#"{"roots":{}}"#).unwrap();
        let db = Connection::open(root.join("Profile 3/History")).unwrap();
        db.execute_batch(
            "CREATE TABLE urls (id INTEGER PRIMARY KEY, url TEXT, title TEXT, last_visit_time INTEGER);
             INSERT INTO urls VALUES (1, 'https://rust-lang.org/', 'Rust', 13340000000000000);
             INSERT INTO urls VALUES (2, 'https://docs.rs/', 'Docs', 13340000001000000);
             INSERT INTO urls VALUES (3, 'https://never.com/', 'Never', 0);",
        )
        .unwrap();
    }

    #[test]
    fn chromium_profiles_and_counts() {
        let dir = tempfile::tempdir().unwrap();
        chromium_fixture(dir.path());
        let found = chromium_profiles(dir.path());
        let ids: Vec<&str> = found.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["Default", "Profile 3"], "Profile 10 has no data; System Profile is not a profile");
        assert_eq!(found[0].name, "Default");
        assert_eq!((found[1].name.as_str(), found[1].email.as_deref()), ("Work", Some("me@work.com")));
        assert!(found[1].avatar.as_ref().unwrap().ends_with("Google Profile Picture.png"));
        assert_eq!(found[1].color.as_deref(), Some("blue"));
        let c = chromium_counts(&found[1].dir, &Layout::default());
        assert_eq!((c.bookmarks, c.history, c.passwords, c.cookies), (3, 2, 0, 0));
        let t = |u: &str, n: &str, f: &str| (u.to_string(), n.to_string(), f.to_string());
        assert_eq!(
            chrome_bookmarks(&found[1].dir.join("Bookmarks")),
            vec![
                t("https://rust-lang.org/", "Rust", "Bookmarks Bar"),
                t("https://docs.rs/", "Docs", "Bookmarks Bar/Dev"),
                t("https://example.com/", "Ex", "Other Bookmarks")
            ]
        );
    }

    #[test]
    fn gecko_profile_names() {
        let root = tempfile::tempdir().unwrap();
        for p in ["Profiles/a.default", "Profiles/b.work"] {
            std::fs::create_dir_all(root.path().join(p)).unwrap();
            Connection::open(root.path().join(p).join("places.sqlite")).unwrap();
        }
        std::fs::write(
            root.path().join("profiles.ini"),
            "[Profile1]\nName=Work\nIsRelative=1\nPath=Profiles/b.work\n\n[Profile0]\nName=default\nIsRelative=1\nPath=Profiles/a.default\n\n[Profile2]\nName=gone\nPath=Profiles/gone\n",
        )
        .unwrap();
        let found = gecko_profiles(root.path());
        let names: Vec<(&str, &str)> = found.iter().map(|p| (p.id.as_str(), p.name.as_str())).collect();
        assert_eq!(names, [("Profiles/b.work", "Work"), ("Profiles/a.default", "default")]);
    }

    /// An Arc sidebar: two spaces in two Arc profiles, a folder, open tabs and Favorites per profile.
    const ARC: &str = r#"{"sidebar":{"containers":[{"global":{}},{
        "spaces":["S1",{"id":"S1","title":"Work","profile":{"custom":{"_0":{"directoryBasename":"Profile 3"}}},
                        "containerIDs":["pinned","P1","unpinned","U1"],
                        "customInfo":{"windowTheme":{"primaryColorPalette":{"midTone":{"red":0.95,"green":0.37,"blue":0.42}}}}},
                  "S2",{"id":"S2","title":"","profile":{"default":true},"containerIDs":["pinned","P2","unpinned","U2"]}],
        "topAppsContainerIDs":[{"default":true},"T1",{"custom":{"_0":{"directoryBasename":"Profile 3"}}},"T3"],
        "items":["P1",{"id":"P1","data":{"itemContainer":{}},"childrenIds":["a","f"]},
          "a",{"id":"a","title":null,"data":{"tab":{"savedURL":"https://linear.app/","savedTitle":"Linear"}},"childrenIds":[]},
          "f",{"id":"f","title":"Docs","data":{"list":{}},"childrenIds":["b"]},
          "b",{"id":"b","title":"Rust","data":{"tab":{"savedURL":"https://doc.rust-lang.org/","savedTitle":"x"}},"childrenIds":[]},
          {"id":"P2","data":{"itemContainer":{}},"childrenIds":["c"]},
          {"id":"c","title":"","data":{"tab":{"savedURL":"arc://settings","savedTitle":"Settings"}},"childrenIds":[]},
          {"id":"U1","data":{"itemContainer":{}},"childrenIds":["d"]},
          {"id":"d","title":"Today","data":{"tab":{"savedURL":"https://unpinned.com/","savedTitle":"U"}},"childrenIds":[]},
          {"id":"U2","data":{"itemContainer":{}},"childrenIds":[]},
          {"id":"T1","data":{"itemContainer":{}},"childrenIds":["e"]},
          {"id":"e","title":"","data":{"tab":{"savedURL":"https://mail.google.com/","savedTitle":"Gmail"}},"childrenIds":[]},
          {"id":"T3","data":{"itemContainer":{}},"childrenIds":["g"]},
          {"id":"g","title":"Cal","data":{"tab":{"savedURL":"https://calendar.google.com/","savedTitle":"x"}},"childrenIds":[]}]}]}}"#;

    #[test]
    fn arc_spaces_pins_folders_per_profile() {
        let all = arc_layouts(ARC);
        let work = &all["Profile 3"];
        let tab = |u: &str, n: &str| Node::tab(u, n);
        assert_eq!(work.favorites, vec![tab("https://calendar.google.com/", "Cal")]);
        assert_eq!(work.spaces.len(), 1);
        let s = &work.spaces[0];
        assert_eq!((s.name.as_str(), s.color.as_str()), ("Work", "red"));
        assert_eq!(
            s.pinned,
            vec![tab("https://linear.app/", "Linear"), Node::Folder { name: "Docs".into(), children: vec![tab("https://doc.rust-lang.org/", "Rust")] }]
        );
        assert_eq!(s.tabs, vec![tab("https://unpinned.com/", "Today")]);
        assert_eq!((work.pinned(), work.open()), (3, 1));
        let default = &all["Default"];
        assert_eq!(default.favorites, vec![tab("https://mail.google.com/", "Gmail")]);
        assert_eq!((default.spaces[0].name.as_str(), default.spaces[0].color.as_str()), ("Space", "blue"));
        assert!(default.spaces[0].pinned.is_empty(), "arc:// pages are left out");
        assert!(arc_layouts("not json").is_empty());
    }

    #[test]
    fn ask_spaces_and_groups() {
        let json = r##"{"left_sidebar":{"spaces":[{"id":1,"name":"Home","icon":"house","color":"#3366EE"},{"id":2,"name":"Lab","icon":"flask"}],
            "groups":[{"id":9,"space":1,"name":"Agent Tabs"}],
            "tabs":[{"id":5,"space":1,"group":null,"title":"Mail","url":"https://mail.google.com/mail/u/0/#inbox?x","pin":"https://mail.google.com/"},
              {"id":6,"space":1,"group":9,"title":"Run","url":"https://run.com/","pin":null},
              {"id":7,"space":1,"group":9,"title":"Run2","url":"https://run2.com/","pin":null},
              {"id":8,"space":2,"group":null,"title":"Old","url":"https://old.com/","pin":true},
              {"id":9,"space":2,"group":null,"title":"NT","url":"chrome://newtab/","pin":null}]}}"##;
        let l = ask_layout(json);
        assert_eq!(l.spaces.len(), 2);
        let home = &l.spaces[0];
        assert_eq!((home.icon.as_str(), home.color.as_str()), ("home", "blue"));
        assert_eq!(home.pinned, vec![Node::tab("https://mail.google.com/", "Mail")]);
        assert_eq!(
            home.tabs,
            vec![Node::Folder { name: "Agent Tabs".into(), children: vec![Node::tab("https://run.com/", "Run"), Node::tab("https://run2.com/", "Run2")] }]
        );
        assert_eq!((l.spaces[1].icon.as_str(), l.spaces[1].pinned.len(), l.spaces[1].tabs.len()), ("circle", 1, 0));
        assert_eq!((l.pinned(), l.open()), (2, 2));
        let marks = ask_bookmarks(r#"{"bookmarks":[{"url":"https://a.com/","title":"A","folder":""},{"url":"https://b.com/","title":"B","folder":"Work"}]}"#);
        assert_eq!(marks[1], ("https://b.com/".to_string(), "B".to_string(), "Bookmarks Bar/Work".to_string()));
    }

    /// One SNSS record.
    fn rec(command: u8, payload: &[u8]) -> Vec<u8> {
        [((payload.len() + 1) as u16).to_le_bytes().to_vec(), vec![command], payload.to_vec()].concat()
    }

    fn ints(v: &[i32]) -> Vec<u8> {
        v.iter().flat_map(|i| i.to_le_bytes()).collect()
    }

    fn nav(tab: i32, index: i32, url: &str, title: &str) -> Vec<u8> {
        let mut p = ints(&[tab, index, url.len() as i32]);
        p.extend(url.as_bytes());
        while p.len() % 4 != 0 {
            p.push(0);
        }
        let units: Vec<u16> = title.encode_utf16().collect();
        p.extend(ints(&[units.len() as i32]));
        p.extend(units.iter().flat_map(|u| u.to_le_bytes()));
        while p.len() % 4 != 0 {
            p.push(0);
        }
        [(p.len() as u32).to_le_bytes().to_vec(), p].concat()
    }

    fn snss() -> Vec<u8> {
        let mut f = b"SNSS".to_vec();
        f.extend(ints(&[3]));
        for (window, tab, index) in [(1, 10, 1), (1, 11, 0), (1, 12, 2), (2, 20, 0), (1, 13, 3)] {
            f.extend(rec(SET_TAB_WINDOW, &ints(&[window, tab])));
            f.extend(rec(SET_TAB_INDEX_IN_WINDOW, &ints(&[tab, index])));
        }
        f.extend(rec(UPDATE_TAB_NAVIGATION, &nav(10, 0, "https://old.com/", "Old")));
        f.extend(rec(UPDATE_TAB_NAVIGATION, &nav(10, 1, "https://news.com/", "News ✓")));
        f.extend(rec(SET_SELECTED_NAVIGATION_INDEX, &ints(&[10, 1])));
        f.extend(rec(UPDATE_TAB_NAVIGATION, &nav(11, 0, "https://mail.google.com/", "Mail")));
        f.extend(rec(SET_PINNED_STATE, &[11, 0, 0, 0, 1, 0, 0, 0]));
        f.extend(rec(UPDATE_TAB_NAVIGATION, &nav(12, 0, "https://closed.com/", "Closed")));
        f.extend(rec(TAB_CLOSED, &[ints(&[12, 0]), 0i64.to_le_bytes().to_vec()].concat()));
        f.extend(rec(UPDATE_TAB_NAVIGATION, &nav(20, 0, "https://gone-window.com/", "W")));
        f.extend(rec(WINDOW_CLOSED, &[ints(&[2, 0]), 0i64.to_le_bytes().to_vec()].concat()));
        f.extend(rec(UPDATE_TAB_NAVIGATION, &nav(13, 0, "chrome://newtab/", "New Tab")));
        f
    }

    #[test]
    fn chromium_session_tabs() {
        let l = parse_snss(&snss());
        assert_eq!(l.favorites, vec![Node::tab("https://mail.google.com/", "Mail")], "pinned");
        assert_eq!(l.open_tabs, vec![Node::tab("https://news.com/", "News ✓")], "selected entry; closed tabs and windows, chrome:// out");
        assert_eq!(parse_snss(b"nope"), Layout::default());
        let mut bad = b"SNSS\x03\0\0\0".to_vec();
        bad.extend(rec(UPDATE_TAB_NAVIGATION, &ints(&[0, 1, 0, -5])));
        bad.extend(rec(UPDATE_TAB_NAVIGATION, &[ints(&[0, 1, 0, 4]), b"http".to_vec(), ints(&[i32::MAX])].concat()));
        assert_eq!(parse_snss(&bad).open_tabs, vec![Node::tab("http", "")], "bad lengths are skipped");
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("Sessions")).unwrap();
        std::fs::write(dir.path().join("Sessions/Session_1"), b"SNSS\x03\0\0\0").unwrap();
        std::fs::write(dir.path().join("Sessions/Session_2"), snss()).unwrap();
        assert_eq!(chromium_session(dir.path()).pinned(), 1, "the newest session");
    }
}
