//! Importing from Firefox and Zen (`places.sqlite`) and Safari (`History.db`, `Bookmarks.plist`
//! as XML: run `plutil -convert xml1 -o - Bookmarks.plist` first).
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use rusqlite::{params, Connection};

use crate::{now, Store, Visit};

/// Seconds between 1970-01-01 and 2001-01-01 (Safari's epoch).
const SAFARI_EPOCH_OFFSET: f64 = 978_307_200.0;

impl Store {
    /// Insert visits (history and its search index) in one transaction. A visit already there (same url and
    /// time: an import run twice) is skipped. Returns how many were new.
    pub fn import_visits(&mut self, visits: &[Visit]) -> anyhow::Result<usize> {
        self.import_visits_in(visits, "default")
    }

    /// `import_visits` into Kite profile `profile` (the same visit in another profile is its own).
    pub fn import_visits_in(&mut self, visits: &[Visit], profile: &str) -> anyhow::Result<usize> {
        let tx = self.conn.transaction()?;
        let mut added = 0;
        for v in visits.iter().filter(|v| crate::history::worth_keeping(&v.url)) {
            let n = tx.execute(
                "INSERT INTO history (url, title, visited_at, profile) SELECT ?1, ?2, ?3, ?4
                 WHERE NOT EXISTS (SELECT 1 FROM history WHERE visited_at = ?3 AND url = ?1 AND profile = ?4)",
                params![v.url, v.title, v.visited_at, profile],
            )?;
            if n == 1 {
                tx.execute(
                    "INSERT INTO history_fts (rowid, title, url) VALUES (?1, ?2, ?3)",
                    params![tx.last_insert_rowid(), v.title, v.url],
                )?;
                added += 1;
            }
        }
        tx.commit()?;
        Ok(added)
    }

    /// Insert (url, title, folder) bookmarks; ones already there are skipped. Returns how many were new.
    pub fn import_bookmark_list(&mut self, list: &[(String, String, String)]) -> anyhow::Result<usize> {
        self.import_bookmarks_in(list, "default")
    }

    /// `import_bookmark_list` into Kite profile `profile`.
    pub fn import_bookmarks_in(&mut self, list: &[(String, String, String)], profile: &str) -> anyhow::Result<usize> {
        let tx = self.conn.transaction()?;
        let mut added = 0;
        for (url, title, folder) in list {
            added += tx.execute(
                "INSERT OR IGNORE INTO bookmarks (url, title, folder, created_at, position, profile)
                 VALUES (?1, ?2, ?3, ?4, (SELECT COALESCE(MAX(position), -1) + 1 FROM bookmarks WHERE folder = ?3 AND profile = ?5), ?5)",
                params![url, title, folder, now(), profile],
            )?;
        }
        tx.commit()?;
        Ok(added)
    }

    /// Bookmarks and history of a Firefox or Zen profile's `places.sqlite`. Returns (bookmarks, visits).
    pub fn import_firefox(&mut self, places: &Path) -> anyhow::Result<(usize, usize)> {
        self.import_firefox_in(places, "default")
    }

    /// `import_firefox` into Kite profile `profile`.
    pub fn import_firefox_in(&mut self, places: &Path, profile: &str) -> anyhow::Result<(usize, usize)> {
        Ok((self.import_bookmarks_in(&firefox_bookmarks(places)?, profile)?, self.import_visits_in(&firefox_visits(places)?, profile)?))
    }

    /// Safari's `History.db` (needs Full Disk Access). One row per page, at its last visit.
    pub fn import_safari_history(&mut self, history: &Path) -> anyhow::Result<usize> {
        self.import_safari_history_in(history, "default")
    }

    /// `import_safari_history` into Kite profile `profile`.
    pub fn import_safari_history_in(&mut self, history: &Path, profile: &str) -> anyhow::Result<usize> {
        let (_dir, db) = open_copy(history)?;
        let mut stmt = db.prepare(
            "SELECT i.url, COALESCE((SELECT v2.title FROM history_visits v2 WHERE v2.history_item = i.id
                                     ORDER BY v2.visit_time DESC LIMIT 1), ''), MAX(v.visit_time)
             FROM history_items i JOIN history_visits v ON v.history_item = i.id GROUP BY i.id",
        )?;
        let visits: Vec<Visit> = stmt
            .query_map([], |r| {
                let t: f64 = r.get(2)?;
                Ok(Visit { url: r.get(0)?, title: r.get(1)?, visited_at: (t + SAFARI_EPOCH_OFFSET) as i64 })
            })?
            .collect::<Result<_, _>>()?;
        self.import_visits_in(&visits, profile)
    }
}

