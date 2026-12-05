use rusqlite::params;

use crate::{fts_query, now, Store};

#[derive(Debug, Clone, PartialEq)]
pub struct Memory {
    pub id: i64,
    pub text: String,
    pub tags: String,
    pub created_at: i64,
}

impl Store {
    /// Store a memory note. `tags` is a free string, e.g. "work rust". Returns its id.
    pub fn memory_write(&self, text: &str, tags: &str) -> anyhow::Result<i64> {
        self.conn.execute(
            "INSERT INTO memory (text, tags, created_at) VALUES (?1, ?2, ?3)",
            params![text, tags, now()],
        )?;
        let id = self.conn.last_insert_rowid();
        self.conn.execute(
            "INSERT INTO memory_fts (rowid, text, tags) VALUES (?1, ?2, ?3)",
            params![id, text, tags],
        )?;
        Ok(id)
    }

    /// Full-text search over text and tags, best match (bm25) first.
    pub fn memory_search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<Memory>> {
        let Some(q) = fts_query(query) else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn.prepare(
            "SELECT m.id, m.text, m.tags, m.created_at FROM memory_fts f
             JOIN memory m ON m.id = f.rowid
             WHERE memory_fts MATCH ?1
             ORDER BY bm25(memory_fts)
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![q, limit as i64], |r| {
            Ok(Memory {
                id: r.get(0)?,
                text: r.get(1)?,
                tags: r.get(2)?,
                created_at: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Newest first.
    pub fn memory_list(&self, limit: usize) -> anyhow::Result<Vec<Memory>> {
        let mut stmt = self.conn.prepare("SELECT id, text, tags, created_at FROM memory ORDER BY id DESC LIMIT ?1")?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok(Memory { id: r.get(0)?, text: r.get(1)?, tags: r.get(2)?, created_at: r.get(3)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn memory_update(&self, id: i64, text: &str, tags: &str) -> anyhow::Result<()> {
        self.conn.execute("UPDATE memory SET text = ?1, tags = ?2 WHERE id = ?3", params![text, tags, id])?;
        self.conn.execute("DELETE FROM memory_fts WHERE rowid = ?1", params![id])?;
        self.conn.execute("INSERT INTO memory_fts (rowid, text, tags) VALUES (?1, ?2, ?3)", params![id, text, tags])?;
        Ok(())
    }

    pub fn memory_delete(&self, id: i64) -> anyhow::Result<()> {
        self.conn
            .execute("DELETE FROM memory_fts WHERE rowid = ?1", params![id])?;
        self.conn
            .execute("DELETE FROM memory WHERE id = ?1", params![id])?;
        Ok(())
    }
}
