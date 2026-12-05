use std::path::Path;

use rusqlite::{params, Connection, OpenFlags};

use crate::{fts_query, now, Store};

#[derive(Debug, Clone, PartialEq)]
pub struct Visit {
    pub url: String,
    pub title: String,
    pub visited_at: i64,
}

/// Seconds between 1601-01-01 (Chromium epoch) and 1970-01-01.
const CHROME_EPOCH_OFFSET: i64 = 11_644_473_600;

impl Store {
    pub fn add_visit(&self, url: &str, title: &str) -> anyhow::Result<()> {
        self.insert_visit(url, title, now())
    }

    fn insert_visit(&self, url: &str, title: &str, visited_at: i64) -> anyhow::Result<()> {
        self.conn.execute(
            "INSERT INTO history (url, title, visited_at) VALUES (?1, ?2, ?3)",
            params![url, title, visited_at],
        )?;
        let id = self.conn.last_insert_rowid();
        self.conn.execute(
            "INSERT INTO history_fts (rowid, title, url) VALUES (?1, ?2, ?3)",
            params![id, title, url],
        )?;
        Ok(())
    }

    /// The page's title arrived after its visit was recorded: set it on the
    /// latest visit of `url`.
    pub fn set_visit_title(&self, url: &str, title: &str) -> anyhow::Result<()> {
        let id: Option<i64> = self
            .conn
            .query_row("SELECT MAX(id) FROM history WHERE url = ?1", params![url], |r| r.get(0))?;
        let Some(id) = id else { return Ok(()) };
        self.conn.execute("UPDATE history SET title = ?1 WHERE id = ?2", params![title, id])?;
        self.conn.execute("UPDATE history_fts SET title = ?1 WHERE rowid = ?2", params![title, id])?;
        Ok(())
    }

    pub fn search_history(&self, query: &str, limit: usize) -> anyhow::Result<Vec<Visit>> {
        let Some(q) = fts_query(query) else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn.prepare(
            "SELECT h.url, h.title, h.visited_at FROM history_fts f
             JOIN history h ON h.id = f.rowid
             WHERE history_fts MATCH ?1
             ORDER BY bm25(history_fts), h.visited_at DESC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![q, limit as i64], row_to_visit)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn recent(&self, limit: usize) -> anyhow::Result<Vec<Visit>> {
        let mut stmt = self.conn.prepare(
            "SELECT url, title, visited_at FROM history ORDER BY visited_at DESC, id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], row_to_visit)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Whether the user visited a page of `origin` (`https://a.com`) before `before` (unix seconds).
    pub fn visited_origin_before(&self, origin: &str, before: i64) -> anyhow::Result<bool> {
        let found: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM history WHERE visited_at < ?2
               AND (url = ?1 OR substr(url, 1, length(?1) + 1) IN (?1 || '/', ?1 || '?', ?1 || '#')))",
            params![origin, before],
            |r| r.get(0),
        )?;
        Ok(found)
    }

    /// Delete visits older than `days` days. Returns how many were deleted.
    pub fn delete_history_older_than(&self, days: u32) -> anyhow::Result<usize> {
        let cutoff = now() - days as i64 * 86_400;
        self.conn.execute(
            "DELETE FROM history_fts WHERE rowid IN (SELECT id FROM history WHERE visited_at < ?1)",
            params![cutoff],
        )?;
        let n = self
            .conn
            .execute("DELETE FROM history WHERE visited_at < ?1", params![cutoff])?;
        Ok(n)
    }

    /// Import the `urls` table of a Chromium "History" sqlite file.
    /// The file is copied to a temp file first because the browser may hold a lock on it.
    /// Returns how many visits were imported.
    pub fn import_chrome_history(&mut self, path: &Path) -> anyhow::Result<usize> {
        let tmp = tempfile::NamedTempFile::new()?;
        std::fs::copy(path, tmp.path())?;
        let src = Connection::open_with_flags(tmp.path(), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let mut stmt =
            src.prepare("SELECT url, title, last_visit_time FROM urls WHERE last_visit_time > 0")?;
        let rows = stmt.query_map([], |r| {
            let t: i64 = r.get(2)?;
            Ok(Visit {
                url: r.get(0)?,
                title: r.get(1)?,
                visited_at: t / 1_000_000 - CHROME_EPOCH_OFFSET,
            })
        })?;
        let visits: Vec<Visit> = rows.collect::<Result<_, _>>()?;

        let tx = self.conn.transaction()?;
        for v in &visits {
            tx.execute(
                "INSERT INTO history (url, title, visited_at) VALUES (?1, ?2, ?3)",
                params![v.url, v.title, v.visited_at],
            )?;
            tx.execute(
                "INSERT INTO history_fts (rowid, title, url) VALUES (?1, ?2, ?3)",
                params![tx.last_insert_rowid(), v.title, v.url],
            )?;
        }
        tx.commit()?;
        Ok(visits.len())
    }
}

fn row_to_visit(r: &rusqlite::Row) -> rusqlite::Result<Visit> {
    Ok(Visit {
        url: r.get(0)?,
        title: r.get(1)?,
        visited_at: r.get(2)?,
    })
}

#[cfg(test)]
impl Store {
    pub(crate) fn add_visit_at(&self, url: &str, title: &str, visited_at: i64) {
        self.insert_visit(url, title, visited_at).unwrap();
    }
}