/// (url, title, folder) of every bookmark in a Firefox or Zen `places.sqlite`.
pub fn firefox_bookmarks(places: &Path) -> anyhow::Result<Vec<(String, String, String)>> {
    let (_dir, db) = open_copy(places)?;
    let mut stmt = db.prepare(
        "SELECT p.url, COALESCE(b.title, ''), COALESCE(f.title, '') FROM moz_bookmarks b
         JOIN moz_places p ON p.id = b.fk LEFT JOIN moz_bookmarks f ON f.id = b.parent
         WHERE b.type = 1 AND p.url NOT LIKE 'place:%'",
    )?;
    let marks = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
    Ok(marks)
}

/// Every page of a Firefox or Zen `places.sqlite`, at its last visit.
pub fn firefox_visits(places: &Path) -> anyhow::Result<Vec<Visit>> {
    let (_dir, db) = open_copy(places)?;
    let mut stmt =
        db.prepare("SELECT url, COALESCE(title, ''), last_visit_date FROM moz_places WHERE last_visit_date > 0 AND url LIKE 'http%'")?;
    let visits = stmt
        .query_map([], |r| Ok(Visit { url: r.get(0)?, title: r.get(1)?, visited_at: r.get::<_, i64>(2)? / 1_000_000 }))?
        .collect::<Result<_, _>>()?;
    Ok(visits)
}

/// A copy of an sqlite file (and its WAL) in a temp folder: the browser may hold a lock on it.
pub(crate) fn open_copy(path: &Path) -> anyhow::Result<(tempfile::TempDir, Connection)> {
    let dir = tempfile::tempdir()?;
    let name = path.file_name().unwrap_or_default();
    let copy = dir.path().join(name);
    std::fs::copy(path, &copy)?;
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    if Path::new(&wal).exists() {
        let mut to = copy.as_os_str().to_owned();
        to.push("-wal");
        std::fs::copy(&wal, &to)?;
    }
    let db = Connection::open(&copy)?;
    Ok((dir, db))
}

/// Profile folders with a `places.sqlite`, from a Firefox-style `profiles.ini` in `root`.
pub fn firefox_profiles(root: &Path) -> Vec<PathBuf> {
    let ini = std::fs::read_to_string(root.join("profiles.ini")).unwrap_or_default();
    let mut out = Vec::new();
    let (mut path, mut relative) = (None::<String>, true);
    for line in ini.lines().chain(std::iter::once("[end]")) {
        let line = line.trim();
        if line.starts_with('[') {
            if let Some(p) = path.take() {
                let dir = if relative { root.join(&p) } else { PathBuf::from(&p) };
                if dir.join("places.sqlite").exists() && !out.contains(&dir) {
                    out.push(dir);
                }
            }
            relative = true;
        } else if let Some(v) = line.strip_prefix("Path=") {
            path = Some(v.to_string());
        } else if let Some(v) = line.strip_prefix("IsRelative=") {
            relative = v == "1";
        }
    }
    out
}

/// (url, title, folder) of every bookmark in Safari's Bookmarks.plist converted to XML. Folder is
/// "" (Safari keeps its folders in nested lists; Kite keeps them flat).
pub fn safari_bookmarks(xml: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find("<key>URLString</key>") {
        let before = &rest[..at];
        let after = &rest[at + "<key>URLString</key>".len()..];
        // The title is in this bookmark's URIDictionary, just before URLString (keys are sorted).
        let title = before
            .rfind("<key>URIDictionary</key>")
            .map(|i| &before[i..])
            .and_then(|d| d.find("<key>title</key>").map(|j| &d[j..]))
            .and_then(next_string)
            .unwrap_or_default();
        if let Some(url) = next_string(after) {
            if url.starts_with("http") {
                out.push((url, title, String::new()));
            }
        }
        rest = after;
    }
    out
}

