use std::path::Path;

use rusqlite::params;
use serde_json::Value;

use crate::{now, Store};

/// Bookmarks keep a `position` within their folder (the sidebar's order) and the Kite `profile` they belong to
/// (one url can be in the same folder of two profiles); an older kite.db gets them at open.
pub(crate) fn migrate(conn: &rusqlite::Connection) -> anyhow::Result<()> {
    let mut stmt = conn.prepare("SELECT name FROM pragma_table_info('bookmarks')")?;
    let columns: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    if !columns.iter().any(|c| c == "position") {
        conn.execute_batch("ALTER TABLE bookmarks ADD COLUMN position INTEGER NOT NULL DEFAULT 0")?;
    }
    if !columns.iter().any(|c| c == "profile") {
        // The unique key changes, so the table is made again.
        conn.execute_batch(
            "BEGIN;
             ALTER TABLE bookmarks RENAME TO bookmarks_old;
             CREATE TABLE bookmarks (id INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL, folder TEXT NOT NULL,
               created_at INTEGER NOT NULL, position INTEGER NOT NULL DEFAULT 0, profile TEXT NOT NULL DEFAULT 'default',
               UNIQUE(url, folder, profile));
             INSERT INTO bookmarks (id, url, title, folder, created_at, position)
               SELECT id, url, title, folder, created_at, position FROM bookmarks_old;
             DROP TABLE bookmarks_old;
             COMMIT;",
        )?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bookmark {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub folder: String,
    /// The Kite profile it belongs to ("default" unless imported into another).
    pub profile: String,
}

impl Store {
    /// Add a bookmark at the end of its folder in `profile`. Adding the same url to the same folder again does
    /// nothing.
    pub fn add_bookmark(&self, url: &str, title: &str, folder: &str, profile: &str) -> anyhow::Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO bookmarks (url, title, folder, created_at, position, profile)
             VALUES (?1, ?2, ?3, ?4, (SELECT COALESCE(MAX(position), -1) + 1 FROM bookmarks WHERE folder = ?3 AND profile = ?5), ?5)",
            params![url, title, folder, now(), profile],
        )?;
        Ok(())
    }

    /// Add a bookmark at `index` in its folder (0-based; past the end: last). Already in that folder: it moves there.
    pub fn add_bookmark_at(&mut self, url: &str, title: &str, folder: &str, profile: &str, index: usize) -> anyhow::Result<()> {
        self.add_bookmark(url, title, folder, profile)?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM bookmarks WHERE url = ?1 AND folder = ?2 AND profile = ?3",
            params![url, folder, profile],
            |r| r.get(0),
        )?;
        self.move_bookmark(id, folder, index)
    }

    /// The ids of the bookmarks of `url` (any folder) in `profile`.
    pub fn bookmarks_of(&self, url: &str, profile: &str) -> anyhow::Result<Vec<i64>> {
        let mut stmt = self.conn.prepare("SELECT id FROM bookmarks WHERE url = ?1 AND profile = ?2")?;
        let rows = stmt.query_map(params![url, profile], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Put a bookmark in `folder` at `index` (0-based; past the end: last) among its profile's. The same url
    /// already in that folder is replaced by it.
    pub fn move_bookmark(&mut self, id: i64, folder: &str, index: usize) -> anyhow::Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE OR REPLACE bookmarks SET folder = ?1 WHERE id = ?2", params![folder, id])?;
        let mut ids: Vec<i64> = {
            let mut stmt = tx.prepare("SELECT id FROM bookmarks WHERE folder = ?1 AND id != ?2
                 AND profile = (SELECT profile FROM bookmarks WHERE id = ?2) ORDER BY position, id",
            )?;
            let rows = stmt.query_map(params![folder, id], |r| r.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        ids.insert(index.min(ids.len()), id);
        for (position, id) in ids.iter().enumerate() {
            tx.execute("UPDATE bookmarks SET position = ?1 WHERE id = ?2", params![position as i64, id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Rename a folder of `profile`, and the folders inside it ("A" to "B" makes "A/C" "B/C").
    pub fn rename_bookmark_folder(&self, from: &str, to: &str, profile: &str) -> anyhow::Result<()> {
        self.conn.execute(
            "UPDATE OR REPLACE bookmarks SET folder = ?2 || substr(folder, length(?1) + 1)
             WHERE profile = ?3 AND (folder = ?1 OR substr(folder, 1, length(?1) + 1) = ?1 || '/')",
            params![from, to, profile],
        )?;
        Ok(())
    }

    pub fn remove_bookmark(&self, id: i64) -> anyhow::Result<()> {
        self.conn
            .execute("DELETE FROM bookmarks WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// List bookmarks, all of them or only one folder.
    pub fn list_bookmarks(&self, folder: Option<&str>) -> anyhow::Result<Vec<Bookmark>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, url, title, folder, profile FROM bookmarks
             WHERE ?1 IS NULL OR folder = ?1
             ORDER BY folder, position, id",
        )?;
        let rows = stmt.query_map(params![folder], |r| {
            Ok(Bookmark {
                id: r.get(0)?,
                url: r.get(1)?,
                title: r.get(2)?,
                folder: r.get(3)?,
                profile: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Bookmarks whose title or url contains every word of `query` (case-insensitive), one per url.
    pub fn search_bookmarks(&self, query: &str, limit: usize) -> anyhow::Result<Vec<Bookmark>> {
        let words: Vec<String> = query.split_whitespace().map(|w| format!("%{}%", w.to_lowercase())).collect();
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let cond = vec!["lower(title || ' ' || url) LIKE ?"; words.len()].join(" AND ");
        let sql = format!("SELECT id, url, title, folder, profile FROM bookmarks WHERE {cond} GROUP BY url ORDER BY length(url) LIMIT {limit}");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(words), |r| {
            Ok(Bookmark { id: r.get(0)?, url: r.get(1)?, title: r.get(2)?, folder: r.get(3)?, profile: r.get(4)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Import a Chromium-format "Bookmarks" JSON file (Chrome, Arc, Aside, Ask...).
    /// Folders become "Root/Sub/Sub" strings. Returns how many bookmarks were new.
    pub fn import_chrome_bookmarks(&mut self, path: &Path) -> anyhow::Result<usize> {
        let json: Value = serde_json::from_slice(&std::fs::read(path)?)?;
        let mut found = Vec::new();
        if let Some(roots) = json["roots"].as_object() {
            for root in roots.values() {
                collect(root, "", &mut found);
            }
        }
        self.import_bookmark_list(&found)
    }
}

/// Walk a bookmark node, pushing (url, title, folder) for every url node.
fn collect(node: &Value, parent: &str, out: &mut Vec<(String, String, String)>) {
    let name = node["name"].as_str().unwrap_or("");
    match node["type"].as_str() {
        Some("url") => {
            if let Some(url) = node["url"].as_str() {
                out.push((url.to_string(), name.to_string(), parent.to_string()));
            }
        }
        Some("folder") => {
            let folder = if parent.is_empty() {
                name.to_string()
            } else {
                format!("{parent}/{name}")
            };
            if let Some(children) = node["children"].as_array() {
                for child in children {
                    collect(child, &folder, out);
                }
            }
        }
        _ => {}
    }
}
