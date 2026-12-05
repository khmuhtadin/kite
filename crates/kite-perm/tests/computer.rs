use kite_perm::{classify, computer::denied, describe, Action, Category, Decision, Mode, Policy, Scope};
use serde_json::{json, Value};

fn act(tool: &str, args: Value) -> Action {
    Action { agent: "claude".into(), tool: tool.into(), args, project_root: None }
}

fn textedit(tool: &str) -> Action {
    act(tool, json!({"app": "TextEdit", "bundle_id": "com.apple.TextEdit", "label": "AXTextArea"}))
}

#[test]
fn denylist_matches_bundle_ids_and_names() {
    let none: Vec<String> = Vec::new();
    let cases = [
        ("com.apple.Terminal", "Terminal", true),
        ("COM.APPLE.TERMINAL", "Something", true),
        ("com.googlecode.iterm2", "iTerm", true),
        ("com.mitchellh.ghostty", "Ghostty", true),
        ("dev.warp.Warp-Stable", "Warp", true),
        ("dev.kite.browser", "Kite", true),
        // Kite's helpers are Kite.
        ("dev.kite.browser.helper.renderer", "Kite Helper (Renderer)", true),
        ("com.apple.keychainaccess", "Keychain Access", true),
        ("com.apple.systempreferences", "System Settings", true),
        ("com.apple.Passwords", "Passwords", true),
        ("com.1password.1password", "1Password", true),
        ("com.bitwarden.desktop", "Bitwarden", true),
        ("com.apple.SecurityAgent", "SecurityAgent", true),
        // Apps with a terminal inside.
        ("com.microsoft.VSCode", "Code", true),
        ("com.jetbrains.intellij", "IntelliJ IDEA", true),
        // A renamed copy is still caught by its bundle id; an unknown bundle by its name.
        ("com.apple.Terminal", "My Shell", true),
        ("org.example.term", "terminal.app", true),
        ("org.example.term", "  Terminal ", true),
        // Unknown: refused.
        ("", "", true),
        // Not a prefix match on a word: "com.apple.Terminally" is not Terminal's helper.
        ("com.apple.Terminally", "Terminally", false),
        ("com.apple.TextEdit", "TextEdit", false),
        ("com.apple.Notes", "Notes", false),
        ("com.apple.finder", "Finder", false),
    ];
    for (bundle, name, want) in cases {
        assert_eq!(denied(bundle, name, &none), want, "{bundle} {name}");
    }
    let extra = vec!["com.tinyspeck.slackmacgap".to_string(), "Messages".to_string()];
    assert!(denied("com.tinyspeck.slackmacgap", "Slack", &extra));
    assert!(denied("com.apple.MobileSMS", "messages", &extra));
    assert!(!denied("com.apple.TextEdit", "TextEdit", &extra));
}

#[test]
fn every_action_asks_and_apps_list_is_a_read() {
    let p = Policy::default();
    assert_eq!(p.decide(&act("mcp__kite__computer_apps", json!({}))), (Category::Read, Decision::Allow));
    for tool in ["computer_snapshot", "computer_press", "computer_type", "computer_key", "computer_scroll", "computer_click",
        "computer_screenshot", "computer_open_app", "computer_menu", "mcp__kite__computer_press"] {
        assert_eq!(p.decide(&textedit(tool)), (Category::Computer, Decision::Ask), "{tool}");
    }
}

#[test]
fn denied_apps_are_refused_even_in_full_access() {
    let mut p = Policy { mode: Mode::Full, ..Policy::default() };
    let term = act("computer_type", json!({"app": "Terminal", "bundle_id": "com.apple.Terminal", "text": "rm -rf ~"}));
    assert_eq!(p.decide(&term), (Category::Computer, Decision::Deny));
    assert_eq!(p.decide(&textedit("computer_type")), (Category::Computer, Decision::Allow));
    // A remembered allow can't open a denied app either.
    p.mode = Mode::Guard;
    p.remember(&term, true, Scope::Session);
    assert_eq!(p.decide(&term), (Category::Computer, Decision::Deny));
    // The user's additions.
    p.computer_deny.push("com.apple.TextEdit".into());
    assert_eq!(p.decide(&textedit("computer_type")), (Category::Computer, Decision::Deny));
}

#[test]
fn an_allow_is_kept_for_the_app_and_the_session_only() {
    let mut p = Policy::default();
    let a = textedit("computer_press");
    // Once keeps nothing; a deny is not kept.
    p.remember(&a, true, Scope::Once);
    p.remember(&a, false, Scope::Session);
    assert_eq!(p.decide(&a).1, Decision::Ask);
    // "Project" is the session.
    let scope = p.answer_scope(&a, true, Scope::Project);
    assert_eq!(scope, Scope::Session);
    p.remember(&a, true, scope);
    assert!(p.rules.is_empty());
    assert_eq!(p.decide(&a).1, Decision::Allow);
    assert_eq!(p.decide(&textedit("computer_type")).1, Decision::Allow, "the whole app");
    let notes = act("computer_press", json!({"app": "Notes", "bundle_id": "com.apple.Notes"}));
    assert_eq!(p.decide(&notes).1, Decision::Ask, "another app asks");
    // A project rule from a hand-edited rules.json is ignored.
    let mut q = Policy::default();
    q.rules.push(kite_perm::Rule { category: Category::Computer, subject: "com.apple.Notes".into(), allow: true });
    assert_eq!(q.decide(&notes).1, Decision::Ask);
}

#[test]
fn card_names_the_app_and_the_target() {
    let a = act("computer_type", json!({"app": "TextEdit", "bundle_id": "com.apple.TextEdit", "label": "text area", "text": "hello"}));
    assert_eq!(classify(&a), Category::Computer);
    let card = describe(&a);
    assert_eq!(card.headline, "Type in TextEdit");
    assert!(card.rows.contains(&("Element".into(), "text area".into())));
    let press = describe(&act("computer_press", json!({"app": "Mail", "bundle_id": "com.apple.mail", "label": "Send"})));
    assert_eq!(press.headline, "Press \u{201c}Send\u{201d} in Mail");
    assert!(card.rows.contains(&("App".into(), "TextEdit (com.apple.TextEdit)".into())));
    assert!(card.rows.contains(&("Text".into(), "hello".into())));
    let menu = describe(&act("computer_menu", json!({"app": "TextEdit", "bundle_id": "com.apple.TextEdit", "path": ["File", "Save…"]})));
    assert!(menu.rows.contains(&("Menu".into(), "File › Save…".into())));
}