/// Arc keeps no Bookmarks file: its spaces' pinned tabs and its Favorites are in `StorableSidebar.json`.
/// (url, title, folder): folder "Arc/<space>[/<folder>...]" or "Arc/Favorites".
pub fn arc_sidebar(json: &str) -> Vec<(String, String, String)> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let mut out = Vec::new();
    for container in v["sidebar"]["containers"].as_array().into_iter().flatten() {
        let items: HashMap<&str, &serde_json::Value> = container["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| Some((i["id"].as_str()?, i)))
            .collect();
        for space in container["spaces"].as_array().into_iter().flatten().filter(|s| s.is_object()) {
            let name = space["title"].as_str().filter(|t| !t.is_empty()).unwrap_or("Space");
            // ["pinned", <id>, "unpinned", <id>]
            let ids: Vec<&str> = space["containerIDs"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect();
            if let Some(i) = ids.iter().position(|x| *x == "pinned") {
                if let Some(id) = ids.get(i + 1) {
                    arc_walk(&items, id, &format!("Arc/{name}"), &mut out);
                }
            }
        }
        // [{profile}, <id>, {profile}, <id>]
        for id in container["topAppsContainerIDs"].as_array().into_iter().flatten().filter_map(|x| x.as_str()) {
            arc_walk(&items, id, "Arc/Favorites", &mut out);
        }
    }
    out
}

fn arc_walk(items: &HashMap<&str, &serde_json::Value>, id: &str, folder: &str, out: &mut Vec<(String, String, String)>) {
    let Some(node) = items.get(id) else { return };
    for child in node["childrenIds"].as_array().into_iter().flatten().filter_map(|c| c.as_str()) {
        let Some(item) = items.get(child) else { continue };
        let data = &item["data"];
        if let Some(url) = data["tab"]["savedURL"].as_str() {
            let title = item["title"].as_str().filter(|t| !t.is_empty()).or(data["tab"]["savedTitle"].as_str()).unwrap_or("");
            if url.starts_with("http") {
                out.push((url.to_string(), title.to_string(), folder.to_string()));
            }
        } else if data["list"].is_object() {
            let name = item["title"].as_str().filter(|t| !t.is_empty()).unwrap_or("Folder");
            arc_walk(items, child, &format!("{folder}/{name}"), out);
        }
    }
}

/// Ask keeps its bookmarks and pinned tabs in `AskBrowser/app.json`, not in a Chromium Bookmarks file.
/// (url, title, folder): "Ask[/<folder>]" for bookmarks, "Ask/<space>" for pinned tabs.
pub fn ask_bookmarks(json: &str) -> Vec<(String, String, String)> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let mut out = Vec::new();
    for b in v["bookmarks"].as_array().into_iter().flatten() {
        let (Some(url), title) = (b["url"].as_str(), b["title"].as_str().unwrap_or("")) else { continue };
        let folder = match b["folder"].as_str().filter(|f| !f.is_empty()) {
            Some(f) => format!("Ask/{f}"),
            None => "Ask".to_string(),
        };
        out.push((url.to_string(), title.to_string(), folder));
    }
    let bar = &v["left_sidebar"];
    let space_name = |id: &serde_json::Value| {
        bar["spaces"].as_array().into_iter().flatten().find(|s| s["id"] == *id).and_then(|s| s["name"].as_str()).unwrap_or("Space")
    };
    for t in bar["tabs"].as_array().into_iter().flatten().filter(|t| t["pin"].as_bool() == Some(true)) {
        let Some(url) = t["url"].as_str().filter(|u| u.starts_with("http")) else { continue };
        out.push((url.to_string(), t["title"].as_str().unwrap_or("").to_string(), format!("Ask/{}", space_name(&t["space"]))));
    }
    out
}

