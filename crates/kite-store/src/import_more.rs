//! Importing from Firefox and Zen (`places.sqlite`) and Safari (`History.db`, `Bookmarks.plist`
//! as XML: run `plutil -convert xml1 -o - Bookmarks.plist` first).
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};

use crate::{now, Store, Visit};

/// Seconds between 1970-01-01 and 2001-01-01 (Safari's epoch).
const SAFARI_EPOCH_OFFSET: f64 = 978_307_200.0;

impl Store {
    /// Insert visits (history and its search index) in one transaction.
    pub fn import_visits(&mut self, visits: &[Visit]) -> anyhow::Result<usize> {
        let tx = self.conn.transaction()?;
        for v in visits {
            tx.execute("INSERT INTO history (url, title, visited_at) VALUES (?1, ?2, ?3)", params![v.url, v.title, v.visited_at])?;
            tx.execute(
                "INSERT INTO history_fts (rowid, title, url) VALUES (?1, ?2, ?3)",
                params![tx.last_insert_rowid(), v.title, v.url],
            )?;
        }
        tx.commit()?;
        Ok(visits.len())
    }

    /// Insert (url, title, folder) bookmarks; ones already there are skipped.
    pub fn import_bookmark_list(&mut self, list: &[(String, String, String)]) -> anyhow::Result<usize> {
        let tx = self.conn.transaction()?;
        for (url, title, folder) in list {
            tx.execute(
                "INSERT OR IGNORE INTO bookmarks (url, title, folder, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![url, title, folder, now()],
            )?;
        }
        tx.commit()?;
        Ok(list.len())
    }

    /// Bookmarks and history of a Firefox or Zen profile's `places.sqlite`. Returns (bookmarks, visits).
    pub fn import_firefox(&mut self, places: &Path) -> anyhow::Result<(usize, usize)> {
        let (_dir, db) = open_copy(places)?;
        let mut stmt = db.prepare(
            "SELECT p.url, COALESCE(b.title, ''), COALESCE(f.title, '') FROM moz_bookmarks b
             JOIN moz_places p ON p.id = b.fk LEFT JOIN moz_bookmarks f ON f.id = b.parent
             WHERE b.type = 1 AND p.url NOT LIKE 'place:%'",
        )?;
        let marks: Vec<(String, String, String)> =
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;
        let mut stmt = db.prepare(
            "SELECT url, COALESCE(title, ''), last_visit_date FROM moz_places WHERE last_visit_date > 0 AND url LIKE 'http%'",
        )?;
        let visits: Vec<Visit> = stmt
            .query_map([], |r| Ok(Visit { url: r.get(0)?, title: r.get(1)?, visited_at: r.get::<_, i64>(2)? / 1_000_000 }))?
            .collect::<Result<_, _>>()?;
        Ok((self.import_bookmark_list(&marks)?, self.import_visits(&visits)?))
    }

    /// Safari's `History.db` (needs Full Disk Access). One row per page, at its last visit.
    pub fn import_safari_history(&mut self, history: &Path) -> anyhow::Result<usize> {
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
        self.import_visits(&visits)
    }
}

/// A copy of an sqlite file (and its WAL) in a temp folder: the browser may hold a lock on it.
fn open_copy(path: &Path) -> anyhow::Result<(tempfile::TempDir, Connection)> {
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
}
