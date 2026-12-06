//! Projects (a folder + instructions that chats share), their notes, the chats' project and parent
//! links, and the message board agents of one project (or one chat tree) post findings to.
use rusqlite::{params, Connection};

use crate::chats::{chat_row, CHAT_COLUMNS};
use crate::{now, Chat, Store};

#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    pub id: i64,
    pub name: String,
    /// Default folder for the project's chats ("" = none).
    pub folder: String,
    /// Put before every prompt of the project's chats.
    pub instructions: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProjectNote {
    pub id: i64,
    pub project_id: i64,
    pub chat_id: Option<i64>,
    pub text: String,
    pub created_at: i64,
}

/// A board message. `scope` is "project:<id>" or "chat:<root chat id>" for chats without a project.
#[derive(Debug, Clone, PartialEq)]
pub struct Post {
    pub id: i64,
    pub scope: String,
    pub chat_id: i64,
    /// Only this chat (and the author) reads it; None: everyone in the scope.
    pub to_chat: Option<i64>,
    pub text: String,
    pub created_at: i64,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS projects (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    folder TEXT NOT NULL,
    instructions TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS project_notes (
    id INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    chat_id INTEGER,
    text TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS project_notes_project ON project_notes(project_id);

CREATE TABLE IF NOT EXISTS board (
    id INTEGER PRIMARY KEY,
    scope TEXT NOT NULL,
    chat_id INTEGER NOT NULL,
    to_chat INTEGER,
    text TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS board_scope ON board(scope);
";

/// The tables above, and `chats.project_id` / `chats.parent_id` / `chats.origin` on a kite.db made before them.
pub(crate) fn migrate(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(SCHEMA)?;
    let mut stmt = conn.prepare("SELECT name FROM pragma_table_info('chats')")?;
    let columns: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    for (column, kind) in [
        ("project_id", "INTEGER"),
        ("parent_id", "INTEGER"),
        ("origin", "TEXT"),
        ("archived", "INTEGER NOT NULL DEFAULT 0"),
        ("temporary", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        if !columns.iter().any(|c| c == column) {
            conn.execute_batch(&format!("ALTER TABLE chats ADD COLUMN {column} {kind}"))?;
        }
    }
    Ok(())
}

fn project_row(r: &rusqlite::Row) -> rusqlite::Result<Project> {
    Ok(Project { id: r.get(0)?, name: r.get(1)?, folder: r.get(2)?, instructions: r.get(3)?, created_at: r.get(4)? })
}

impl Store {
    pub fn create_project(&self, name: &str, folder: &str) -> anyhow::Result<i64> {
        self.conn.execute(
            "INSERT INTO projects (name, folder, instructions, created_at) VALUES (?1, ?2, '', ?3)",
            params![name, folder, now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn project(&self, id: i64) -> anyhow::Result<Project> {
        Ok(self.conn.query_row(
            "SELECT id, name, folder, instructions, created_at FROM projects WHERE id = ?1",
            params![id],
            project_row,
        )?)
    }

    /// All projects, newest first.
    pub fn list_projects(&self) -> anyhow::Result<Vec<Project>> {
        let mut stmt =
            self.conn.prepare("SELECT id, name, folder, instructions, created_at FROM projects ORDER BY created_at DESC, id DESC")?;
        let rows = stmt.query_map([], project_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn set_project_instructions(&self, id: i64, instructions: &str) -> anyhow::Result<()> {
        self.conn.execute("UPDATE projects SET instructions = ?1 WHERE id = ?2", params![instructions, id])?;
        Ok(())
    }

    /// Put a chat in a project (None: in no project).
    pub fn set_chat_project(&self, chat_id: i64, project_id: Option<i64>) -> anyhow::Result<()> {
        self.conn.execute("UPDATE chats SET project_id = ?1 WHERE id = ?2", params![project_id, chat_id])?;
        Ok(())
    }

    pub fn set_chat_parent(&self, chat_id: i64, parent_id: i64) -> anyhow::Result<()> {
        self.conn.execute("UPDATE chats SET parent_id = ?1 WHERE id = ?2", params![parent_id, chat_id])?;
        Ok(())
    }

    /// The chats a chat started (subagents), oldest first.
    pub fn child_chats(&self, parent_id: i64) -> anyhow::Result<Vec<Chat>> {
        let mut stmt = self.conn.prepare(&format!("SELECT {CHAT_COLUMNS} FROM chats WHERE parent_id = ?1 ORDER BY id"))?;
        let rows = stmt.query_map(params![parent_id], chat_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn add_project_note(&self, project_id: i64, chat_id: Option<i64>, text: &str) -> anyhow::Result<i64> {
        self.conn.execute(
            "INSERT INTO project_notes (project_id, chat_id, text, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![project_id, chat_id, text, now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The newest `limit` notes, oldest of them first.
    pub fn project_notes(&self, project_id: i64, limit: usize) -> anyhow::Result<Vec<ProjectNote>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, chat_id, text, created_at FROM project_notes WHERE project_id = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![project_id, limit as i64], |r| {
            Ok(ProjectNote { id: r.get(0)?, project_id: r.get(1)?, chat_id: r.get(2)?, text: r.get(3)?, created_at: r.get(4)? })
        })?;
        let mut notes: Vec<ProjectNote> = rows.collect::<Result<_, _>>()?;
        notes.reverse();
        Ok(notes)
    }

    pub fn board_post(&self, scope: &str, chat_id: i64, to_chat: Option<i64>, text: &str) -> anyhow::Result<i64> {
        self.conn.execute(
            "INSERT INTO board (scope, chat_id, to_chat, text, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![scope, chat_id, to_chat, text, now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Every post in `scope`, direct ones included (what the person sees): the newest `limit`, oldest of them first.
    pub fn board_all(&self, scope: &str, limit: usize) -> anyhow::Result<Vec<Post>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, scope, chat_id, to_chat, text, created_at FROM board WHERE scope = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![scope, limit as i64], |r| {
            Ok(Post { id: r.get(0)?, scope: r.get(1)?, chat_id: r.get(2)?, to_chat: r.get(3)?, text: r.get(4)?, created_at: r.get(5)? })
        })?;
        let mut posts: Vec<Post> = rows.collect::<Result<_, _>>()?;
        posts.reverse();
        Ok(posts)
    }

    /// What `reader` may read in `scope` after post `since`: the newest `limit`, oldest of them first.
    pub fn board_read(&self, scope: &str, reader: i64, since: i64, limit: usize) -> anyhow::Result<Vec<Post>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, scope, chat_id, to_chat, text, created_at FROM board
             WHERE scope = ?1 AND id > ?2 AND (to_chat IS NULL OR to_chat = ?3 OR chat_id = ?3)
             ORDER BY id DESC LIMIT ?4",
        )?;
        let rows = stmt.query_map(params![scope, since, reader, limit as i64], |r| {
            Ok(Post { id: r.get(0)?, scope: r.get(1)?, chat_id: r.get(2)?, to_chat: r.get(3)?, text: r.get(4)?, created_at: r.get(5)? })
        })?;
        let mut posts: Vec<Post> = rows.collect::<Result<_, _>>()?;
        posts.reverse();
        Ok(posts)
    }
}