/// The extensions installed in a Chromium profile: (id, name), from `Extensions/<id>/<version>/manifest.json`
/// (a `__MSG_x__` name is looked up in the default locale's messages).
pub fn chrome_extensions(profile: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for ext in std::fs::read_dir(profile.join("Extensions")).into_iter().flatten().flatten() {
        let id = ext.file_name().to_string_lossy().into_owned();
        let Some(version) = std::fs::read_dir(ext.path()).into_iter().flatten().flatten().map(|v| v.path()).find(|v| v.join("manifest.json").exists()) else {
            continue;
        };
        let manifest: serde_json::Value =
            std::fs::read_to_string(version.join("manifest.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let mut name = manifest["name"].as_str().unwrap_or(&id).to_string();
        if let Some(key) = name.strip_prefix("__MSG_").and_then(|n| n.strip_suffix("__")) {
            let locale = manifest["default_locale"].as_str().unwrap_or("en");
            let messages: serde_json::Value = std::fs::read_to_string(version.join("_locales").join(locale).join("messages.json"))
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or_default();
            // Message keys are case-insensitive.
            let found = messages.as_object().and_then(|m| m.iter().find(|(k, _)| k.eq_ignore_ascii_case(key))).and_then(|(_, v)| v["message"].as_str());
            name = found.unwrap_or(&id).to_string();
        }
        out.push((id, name));
    }
    out.sort();
    out
}

/// The text of the first `<string>` in `s`, unescaped.
fn next_string(s: &str) -> Option<String> {
    let start = s.find("<string>")? + "<string>".len();
    let end = s[start..].find("</string>")? + start;
    Some(
        s[start..end]
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("kite.db")).unwrap();
        (dir, s)
    }

    #[test]
    fn firefox_places_and_profiles() {
        let root = tempfile::tempdir().unwrap();
        let prof = root.path().join("Profiles/abc.default-release");
        std::fs::create_dir_all(&prof).unwrap();
        std::fs::write(
            root.path().join("profiles.ini"),
            "[General]\nStartWithLastProfile=1\n\n[Profile1]\nName=old\nIsRelative=1\nPath=Profiles/gone\n\n\
             [Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/abc.default-release\nDefault=1\n",
        )
        .unwrap();
        let db = Connection::open(prof.join("places.sqlite")).unwrap();
        db.execute_batch(
            "CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url TEXT, title TEXT, last_visit_date INTEGER);
             CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, parent INTEGER, title TEXT);
             INSERT INTO moz_places VALUES (1, 'https://rust-lang.org/', 'Rust', 1700000000000000);
             INSERT INTO moz_places VALUES (2, 'https://example.com/', NULL, 0);
             INSERT INTO moz_places VALUES (3, 'place:sort=8', 'Recent', 0);
             INSERT INTO moz_bookmarks VALUES (10, 2, NULL, 1, 'toolbar');
             INSERT INTO moz_bookmarks VALUES (11, 1, 2, 10, 'Example');
             INSERT INTO moz_bookmarks VALUES (12, 1, 3, 10, 'Recent tags');",
        )
        .unwrap();
        drop(db);
        assert_eq!(firefox_profiles(root.path()), vec![prof.clone()]);
        let (_d, mut s) = store();
        assert_eq!(s.import_firefox(&prof.join("places.sqlite")).unwrap(), (1, 1));
        let marks = s.list_bookmarks(None).unwrap();
        assert_eq!((marks[0].url.as_str(), marks[0].title.as_str(), marks[0].folder.as_str()), ("https://example.com/", "Example", "toolbar"));
        let v = s.recent(10).unwrap();
        assert_eq!((v[0].url.as_str(), v[0].visited_at), ("https://rust-lang.org/", 1_700_000_000));
        assert_eq!(s.search_history("rust", 5).unwrap().len(), 1);
    }

    #[test]
    fn safari_history_db() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("History.db");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE history_items (id INTEGER PRIMARY KEY, url TEXT, visit_count INTEGER);
             CREATE TABLE history_visits (id INTEGER PRIMARY KEY, history_item INTEGER, visit_time REAL, title TEXT);
             INSERT INTO history_items VALUES (1, 'https://apple.com/', 2);
             INSERT INTO history_visits VALUES (1, 1, 700000000.0, 'Apple old');
             INSERT INTO history_visits VALUES (2, 1, 721692800.5, 'Apple');",
        )
        .unwrap();
        drop(db);
        let (_d, mut s) = store();
        assert_eq!(s.import_safari_history(&path).unwrap(), 1);
        let v = s.recent(10).unwrap();
        assert_eq!((v[0].url.as_str(), v[0].title.as_str(), v[0].visited_at), ("https://apple.com/", "Apple", 1_700_000_000));
    }

    #[test]
    fn safari_bookmarks_xml() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>Children</key><array>
  <dict><key>Title</key><string>BookmarksBar</string><key>Children</key><array>
    <dict><key>URIDictionary</key><dict><key>title</key><string>Tom &amp; Jerry</string></dict>
      <key>URLString</key><string>https://example.com/?a=1&amp;b=2</string><key>WebBookmarkType</key><string>WebBookmarkTypeLeaf</string></dict>
    <dict><key>URLString</key><string>https://no-title.com/</string></dict>
    <dict><key>URIDictionary</key><dict><key>title</key><string>JS</string></dict>
      <key>URLString</key><string>javascript:alert(1)</string></dict>
  </array></dict>
