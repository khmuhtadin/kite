use kite_store::Store;
use rusqlite::Connection;
use serde_json::json;

#[test]
fn chat_history_keeps_recent_replies_across_restarts_and_distinguishes_drafts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kite.db");
    let s = Store::open(&path).unwrap();
    let a = s.create_chat("First", "codex", "/tmp").unwrap();
    let b = s.create_chat("Second", "codex", "/tmp").unwrap();
    let draft = s.create_chat("New chat", "codex", "/tmp").unwrap();
    let temp = s.create_chat("Private", "codex", "/tmp").unwrap();
    s.set_chat_temporary(temp, true).unwrap();
    s.set_chat_archived(b, true).unwrap();
    for id in [a, b, a, temp] {
        s.add_message(id, "user", &json!({"text": "test"})).unwrap();
    }
    drop(s);
    // Simulate several messages saved in the same second on a pre-existing installation.
    let conn = Connection::open(&path).unwrap();
    conn.execute("UPDATE chats SET created_at = 1", []).unwrap();
    conn.execute("UPDATE messages SET created_at = 5", []).unwrap();
    drop(conn);
    let s = Store::open(&path).unwrap();
    let history = s.chat_history().unwrap();
    assert_eq!(history.iter().map(|(c, at)| (c.id, *at)).collect::<Vec<_>>(), [(a, Some(5)), (b, Some(5)), (draft, None)]);
    assert!(history[1].0.archived);
    assert_eq!(history[0].0.created_at, 1);
    assert_eq!(s.messages(a).unwrap().len(), 2);
    assert_eq!(s.list_chats().unwrap()[0].id, draft, "non-UI consumers retain creation order");
    s.add_message(draft, "user", &json!({"text": "New chat"})).unwrap();
    let history = s.chat_history().unwrap();
    assert_eq!(history[0].0.id, draft);
    assert!(history[0].1.is_some(), "even a real message titled New chat counts");
}
