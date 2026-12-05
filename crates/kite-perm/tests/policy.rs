use kite_perm::{describe, Action, Category, Decision, Policy, Scope};
use serde_json::{json, Value};
use std::path::PathBuf;

fn act(tool: &str, args: Value) -> Action {
    Action { agent: "claude".into(), tool: tool.into(), args, project_root: Some(PathBuf::from(env!("CARGO_MANIFEST_DIR"))) }
}

fn tmp_file(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kite-perm-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir.join("rules.json")
}

#[test]
fn defaults() {
    let p = Policy::default();
    let cases = [
        (act("Read", json!({"file_path": "/etc/passwd"})), Category::Read, Decision::Allow),
        (act("Bash", json!({"command": "ls"})), Category::Read, Decision::Allow),
        (act("Write", json!({"file_path": "src/a.rs"})), Category::WriteInProject, Decision::Allow),
        (act("Write", json!({"file_path": "/etc/a"})), Category::WriteOutside, Decision::Ask),
        (act("Bash", json!({"command": "cargo test"})), Category::Shell, Decision::Ask),
        (act("Bash", json!({"command": "rm -rf /"})), Category::ShellDestructive, Decision::Ask),
        (act("send", json!({"to": "x"})), Category::Send, Decision::Ask),
        (act("pay", json!({"amount": 5})), Category::Pay, Decision::Ask),
        (act("sign_in", json!({"url": "https://x.com"})), Category::Signin, Decision::Ask),
        (act("navigate", json!({"url": "https://x.com"})), Category::Browse, Decision::Allow),
        (act("memory_search", json!({"query": "seat"})), Category::Read, Decision::Allow),
        (act("mcp__kite__memory_write", json!({"text": "Likes window seats"})), Category::WriteInProject, Decision::Allow),
    ];
    for (a, c, d) in cases {
        assert_eq!(p.decide(&a), (c, d), "{} {}", a.tool, a.args);
    }
}

#[test]
fn write_in_project_can_ask() {
    let p = Policy { write_in_project: Decision::Ask, ..Policy::default() };
    assert_eq!(p.decide(&act("Edit", json!({"file_path": "src/lib.rs"}))).1, Decision::Ask);
    assert_eq!(p.decide(&act("memory_write", json!({"text": "x"}))).1, Decision::Ask);
}

#[test]
fn memory_write_card() {
    let c = describe(&act("memory_write", json!({"text": "Likes window seats"})));
    assert_eq!(c.headline, "Save to memory");
    assert!(c.rows.contains(&("Text".to_string(), "Likes window seats".to_string())));
}

#[test]
fn once_remembers_nothing() {
    let mut p = Policy::default();
    let a = act("Bash", json!({"command": "cargo test"}));
    p.remember(&a, true, Scope::Once);
    assert_eq!(p.decide(&a).1, Decision::Ask);
}

#[test]
fn session_and_project_remember() {
    let mut p = Policy::default();
    let test = act("Bash", json!({"command": "cargo test"}));
    let build = act("Bash", json!({"command": "cargo build"}));
    p.remember(&test, true, Scope::Session);
    assert_eq!(p.decide(&test).1, Decision::Allow);
    assert_eq!(p.decide(&build).1, Decision::Ask, "rule matches the exact command only");

    let out = act("Write", json!({"file_path": "/etc/hosts"}));
    p.remember(&out, false, Scope::Project);
    assert_eq!(p.decide(&out).1, Decision::Deny);

    // A later answer replaces the earlier one.
    p.remember(&out, true, Scope::Project);
    assert_eq!(p.decide(&out).1, Decision::Allow);
    assert_eq!(p.rules.len(), 1);
}

#[test]
fn pay_is_never_remembered() {
    let mut p = Policy::default();
    let a = act("pay", json!({"amount": "99.00"}));
    for scope in [Scope::Once, Scope::Session, Scope::Project] {
        p.remember(&a, true, scope);
        p.remember(&a, false, scope);
    }
    assert!(p.rules.is_empty() && p.session.is_empty());
    assert_eq!(p.decide(&a), (Category::Pay, Decision::Ask));
    let click = act("click", json!({"ref": "e1", "element": "Pay now"}));
    p.remember(&click, true, Scope::Project);
    assert_eq!(p.decide(&click), (Category::Pay, Decision::Ask));
}

#[test]
fn read_never_asks_even_after_deny() {
    let mut p = Policy { write_in_project: Decision::Ask, ..Policy::default() };
    let a = act("Read", json!({"file_path": "src/lib.rs"}));
    p.remember(&a, false, Scope::Project);
    assert_eq!(p.decide(&a), (Category::Read, Decision::Allow));
}

#[test]
fn save_and_load() {
    let path = tmp_file("save");
    assert!(Policy::load(&path).unwrap().rules.is_empty(), "missing file = defaults");

    let mut p = Policy { write_in_project: Decision::Ask, ..Policy::default() };
    let proj = act("Bash", json!({"command": "make"}));
    let sess = act("Bash", json!({"command": "make clean"}));
    p.remember(&proj, true, Scope::Project);
    p.remember(&sess, true, Scope::Session);
    p.save(&path).unwrap();

    let q = Policy::load(&path).unwrap();
    assert_eq!(q.write_in_project, Decision::Ask);
    assert_eq!(q.decide(&proj).1, Decision::Allow);
    assert_eq!(q.decide(&sess).1, Decision::Ask, "session rules are not saved");
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}

fn row<'a>(rows: &'a [(String, String)], label: &str) -> Option<&'a str> {
    rows.iter().find(|(l, _)| l == label).map(|(_, v)| v.as_str())
}

#[test]
fn describe_shows_exact_values() {
    let c = describe(&act("Bash", json!({"command": "git push --force origin main"})));
    assert_eq!(c.headline, "Run a destructive command");
    assert_eq!(row(&c.rows, "Command"), Some("git push --force origin main"));
    assert_eq!(row(&c.rows, "Agent"), Some("claude"));

    let c = describe(&act("Write", json!({"file_path": "/etc/hosts", "content": "x"})));
    assert_eq!(c.headline, "Change files outside the project");
    assert_eq!(row(&c.rows, "Path"), Some("/etc/hosts"));

    let c = describe(&act("pay", json!({"amount": "12.50", "currency": "USD", "url": "https://shop.com"})));
    assert_eq!(c.headline, "Pay");
    assert_eq!(row(&c.rows, "Amount"), Some("12.50"));
    assert_eq!(row(&c.rows, "Currency"), Some("USD"));
    assert_eq!(row(&c.rows, "URL"), Some("https://shop.com"));

    let c = describe(&act("fileChange", json!({"changes": [{"path": "a.rs"}, {"path": "b.rs"}]})));
    let paths: Vec<_> = c.rows.iter().filter(|(l, _)| l == "Path").map(|(_, v)| v.as_str()).collect();
    assert_eq!(paths, ["a.rs", "b.rs"]);

    let c = describe(&act("mcp__kite__type", json!({"ref": "e3", "text": "hello"})));
    assert_eq!(c.headline, "Browser: type");
    assert_eq!(row(&c.rows, "Text"), Some("hello"));
}