</array></dict></plist>"#;
        let got = safari_bookmarks(xml);
        assert_eq!(
            got,
            vec![
                ("https://example.com/?a=1&b=2".to_string(), "Tom & Jerry".to_string(), String::new()),
                ("https://no-title.com/".to_string(), String::new(), String::new()),
            ]
        );
    }
    #[test]
    fn visits_imported_twice_are_kept_once() {
        let (_d, mut s) = store();
        let v = vec![Visit { url: "https://a.com/".into(), title: "A".into(), visited_at: 10 }];
        assert_eq!(s.import_visits(&v).unwrap(), 1);
        assert_eq!(s.import_visits(&v).unwrap(), 0);
        assert_eq!(s.recent(10).unwrap().len(), 1);
    }

    #[test]
    fn arc_sidebar_spaces_folders_and_favorites() {
        let json = r#"{"sidebar":{"containers":[{"global":{}},{
            "spaces":["S1",{"id":"S1","title":"Work","containerIDs":["pinned","P1","unpinned","U1"]},
                      "S2",{"id":"S2","containerIDs":["pinned","P2","unpinned","U2"]}],
            "topAppsContainerIDs":[{"default":true},"T1"],
            "items":["P1",{"id":"P1","data":{"itemContainer":{}},"childrenIds":["a","f"]},
              "a",{"id":"a","title":null,"data":{"tab":{"savedURL":"https://linear.app/","savedTitle":"Linear"}},"childrenIds":[]},
              "f",{"id":"f","title":"Docs","data":{"list":{}},"childrenIds":["b"]},
              "b",{"id":"b","title":"Rust","data":{"tab":{"savedURL":"https://doc.rust-lang.org/","savedTitle":"x"}},"childrenIds":[]},
              {"id":"P2","data":{"itemContainer":{}},"childrenIds":["c"]},
              {"id":"c","title":"","data":{"tab":{"savedURL":"arc://settings","savedTitle":"Settings"}},"childrenIds":[]},
              {"id":"U1","data":{"itemContainer":{}},"childrenIds":["d"]},
              {"id":"d","title":"Today","data":{"tab":{"savedURL":"https://unpinned.com/","savedTitle":"U"}},"childrenIds":[]},
              {"id":"T1","data":{"itemContainer":{}},"childrenIds":["e"]},
              {"id":"e","title":"","data":{"tab":{"savedURL":"https://mail.google.com/","savedTitle":"Gmail"}},"childrenIds":[]}]}]}}"#;
        let t = |u: &str, n: &str, f: &str| (u.to_string(), n.to_string(), f.to_string());
        assert_eq!(
            arc_sidebar(json),
            vec![
                t("https://linear.app/", "Linear", "Arc/Work"),
                t("https://doc.rust-lang.org/", "Rust", "Arc/Work/Docs"),
                t("https://mail.google.com/", "Gmail", "Arc/Favorites"),
            ]
        );
        assert!(arc_sidebar("not json").is_empty());
    }

    #[test]
    fn ask_app_json_bookmarks_and_pins() {
        let json = r#"{"bookmarks":[{"url":"https://a.com/","title":"A","folder":""},{"url":"https://b.com/","title":"B","folder":"Work"}],
            "left_sidebar":{"spaces":[{"id":1,"name":"Home"}],"tabs":[
              {"id":5,"space":1,"title":"Mail","url":"https://mail.google.com/","pin":true},
              {"id":6,"space":1,"title":"Tmp","url":"https://tmp.com/","pin":false}]}}"#;
        let t = |u: &str, n: &str, f: &str| (u.to_string(), n.to_string(), f.to_string());
        assert_eq!(
            ask_bookmarks(json),
            vec![t("https://a.com/", "A", "Ask"), t("https://b.com/", "B", "Ask/Work"), t("https://mail.google.com/", "Mail", "Ask/Home")]
        );
    }

    #[test]
    fn extensions_with_localized_names() {
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("Extensions/aaaa/1.0_0");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(plain.join("manifest.json"), r#"{"name":"uBlock Origin Lite"}"#).unwrap();
        let msg = dir.path().join("Extensions/bbbb/2.1_0");
        std::fs::create_dir_all(msg.join("_locales/en")).unwrap();
        std::fs::write(msg.join("manifest.json"), r#"{"name":"__MSG_appName__","default_locale":"en"}"#).unwrap();
        std::fs::write(msg.join("_locales/en/messages.json"), r#"{"APPNAME":{"message":"1Password"}}"#).unwrap();
        std::fs::create_dir_all(dir.path().join("Extensions/Temp")).unwrap();
        assert_eq!(
            chrome_extensions(dir.path()),
            vec![("aaaa".to_string(), "uBlock Origin Lite".to_string()), ("bbbb".to_string(), "1Password".to_string())]
        );
        assert!(chrome_extensions(&dir.path().join("none")).is_empty());
    }
}
