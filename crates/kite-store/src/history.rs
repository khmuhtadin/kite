use std::path::Path;

use rusqlite::params;

use crate::{fts_query, now, Store};

#[derive(Debug, Clone, PartialEq)]
pub struct Visit {
    pub url: String,
    pub title: String,
    pub visited_at: i64,
}

/// Visits keep the Kite `profile` they were made in (imports tag theirs); an older kite.db gets the column at open.
pub(crate) fn migrate(conn: &rusqlite::Connection) -> anyhow::Result<()> {
    let mut stmt = conn.prepare("SELECT name FROM pragma_table_info('history')")?;
    let columns: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    if !columns.iter().any(|c| c == "profile") {
        conn.execute_batch("ALTER TABLE history ADD COLUMN profile TEXT NOT NULL DEFAULT 'default'")?;
    }
    Ok(())
}

/// Seconds between 1601-01-01 (Chromium epoch) and 1970-01-01.
const CHROME_EPOCH_OFFSET: i64 = 11_644_473_600;

impl Store {
    pub fn add_visit(&self, url: &str, title: &str) -> anyhow::Result<()> {
        self.insert_visit(url, title, now())
    }

    fn insert_visit(&self, url: &str, title: &str, visited_at: i64) -> anyhow::Result<()> {
        if !worth_keeping(url) {
            return Ok(());
        }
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
             WHERE history_fts MATCH ?1 AND length(h.url) <= 2048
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

    /// Import the `urls` table of a Chromium "History" sqlite file (copied first, with its WAL: the browser may
    /// hold a lock and keep its newest pages there). Returns how many visits were new.
    pub fn import_chrome_history(&mut self, path: &Path) -> anyhow::Result<usize> {
        self.import_chrome_history_in(path, "default")
    }

    /// `import_chrome_history` into Kite profile `profile`.
    pub fn import_chrome_history_in(&mut self, path: &Path, profile: &str) -> anyhow::Result<usize> {
        let (_dir, src) = crate::import_more::open_copy(path)?;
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
        self.import_visits_in(&visits, profile)
    }
}

/// A page worth a history entry: not a data: or blob: URL, nor one over 2 KB (a whole page in a data: URL is
/// megabytes, too much to search or show).
pub(crate) fn worth_keeping(url: &str) -> bool {
    url.len() <= 2048 && !url.starts_with("data:") && !url.starts_with("blob:")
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
