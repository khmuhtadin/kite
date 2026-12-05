use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rusqlite::{params, Connection};
use serde_json::json;
use tempfile::TempDir;

use crate::{now, prune_dir, Store};

fn store() -> (TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("kite.db")).unwrap();
    (dir, store)
}

#[test]
fn open_uses_wal_and_reopens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kite.db");
    let s = Store::open(&path).unwrap();
    let mode: String = s
        .conn
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    s.add_visit("https://a.com", "A").unwrap();
    drop(s);
    let s = Store::open(&path).unwrap();
    assert_eq!(s.recent(10).unwrap().len(), 1);
}

#[test]
fn history_add_recent_search() {
    let (_d, s) = store();
    s.add_visit_at("https://rust-lang.org", "Rust Programming Language", 100);
    s.add_visit_at("https://example.com/cats", "All about cats", 200);
    s.add_visit("https://news.ycombinator.com", "Hacker News")
        .unwrap();

    let recent = s.recent(2).unwrap();
    assert_eq!(recent.len(), 2);
    assert_eq!(recent[0].url, "https://news.ycombinator.com");
    assert_eq!(recent[1].url, "https://example.com/cats");

    let hits = s.search_history("rust", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, "Rust Programming Language");

    // matches the url, and prefix match
    assert_eq!(s.search_history("ycomb", 10).unwrap().len(), 1);
    // odd input does not break the FTS query
    assert!(s.search_history("\"cats AND (", 10).unwrap().is_empty());
    assert!(s.search_history("   ", 10).unwrap().is_empty());
    assert_eq!(s.search_history("cats", 10).unwrap().len(), 1);
    assert_eq!(s.search_history("https", 1).unwrap().len(), 1);
}

#[test]
fn history_delete_older_than() {
    let (_d, s) = store();
    s.add_visit_at("https://old.com", "Old page", now() - 40 * 86_400);
    s.add_visit("https://new.com", "New page").unwrap();
    assert_eq!(s.delete_history_older_than(30).unwrap(), 1);
    let left = s.recent(10).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].url, "https://new.com");
    assert!(s.search_history("old", 10).unwrap().is_empty());
}

#[test]
fn bookmarks_add_list_remove() {
    let (_d, s) = store();
    s.add_bookmark("https://a.com", "A", "Bar").unwrap();
    s.add_bookmark("https://a.com", "A", "Bar").unwrap(); // duplicate ignored
    s.add_bookmark("https://b.com", "B", "Bar/Dev").unwrap();
    assert_eq!(s.list_bookmarks(None).unwrap().len(), 2);
    let bar = s.list_bookmarks(Some("Bar")).unwrap();
    assert_eq!(bar.len(), 1);
    s.remove_bookmark(bar[0].id).unwrap();
    let all = s.list_bookmarks(None).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].folder, "Bar/Dev");
}

#[test]
fn bookmarks_search() {
    let (_d, s) = store();
    s.add_bookmark("https://github.com/rust-lang/rust", "Rust repo", "Bar").unwrap();
    s.add_bookmark("https://github.com/rust-lang/rust", "Rust repo", "Other").unwrap();
    s.add_bookmark("https://docs.rs", "Docs", "Bar").unwrap();
    let found = s.search_bookmarks("RUST git", 10).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title, "Rust repo");
    assert!(s.search_bookmarks("  ", 10).unwrap().is_empty());
    assert!(s.search_bookmarks("nothing", 10).unwrap().is_empty());
}

#[test]
fn import_chrome_bookmarks_file() {
    let (d, mut s) = store();
    let file = d.path().join("Bookmarks");
    let data = json!({
        "roots": {
            "bookmark_bar": {"type": "folder", "name": "Bookmarks Bar", "children": [
                {"type": "url", "name": "Rust", "url": "https://rust-lang.org"},
                {"type": "folder", "name": "Dev", "children": [
                    {"type": "url", "name": "Crates", "url": "https://crates.io"}
                ]}
            ]},
            "other": {"type": "folder", "name": "Other Bookmarks", "children": []},
            "synced": {"type": "folder", "name": "Mobile Bookmarks", "children": [
                {"type": "url", "name": "Phone", "url": "https://m.example.com"}
            ]}
        },
        "version": 1
    });
    fs::write(&file, data.to_string()).unwrap();
    assert_eq!(s.import_chrome_bookmarks(&file).unwrap(), 3);
    assert_eq!(
        s.list_bookmarks(Some("Bookmarks Bar/Dev")).unwrap()[0].url,
        "https://crates.io"
    );
    // importing again does not duplicate
    s.import_chrome_bookmarks(&file).unwrap();
    assert_eq!(s.list_bookmarks(None).unwrap().len(), 3);
}

