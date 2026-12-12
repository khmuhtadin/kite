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
    /// Put away by the user (`archive_chat`): listed under Archived.
    pub archived: bool,
    /// A temporary chat: left out of every list and of memory, deleted once it is closed.
    pub temporary: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub id: i64,
    pub chat_id: i64,
    pub role: String,
    pub json: Value,
    pub created_at: i64,
}

pub(crate) const CHAT_COLUMNS: &str = "id, title, agent, cwd, created_at, project_id, parent_id, origin, archived, temporary";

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
        archived: r.get(8)?,
        temporary: r.get(9)?,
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

    /// The agent a chat runs with (a loadout of another agent was picked in it).
    pub fn set_chat_agent(&self, chat_id: i64, agent: &str) -> anyhow::Result<()> {
        self.conn.execute("UPDATE chats SET agent = ?1 WHERE id = ?2", params![agent, chat_id])?;
        Ok(())
    }

    /// The first thing the agent said in a chat (a non-empty `text`), for the chat list's hover card.
    pub fn chat_preview(&self, chat_id: i64) -> anyhow::Result<Option<String>> {
        let mut stmt = self.conn.prepare("SELECT json FROM messages WHERE chat_id = ?1 AND role = 'assistant' ORDER BY id LIMIT 8")?;
        let rows = stmt.query_map(params![chat_id], |r| r.get::<_, String>(0))?;
        for json in rows {
            let v: Value = serde_json::from_str(&json?).unwrap_or_default();
            if let Some(text) = v["text"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
                return Ok(Some(text.to_string()));
            }
        }
        Ok(None)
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

    pub fn set_chat_archived(&self, chat_id: i64, archived: bool) -> anyhow::Result<()> {
        self.conn.execute("UPDATE chats SET archived = ?1 WHERE id = ?2", params![archived, chat_id])?;
        Ok(())
    }

    pub fn set_chat_temporary(&self, chat_id: i64, temporary: bool) -> anyhow::Result<()> {
        self.conn.execute("UPDATE chats SET temporary = ?1 WHERE id = ?2", params![temporary, chat_id])?;
        Ok(())
    }

    pub fn temporary_chats(&self) -> anyhow::Result<Vec<i64>> {
        let mut stmt = self.conn.prepare("SELECT id FROM chats WHERE temporary = 1")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Delete the temporary chats and their subagents' chats (messages go with them), all but `keep` and its
    /// subagents. Returns how many chats went.
    pub fn delete_temporary_chats(&self, keep: Option<i64>) -> anyhow::Result<usize> {
        const GONE: &str = "WITH RECURSIVE gone(id) AS (SELECT id FROM chats WHERE temporary = 1 AND id != ?1 \
            UNION SELECT c.id FROM chats c JOIN gone g ON c.parent_id = g.id)";
        let keep = keep.unwrap_or(-1);
        self.conn.execute(&format!("{GONE} DELETE FROM memory_chats WHERE chat IN (SELECT id FROM gone)"), params![keep])?;
        Ok(self.conn.execute(&format!("{GONE} DELETE FROM chats WHERE id IN (SELECT id FROM gone)"), params![keep])?)
    }

    /// All chats but temporary ones, newest first (archived ones too: `archived` tells).
    pub fn list_chats(&self) -> anyhow::Result<Vec<Chat>> {
        let mut stmt = self.conn.prepare(&format!("SELECT {CHAT_COLUMNS} FROM chats WHERE temporary = 0 ORDER BY created_at DESC, id DESC"))?;
        let rows = stmt.query_map([], chat_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The UI's history, with each chat's last message time (None for an empty chat).
    /// The messages_chat index gives the last row per chat, including on existing databases.
    /// Message ids break same-second ties, e.g. a reply to a much older chat.
    pub fn chat_history(&self) -> anyhow::Result<Vec<(Chat, Option<i64>)>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {CHAT_COLUMNS}, last_at FROM chats
             LEFT JOIN (SELECT id AS last_id, created_at AS last_at FROM messages)
               ON last_id = (SELECT id FROM messages WHERE chat_id = chats.id ORDER BY id DESC LIMIT 1)
             WHERE temporary = 0
             ORDER BY COALESCE(last_at, created_at) DESC, last_id DESC, id DESC"
        ))?;
        let rows = stmt.query_map([], |r| Ok((chat_row(r)?, r.get("last_at")?)))?;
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
