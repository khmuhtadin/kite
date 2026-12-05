use rusqlite::{params, OptionalExtension};
use serde_json::Value;

use crate::{now, Store};

impl Store {
    /// Save spaces + tabs as one JSON blob, replacing the previous one.
    pub fn save_session(&self, session: &Value) -> anyhow::Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO session (id, json, saved_at) VALUES (1, ?1, ?2)",
            params![session.to_string(), now()],
        )?;
        Ok(())
    }

    pub fn load_session(&self) -> anyhow::Result<Option<Value>> {
        let json: Option<String> = self
            .conn
            .query_row("SELECT json FROM session WHERE id = 1", [], |r| r.get(0))
            .optional()?;
        Ok(match json {
            Some(s) => Some(serde_json::from_str(&s)?),
            None => None,
        })
    }
}