#[test]
fn import_chrome_history_file() {
    let (d, mut s) = store();
    let file = d.path().join("History");
    let src = Connection::open(&file).unwrap();
    src.execute_batch(
        "CREATE TABLE urls (id INTEGER PRIMARY KEY, url TEXT, title TEXT, last_visit_time INTEGER)",
    )
    .unwrap();
    // 2024-01-01T00:00:00Z in Chromium microseconds since 1601
    let t: i64 = (1_704_067_200 + 11_644_473_600) * 1_000_000;
    src.execute(
        "INSERT INTO urls (url, title, last_visit_time) VALUES (?1, ?2, ?3), (?4, ?5, 0)",
        params![
            "https://rust-lang.org",
            "Rust",
            t,
            "https://never.com",
            "Never"
        ],
    )
    .unwrap();
    drop(src);

    assert_eq!(s.import_chrome_history(&file).unwrap(), 1);
    let recent = s.recent(10).unwrap();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].visited_at, 1_704_067_200);
    assert_eq!(s.search_history("rust", 10).unwrap().len(), 1);
}

fn aside_profile_file(name: &str) -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    let p = Path::new(&home)
        .join("Library/Application Support/Aside/Default")
        .join(name);
    p.exists().then_some(p)
}

/// Reads a copy of the real local Aside profile if present. Asserts counts only.
#[test]
fn import_real_aside_bookmarks() {
    let Some(real) = aside_profile_file("Bookmarks") else {
        return;
    };
    let (d, mut s) = store();
    let copy = d.path().join("Bookmarks");
    fs::copy(&real, &copy).unwrap();
    let n = s.import_chrome_bookmarks(&copy).unwrap();
    let stored = s.list_bookmarks(None).unwrap().len();
    assert!(stored <= n);
    assert_eq!(stored > 0, n > 0);
}

#[test]
fn import_real_aside_history() {
    let Some(real) = aside_profile_file("History") else {
        return;
    };
    let (_d, mut s) = store();
    let n = s.import_chrome_history(&real).unwrap();
    assert_eq!(s.recent(usize::MAX >> 1).unwrap().len(), n);
}

#[test]
fn session_save_load() {
    let (_d, s) = store();
    assert!(s.load_session().unwrap().is_none());
    let one = json!({"spaces": [{"name": "Work", "tabs": [{"url": "https://a.com"}]}]});
    s.save_session(&one).unwrap();
    assert_eq!(s.load_session().unwrap().unwrap(), one);
    let two = json!({"spaces": []});
    s.save_session(&two).unwrap();
    assert_eq!(s.load_session().unwrap().unwrap(), two);
}

#[test]
fn chats_and_messages() {
    let (_d, s) = store();
    let a = s.create_chat("First", "claude", "/tmp/a").unwrap();
    let b = s.create_chat("Second", "codex", "/tmp/b").unwrap();
    s.add_message(a, "user", &json!({"text": "hi"})).unwrap();
    s.add_message(a, "assistant", &json!({"text": "hello"}))
        .unwrap();

    let chats = s.list_chats().unwrap();
    assert_eq!(chats.len(), 2);
    assert_eq!(chats[0].id, b);
    assert_eq!(chats[1].agent, "claude");

    let msgs = s.messages(a).unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0].role, "user");
    assert_eq!(msgs[1].json, json!({"text": "hello"}));
    assert!(s.messages(b).unwrap().is_empty());

    // a message for a missing chat is rejected
    assert!(s.add_message(999, "user", &json!({})).is_err());
}

