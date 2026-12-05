use kite_perm::{Action, Category, Check, Decision, Policy, Scope};
use serde_json::{json, Value};
use std::path::PathBuf;

fn act(tool: &str, args: Value) -> Action {
    Action { agent: "claude".into(), tool: tool.into(), args, project_root: Some(PathBuf::from(env!("CARGO_MANIFEST_DIR"))) }
}

#[test]
fn never_turns_a_check_off() {
    let mut p = Policy::default();
    let pay = act("click", json!({"label": "Pay now", "url": "https://shop.com/x"}));
    assert_eq!(p.decide(&pay), (Category::Pay, Decision::Ask));
    p.checks.insert(Category::Pay, Check::Never);
    assert_eq!(p.decide(&pay), (Category::Pay, Decision::Allow));
    // Other categories keep their defaults.
    assert_eq!(p.decide(&act("Bash", json!({"command": "cargo test"}))).1, Decision::Ask);
}

#[test]
fn always_asks_where_the_default_allows() {
    let mut p = Policy::default();
    let nav = act("navigate", json!({"url": "https://x.com"}));
    assert_eq!(p.decide(&nav).1, Decision::Allow);
    p.checks.insert(Category::Browse, Check::Always);
    assert_eq!(p.decide(&nav).1, Decision::Ask);
    // The check wins over write_in_project.
    p.checks.insert(Category::WriteInProject, Check::Always);
    assert_eq!(p.decide(&act("Write", json!({"file_path": "src/a.rs"}))).1, Decision::Ask);
}

#[test]
fn first_time_keeps_an_allow_even_for_pay() {
    let mut p = Policy::default();
    p.checks.insert(Category::Pay, Check::FirstTime);
    let pay = act("click", json!({"label": "Pay", "url": "https://shop.com/cart"}));
    assert_eq!(p.decide(&pay).1, Decision::Ask);
    let scope = p.answer_scope(&pay, true, Scope::Once);
    assert_eq!(scope, Scope::Project);
    p.remember(&pay, true, scope);
    assert_eq!(p.decide(&pay).1, Decision::Allow);
    // Another site asks again; a deny is not kept by itself.
    let other = act("click", json!({"label": "Pay", "url": "https://other.com/"}));
    assert_eq!(p.decide(&other).1, Decision::Ask);
    assert_eq!(p.answer_scope(&other, false, Scope::Once), Scope::Once);
    // Back to the default: the kept rule no longer applies to a never-remembered category.
    p.checks.clear();
    assert_eq!(p.decide(&pay).1, Decision::Ask);
}

#[test]
fn checks_round_trip_through_rules_json() {
    let path = std::env::temp_dir().join(format!("kite-perm-checks-{}.json", std::process::id()));
    let mut p = Policy::default();
    p.checks.insert(Category::ShellDestructive, Check::Never);
    p.checks.insert(Category::Send, Check::FirstTime);
    p.save(&path).unwrap();
    let q = Policy::load(&path).unwrap();
    assert_eq!(q.checks.get(&Category::ShellDestructive), Some(&Check::Never));
    assert_eq!(q.checks.get(&Category::Send), Some(&Check::FirstTime));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn delete_file_is_a_write() {
    let p = Policy::default();
    assert_eq!(p.decide(&act("delete_file", json!({"path": "src/a.rs"}))).0, Category::WriteInProject);
    assert_eq!(p.decide(&act("delete_file", json!({"path": "/etc/hosts"}))).0, Category::WriteOutside);
}
