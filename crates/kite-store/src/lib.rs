//! kite-store: one SQLite file (`kite.db`) for history, bookmarks, session, chats, memory and captures.

mod bookmarks;
pub mod cards;
mod captures;
mod chats;
pub mod cookies;
mod history;
pub mod import_more;
pub mod browsers;
mod maintenance;
mod memory;
pub mod messages;
mod projects;
mod session;
pub mod vault;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

pub use bookmarks::Bookmark;
pub use captures::{capture_blocked, secret_in_url, url_host, Capture, CaptureHit, CAPTURE_MAX, DEFAULT_BLOCKLIST};
pub use chats::{Chat, Message};
pub use history::Visit;
pub use maintenance::prune_dir;
pub use memory::{drop_secret_lines, memory_files, memory_path, MemoryChange, MemoryEdit, MemoryFile, MemoryHit, INDEX_FILE};
pub use projects::{Post, Project, ProjectNote};

pub struct Store {
    conn: Connection,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS history (
    id INTEGER PRIMARY KEY,
    url TEXT NOT NULL,
    title TEXT NOT NULL,
    visited_at INTEGER NOT NULL,
    profile TEXT NOT NULL DEFAULT 'default'
);
CREATE INDEX IF NOT EXISTS history_visited_at ON history(visited_at);
CREATE VIRTUAL TABLE IF NOT EXISTS history_fts USING fts5(title, url);

CREATE TABLE IF NOT EXISTS bookmarks (
    id INTEGER PRIMARY KEY,
    url TEXT NOT NULL,
    title TEXT NOT NULL,
    folder TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    position INTEGER NOT NULL DEFAULT 0,
    profile TEXT NOT NULL DEFAULT 'default',
    UNIQUE(url, folder, profile)
);

CREATE TABLE IF NOT EXISTS session (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    json TEXT NOT NULL,
    saved_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS chats (
    id INTEGER PRIMARY KEY,
    title TEXT NOT NULL,
    agent TEXT NOT NULL,
    cwd TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS messages (
    id INTEGER PRIMARY KEY,
    chat_id INTEGER NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
    role TEXT NOT NULL,
    json TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS messages_chat ON messages(chat_id);

-- Memory: the Markdown files under ~/Kite/memory are the truth (memory.rs); these index and log them.
CREATE VIRTUAL TABLE IF NOT EXISTS memory_index USING fts5(file UNINDEXED, heading, text);
CREATE TABLE IF NOT EXISTS memory_files (file TEXT PRIMARY KEY, mtime INTEGER NOT NULL, hash INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS memory_changes (
    id INTEGER PRIMARY KEY,
    file TEXT NOT NULL,
    before TEXT NOT NULL,
    after TEXT NOT NULL,
    at INTEGER NOT NULL,
    chat INTEGER
);
CREATE TABLE IF NOT EXISTS memory_chats (
    chat INTEGER PRIMARY KEY,
    upto INTEGER NOT NULL DEFAULT 0,
    skip INTEGER NOT NULL DEFAULT 0
);

-- Context awareness (captures.rs): what was on screen, kept a few days.
CREATE TABLE IF NOT EXISTS captures (
    id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL,
    url TEXT NOT NULL,
    title TEXT NOT NULL,
    text TEXT NOT NULL,
    hash INTEGER NOT NULL,
    at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS captures_at ON captures(at);
CREATE INDEX IF NOT EXISTS captures_url ON captures(url, id);
CREATE VIRTUAL TABLE IF NOT EXISTS captures_fts USING fts5(title, url, text);
";

impl Store {
    /// Open (or create) the database file and run the schema.
    pub fn open(path: &Path) -> anyhow::Result<Store> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // Deleted rows (captures past retention) are overwritten, not left in free pages.
        conn.pragma_update(None, "secure_delete", "ON")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.execute_batch(SCHEMA)?;
        projects::migrate(&conn)?;
        bookmarks::migrate(&conn)?;
        history::migrate(&conn)?;
        conn.execute_batch(vault::SCHEMA)?;
        conn.execute_batch(cards::SCHEMA)?;
        vault::migrate(&conn)?;
        Ok(Store { conn })
    }
}

/// Unix time in seconds.
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// Turn free user text into a safe FTS5 query: every word quoted, prefix match.
/// Returns None when there is nothing to search for.
fn fts_query(text: &str) -> Option<String> {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| format!("\"{}\"*", w.replace('"', "\"\"")))
        .collect();
    if words.is_empty() {
        None
    } else {
        Some(words.join(" "))
    }
}