#[test]
fn memory_write_search_delete() {
    let (_d, s) = store();
    let a = s
        .memory_write("User prefers dark mode and Rust", "prefs ui")
        .unwrap();
    s.memory_write("Rust Rust Rust is the main language", "work")
        .unwrap();
    s.memory_write("Lunch at noon", "life").unwrap();

    let hits = s.memory_search("rust", 10).unwrap();
    assert_eq!(hits.len(), 2);
    assert!(hits[0].text.starts_with("Rust Rust Rust")); // bm25 ranks it first
    assert_eq!(s.memory_search("prefs", 10).unwrap()[0].id, a); // tags searched
    assert_eq!(s.memory_search("rust", 1).unwrap().len(), 1);

    s.memory_delete(a).unwrap();
    assert_eq!(s.memory_search("rust", 10).unwrap().len(), 1);
    assert!(s.memory_search("prefs", 10).unwrap().is_empty());
}

#[test]
fn vacuum_only_when_needed() {
    let (_d, s) = store();
    assert!(!s.vacuum_if_needed().unwrap());
    let big = "x".repeat(4000);
    for i in 0..300 {
        s.memory_write(&big, &i.to_string()).unwrap();
    }
    s.conn.execute_batch("DELETE FROM memory").unwrap();
    s.conn.execute_batch("DELETE FROM memory_fts").unwrap();
    assert!(s.vacuum_if_needed().unwrap());
    assert!(!s.vacuum_if_needed().unwrap());
}

#[test]
fn prune_dir_deletes_oldest_first() {
    let dir = tempfile::tempdir().unwrap();
    let base = SystemTime::now() - Duration::from_secs(1000);
    let write = |name: &str, age: u64| {
        let p = dir.path().join(name);
        fs::write(&p, vec![0u8; 100]).unwrap();
        let f = fs::File::options().write(true).open(&p).unwrap();
        f.set_modified(base + Duration::from_secs(age)).unwrap();
    };
    write("old.log", 1);
    write("mid.log", 2);
    write("new.log", 3);
    // a session folder counts as one entry with its whole size
    let sess = dir.path().join("session-1");
    fs::create_dir(&sess).unwrap();
    fs::write(sess.join("a"), vec![0u8; 100]).unwrap();
    fs::File::open(&sess).unwrap().set_modified(base).unwrap();

    assert_eq!(prune_dir(dir.path(), 1000).unwrap(), 0);
    assert_eq!(prune_dir(dir.path(), 200).unwrap(), 2);
    assert!(!sess.exists());
    assert!(!dir.path().join("old.log").exists());
    assert!(dir.path().join("mid.log").exists());
    assert!(dir.path().join("new.log").exists());
}

#[test]
fn projects_notes_and_chat_links() {
    let (_d, s) = store();
    let p = s.create_project("Trip", "/tmp/trip").unwrap();
    s.set_project_instructions(p, "Prefer trains.").unwrap();
    let proj = s.project(p).unwrap();
    assert_eq!((proj.name.as_str(), proj.folder.as_str(), proj.instructions.as_str()), ("Trip", "/tmp/trip", "Prefer trains."));
    assert_eq!(s.list_projects().unwrap().len(), 1);

    let parent = s.create_chat("Plan", "claude-code", "/tmp/trip").unwrap();
    let child = s.create_chat("Find hotels", "claude-code", "/tmp/trip").unwrap();
    assert_eq!(s.chat(parent).unwrap().project_id, None);
    s.set_chat_project(parent, Some(p)).unwrap();
    s.set_chat_project(child, Some(p)).unwrap();
    s.set_chat_parent(child, parent).unwrap();
    let c = s.chat(child).unwrap();
    assert_eq!((c.project_id, c.parent_id), (Some(p), Some(parent)));
    assert_eq!(s.child_chats(parent).unwrap().iter().map(|c| c.id).collect::<Vec<_>>(), [child]);
    s.set_chat_project(parent, None).unwrap();
    assert_eq!(s.chat(parent).unwrap().project_id, None);

    for i in 0..5 {
        s.add_project_note(p, Some(child), &format!("note {i}")).unwrap();
    }
    let notes = s.project_notes(p, 3).unwrap();
    assert_eq!(notes.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["note 2", "note 3", "note 4"]);
}

