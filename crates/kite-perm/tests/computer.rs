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

#[test]
fn opening_scripts_and_apps_is_refused() {
    use kite_perm::computer::{denied, opens, runnable, runs_file};
    let none: Vec<String> = Vec::new();
    for (bundle, name) in [("com.apple.ScriptEditor2", "Script Editor"), ("com.apple.Automator", "Automator"), ("com.apple.shortcuts", "Shortcuts"), ("x.y", "Folder Actions Setup")] {
        assert!(denied(bundle, name, &none), "{name}");
    }
    for f in ["run.command", "install.SH", "x.tool", "Evil.app", "Evil.app/", "a.scpt", "a.workflow", "Shell.terminal", "Setup.pkg", "/tmp/a b/x.command"] {
        assert!(runnable(f), "{f}");
    }
    for f in ["notes.txt", "Documents", "photo.jpg", "", "report.pdf", "/no/such/file"] {
        assert!(!runnable(f), "{f}");
    }
    // An executable file without an extension.
    let dir = std::env::temp_dir().join(format!("kite-perm-exec-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("payload");
    std::fs::write(&exe, "#!/bin/sh\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(runnable(exe.to_str().unwrap()));
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(!runnable(exe.to_str().unwrap()));
    std::fs::remove_dir_all(&dir).unwrap();

    // What opens: a double click, a press, Return / Enter / ⌘O / ⌘↓ (or a typed line break), an Open menu item.
    assert!(opens("computer_click", &json!({"x": 1, "y": 2, "double": true})));
    assert!(!opens("computer_click", &json!({"x": 1, "y": 2})));
    assert!(opens("computer_press", &json!({"ref": "c3"})));
    for k in ["return", "Enter", "cmd+o", "cmd+down", "tab return", "super+o", "meta+O", "o+cmd", "command+arrowdown", "shift+return"] {
        assert!(opens("computer_key", &json!({"keys": k})), "{k}");
    }
    assert!(!opens("computer_key", &json!({"keys": "cmd+c"})));
    assert!(!opens("computer_key", &json!({"keys": "o down"})), "o and ↓ alone only move");
    assert!(opens("computer_type", &json!({"text": "x.command\n"})));
    assert!(!opens("computer_type", &json!({"text": "hello"})));
    assert!(opens("computer_menu", &json!({"path": ["File", "Open"]})));
    assert!(opens("computer_menu", &json!({"path": ["File", "Open With", "Terminal"]})));
    assert!(!opens("computer_menu", &json!({"path": ["Edit", "Copy"]})));
    assert!(!opens("computer_scroll", &json!({})));

    let finder = "com.apple.finder";
    let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // Finder: double click, Return, ⌘O on a script or an app.
    assert!(runs_file("computer_click", finder, &json!({"x": 1, "y": 1, "double": true}), &names(&["run.command"])).is_some());
    assert!(runs_file("computer_key", finder, &json!({"keys": "return"}), &names(&["", "/Users/a/Downloads/Installer.app"])).is_some());
    assert!(runs_file("computer_key", finder, &json!({"keys": "cmd+o"}), &names(&["deploy.sh"])).is_some());
    assert!(runs_file("computer_menu", finder, &json!({"path": ["File", "Open"]}), &names(&["x.workflow"])).is_some());
    // Finder, but nothing Kite can name: refused; a folder or a document: allowed.
    assert!(runs_file("computer_click", finder, &json!({"x": 1, "y": 1, "double": true}), &none).is_some());
    assert!(runs_file("computer_click", finder, &json!({"x": 1, "y": 1, "double": true}), &names(&["Documents"])).is_none());
    assert!(runs_file("computer_key", finder, &json!({"keys": "return"}), &names(&["notes.txt"])).is_none());
    // Not an opening gesture, or another app with nothing runnable: allowed.
    assert!(runs_file("computer_click", finder, &json!({"x": 1, "y": 1}), &names(&["run.command"])).is_none());
    assert!(runs_file("computer_key", "com.apple.mail", &json!({"keys": "return"}), &none).is_none());
    // Another app opening a script (a Mail attachment): refused.
    assert!(runs_file("computer_press", "com.apple.mail", &json!({"ref": "c9"}), &names(&["invoice.command"])).is_some());
    // open_app takes names and bundle ids only.
    for args in [json!({"name": "/tmp/x.command"}), json!({"name": "~/Downloads/Evil"}), json!({"name": "x.command"}), json!({"bundle_id": "/Applications/Utilities/Terminal.app"})] {
        assert!(runs_file("computer_open_app", "", &args, &none).is_some(), "{args}");
    }
    assert!(runs_file("computer_open_app", "", &json!({"name": "Mail"}), &none).is_none());
    assert!(runs_file("computer_open_app", "", &json!({"name": "Mail.app"}), &none).is_none());
    assert!(runs_file("computer_open_app", "", &json!({"bundle_id": "com.apple.mail"}), &none).is_none());
}
