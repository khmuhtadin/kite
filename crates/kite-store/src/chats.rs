use rusqlite::params;
use serde_json::Value;

use crate::{now, Store};

#[derive(Debug, Clone, PartialEq)]
pub struct Chat {
    pub id: i64,
    pub title: String,
    pub agent: String,
    pub cwd: String,
    pub created_at: i64,
    /// The project the chat belongs to (projects.rs).
    pub project_id: Option<i64>,
    /// The chat that started this one as a subagent.
    pub parent_id: Option<i64>,
    /// Who started it from outside Kite ("CLI", "Claude Code", ...); None: the user, in Kite.
    pub origin: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub id: i64,
    pub chat_id: i64,
    pub role: String,
    pub json: Value,
    pub created_at: i64,
}

pub(crate) const CHAT_COLUMNS: &str = "id, title, agent, cwd, created_at, project_id, parent_id, origin";

pub(crate) fn chat_row(r: &rusqlite::Row) -> rusqlite::Result<Chat> {
    Ok(Chat {
        id: r.get(0)?,
        title: r.get(1)?,
        agent: r.get(2)?,
        cwd: r.get(3)?,
        created_at: r.get(4)?,
        project_id: r.get(5)?,
        parent_id: r.get(6)?,
        origin: r.get(7)?,
    })
}

impl Store {
    /// Create a chat and return its id.
    pub fn create_chat(&self, title: &str, agent: &str, cwd: &str) -> anyhow::Result<i64> {
        self.conn.execute(
            "INSERT INTO chats (title, agent, cwd, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![title, agent, cwd, now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn set_chat_origin(&self, chat_id: i64, origin: &str) -> anyhow::Result<()> {
        self.conn.execute("UPDATE chats SET origin = ?1 WHERE id = ?2", params![origin, chat_id])?;
        Ok(())
    }

    pub fn update_chat(&self, chat_id: i64, title: &str, cwd: &str) -> anyhow::Result<()> {
        self.conn.execute("UPDATE chats SET title = ?1, cwd = ?2 WHERE id = ?3", params![title, cwd, chat_id])?;
        Ok(())
    }

    /// Add a message to a chat and return its id.
    pub fn add_message(&self, chat_id: i64, role: &str, json: &Value) -> anyhow::Result<i64> {
        self.conn.execute(
            "INSERT INTO messages (chat_id, role, json, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![chat_id, role, json.to_string(), now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn chat(&self, chat_id: i64) -> anyhow::Result<Chat> {
        Ok(self.conn.query_row(&format!("SELECT {CHAT_COLUMNS} FROM chats WHERE id = ?1"), params![chat_id], chat_row)?)
    }

    /// All chats, newest first.
    pub fn list_chats(&self) -> anyhow::Result<Vec<Chat>> {
        let mut stmt = self.conn.prepare(&format!("SELECT {CHAT_COLUMNS} FROM chats ORDER BY created_at DESC, id DESC"))?;
        let rows = stmt.query_map([], chat_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Messages of a chat, oldest first.
    pub fn messages(&self, chat_id: i64) -> anyhow::Result<Vec<Message>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, chat_id, role, json, created_at FROM messages WHERE chat_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map(params![chat_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, chat_id, role, json, created_at) = row?;
            out.push(Message {
                id,
                chat_id,
                role,
                json: serde_json::from_str(&json)?,
                created_at,
            });
        }
        Ok(out)
    }
}