#[test]
fn board_posts_and_direct_messages() {
    let (_d, s) = store();
    let a = s.board_post("project:1", 10, None, "found the API docs").unwrap();
    s.board_post("project:1", 11, Some(12), "for 12 only").unwrap();
    s.board_post("project:2", 10, None, "other project").unwrap();
    let texts = |r: i64, since: i64| s.board_read("project:1", r, since, 50).unwrap().into_iter().map(|p| p.text).collect::<Vec<_>>();
    assert_eq!(texts(10, 0), ["found the API docs"]);
    assert_eq!(texts(12, 0), ["found the API docs", "for 12 only"]);
    assert_eq!(texts(11, 0), ["found the API docs", "for 12 only"], "the author reads its own");
    assert_eq!(texts(12, a), ["for 12 only"]);
    let all: Vec<_> = s.board_all("project:1", 1).unwrap().into_iter().map(|p| p.text).collect();
    assert_eq!(all, ["for 12 only"], "the newest, direct ones included");
    assert_eq!(s.board_all("project:1", 50).unwrap().len(), 2);
}

#[test]
fn old_chats_table_gets_the_new_columns() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kite.db");
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch("CREATE TABLE chats (id INTEGER PRIMARY KEY, title TEXT NOT NULL, agent TEXT NOT NULL, cwd TEXT NOT NULL, created_at INTEGER NOT NULL);
        INSERT INTO chats VALUES (1, 'Old', 'codex', '/tmp', 5);").unwrap();
    drop(conn);
    let s = Store::open(&path).unwrap();
    let c = s.chat(1).unwrap();
    assert_eq!((c.title.as_str(), c.project_id, c.parent_id), ("Old", None, None));
    assert_eq!(c.origin, None);
    s.set_chat_origin(1, "CLI").unwrap();
    assert_eq!(s.chat(1).unwrap().origin.as_deref(), Some("CLI"));
    drop(s);
    Store::open(&path).unwrap();
}

#[test]
fn late_title_updates_the_latest_visit() {
    let (_d, s) = store();
    s.add_visit_at("https://a.com", "Old A", 100);
    s.add_visit_at("https://a.com", "Previous page", 200);
    s.set_visit_title("https://a.com", "Real A").unwrap();
    s.set_visit_title("https://none.com", "x").unwrap();
    let recent = s.recent(10).unwrap();
    assert_eq!(recent[0].title, "Real A");
    assert_eq!(recent[1].title, "Old A");
    assert_eq!(s.search_history("real", 10).unwrap().len(), 1);
    assert!(s.search_history("previous", 10).unwrap().is_empty());
}

#[test]
fn memory_list_and_update() {
    let (_d, s) = store();
    let a = s.memory_write("Window seats", "travel").unwrap();
    let b = s.memory_write("Reports go to ~/Reports", "files").unwrap();
    let all = s.memory_list(10).unwrap();
    assert_eq!(all.iter().map(|m| m.id).collect::<Vec<_>>(), [b, a]);
    s.memory_update(a, "Aisle seats", "travel flights").unwrap();
    assert_eq!(s.memory_search("aisle", 10).unwrap()[0].id, a);
    assert!(s.memory_search("window", 10).unwrap().is_empty());
    assert_eq!(s.memory_search("flights", 10).unwrap()[0].text, "Aisle seats");
}

#[test]
fn visited_origin_before() {
    let (_d, s) = store();
    let t = now();
    s.add_visit_at("https://old.com/a?b", "Old", t - 3 * 86_400);
    s.add_visit_at("https://old.com.evil.net/", "Lookalike", t - 3 * 86_400);
    s.add_visit("https://today.com/x", "Today").unwrap();
    let day = t - 86_400;
    assert!(s.visited_origin_before("https://old.com", day).unwrap());
    assert!(!s.visited_origin_before("https://today.com", day).unwrap(), "only today");
    assert!(!s.visited_origin_before("https://old.co", day).unwrap(), "a prefix is not the origin");
    assert!(!s.visited_origin_before("https://new.com", day).unwrap());
}
