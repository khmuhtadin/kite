use std::path::Path;

use rusqlite::params;
use serde_json::Value;

use crate::{now, Store};

#[derive(Debug, Clone, PartialEq)]
pub struct Bookmark {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub folder: String,
}

impl Store {
    /// Add a bookmark. Adding the same url to the same folder again does nothing.
    pub fn add_bookmark(&self, url: &str, title: &str, folder: &str) -> anyhow::Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO bookmarks (url, title, folder, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![url, title, folder, now()],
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
            "SELECT id, url, title, folder FROM bookmarks
             WHERE ?1 IS NULL OR folder = ?1
             ORDER BY folder, id",
        )?;
        let rows = stmt.query_map(params![folder], |r| {
            Ok(Bookmark {
                id: r.get(0)?,
                url: r.get(1)?,
                title: r.get(2)?,
                folder: r.get(3)?,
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
        let sql = format!("SELECT id, url, title, folder FROM bookmarks WHERE {cond} GROUP BY url ORDER BY length(url) LIMIT {limit}");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(words), |r| {
            Ok(Bookmark { id: r.get(0)?, url: r.get(1)?, title: r.get(2)?, folder: r.get(3)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Import a Chromium-format "Bookmarks" JSON file (Chrome, Arc, Aside, Ask...).
    /// Folders become "Root/Sub/Sub" strings. Returns how many bookmarks were read.
    pub fn import_chrome_bookmarks(&mut self, path: &Path) -> anyhow::Result<usize> {
        let json: Value = serde_json::from_slice(&std::fs::read(path)?)?;
        let mut found = Vec::new();
        if let Some(roots) = json["roots"].as_object() {
            for root in roots.values() {
                collect(root, "", &mut found);
            }
        }

        let tx = self.conn.transaction()?;
        for (url, title, folder) in &found {
            tx.execute(
                "INSERT OR IGNORE INTO bookmarks (url, title, folder, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![url, title, folder, now()],
            )?;
        }
        tx.commit()?;
        Ok(found.len())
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
