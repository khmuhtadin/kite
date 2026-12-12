//! Chat routing without a browser: `?chat=<id>` on the MCP url reaches the Approver.
mod common;
use common::{Kite, Notes, Recorder};
use kite_mcp::{Browser, Server, TabId, TabInfo};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

struct NoBrowser;

impl Browser for NoBrowser {
    fn tabs(&self) -> Vec<TabInfo> {
        Vec::new()
    }
    fn open(&self, _: &str, _: &str) -> anyhow::Result<TabId> {
        anyhow::bail!("no browser")
    }
    fn chat_profile(&self, _: Option<&str>) -> String {
        "default".into()
    }
    fn cdp(&self, _: TabId) -> anyhow::Result<Arc<dyn kite_automation::Cdp>> {
        anyhow::bail!("no browser")
    }
    fn close(&self, _: TabId) -> anyhow::Result<()> {
        anyhow::bail!("no browser")
    }
}

fn approve_msg() -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "approve",
        "arguments": {"tool_name": "Write", "input": {"file_path": "a.txt"}}}})
}

#[test]
fn handle_passes_the_chat() {
    let rec = Arc::new(Recorder::default());
    let server = Server::new(Arc::new(NoBrowser), rec.clone(), Arc::new(Notes::default()), Arc::new(Kite::default()));
    server.handle(&approve_msg(), Some("7"));
    server.handle(&approve_msg(), None);
    assert_eq!(*rec.chats.lock().unwrap(), [Some("7".to_string()), None]);
    assert!(rec.seen.lock().unwrap().iter().all(|a| a.project_root.is_none()), "the app resolves the folder");
}

#[test]
fn http_query_names_the_chat() {
    let rec = Arc::new(Recorder::default());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let ap = rec.clone();
    std::thread::spawn(move || kite_mcp::serve_http(listener, "tok".into(), Arc::new(NoBrowser), ap, Arc::new(Notes::default()), Arc::new(Kite::default())).unwrap());
    let body = approve_msg().to_string();
    let token = kite_mcp::chat_token(42).unwrap();
    for (path, bearer, status) in [
        ("/mcp?chat=42", "tok", 401),
        ("/mcp?chat=43", token.as_str(), 401),
        ("/mcp?chat=42&client=cli", token.as_str(), 401),
        ("/mcp?chat=42", token.as_str(), 200),
        ("/mcp", "tok", 200),
    ] {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "POST {path} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {bearer}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();
        assert!(resp.starts_with(&format!("HTTP/1.1 {status}")), "{resp}");
    }
    assert_eq!(*rec.chats.lock().unwrap(), [Some("42".to_string()), None]);

    // Both reservations are global to the browser server, not one chat.
    let destination = kite_mcp::secure_lease(701).unwrap();
    let source = kite_mcp::secure_lease(702).unwrap();
    assert!(kite_mcp::is_verifying(701) && kite_mcp::is_verifying(702));
    assert!(kite_mcp::secure_lease(701).is_err());
    drop(source);
    assert!(kite_mcp::is_verifying(701) && !kite_mcp::is_verifying(702));
    drop(destination);
    assert!(!kite_mcp::is_verifying(701));
    assert!(kite_mcp::secure_lease(701).is_ok());
}

fn call(name: &str, args: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}})
}

#[test]
fn history_spans_reject_overflow() {
    let server = Server::new(Arc::new(NoBrowser), Arc::new(Recorder::default()), Arc::new(Notes::default()), Arc::new(Kite::default()));
    for since in ["9223372036854775807d", "-9223372036854775808m", "-1h"] {
        let r = server.handle(&call("history_search", json!({"query": "tea", "since": since})), None).unwrap();
        assert_eq!(r["result"]["isError"], true, "{r}");
    }
}

#[test]
fn malformed_requests_return_rpc_errors() {
    let server = Server::new(Arc::new(NoBrowser), Arc::new(Recorder::default()), Arc::new(Notes::default()), Arc::new(Kite::default()));
    for request in [json!(null), json!([]), json!({}), json!({"jsonrpc": "1.0", "id": 1, "method": "ping"}),
        json!({"jsonrpc": "2.0", "id": {}, "method": "ping"})] {
        let r = server.handle(&request, None).expect("invalid request must get an error");
        assert_eq!(r["error"]["code"], -32600, "{r}");
        assert_eq!(r["id"], Value::Null);
    }
    let mut request = call("memory_write", json!([]));
    assert_eq!(server.handle(&request, None).unwrap()["error"]["code"], -32602);
    request["params"] = json!(true);
    assert_eq!(server.handle(&request, None).unwrap()["error"]["code"], -32602);
    assert!(server.handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), None).is_none());
    assert!(server.handle(&json!({"jsonrpc": "2.0", "id": 1, "result": {}}), None).is_none());
}

#[test]
fn oversized_http_bodies_are_rejected() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || kite_mcp::serve_http(listener, "tok".into(), Arc::new(NoBrowser), Arc::new(Recorder::default()), Arc::new(Notes::default()), Arc::new(Kite::default())).unwrap());
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
    let body = " ".repeat(10 * 1024 * 1024 + 1);
    write!(stream, "POST /mcp HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer tok\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 413"), "{response}");
}

#[test]
fn oversized_stdio_messages_are_rejected() {
    let server = Arc::new(Server::new(Arc::new(NoBrowser), Arc::new(Recorder::default()), Arc::new(Notes::default()), Arc::new(Kite::default())));
    let input = std::io::Cursor::new(vec![b' '; 10 * 1024 * 1024 + 1]);
    assert!(kite_mcp::serve_io(server, input, Vec::new()).is_err());
}

#[test]
fn kite_tools_are_approved_then_run() {
    let rec = Arc::new(Recorder { deny: vec!["kite_remove_provider".into()], ..Default::default() });
    let kite = Arc::new(Kite::default());
    let server = Server::new(Arc::new(NoBrowser), rec.clone(), Arc::new(Notes::default()), kite.clone());
    let args = json!({"name": "OpenRouter", "base_url": "https://openrouter.ai/api/v1", "model": "openai/gpt-5"});
    let r = server.handle(&call("kite_add_provider", args.clone()), Some("3")).unwrap();
    assert_eq!(r["result"]["content"][0]["text"], "ran kite_add_provider");
    let r = server.handle(&call("kite_remove_provider", json!({"name": "OpenRouter"})), Some("3")).unwrap();
    assert_eq!(r["result"]["isError"], true, "denied: {r}");
    assert_eq!(*kite.0.lock().unwrap(), [("kite_add_provider".to_string(), args)], "a denied tool never runs");
    let seen: Vec<String> = rec.seen.lock().unwrap().iter().map(|a| a.tool.clone()).collect();
    assert_eq!(seen, ["kite_add_provider", "kite_remove_provider"]);
}

#[test]
fn kite_tools_never_touch_keys_or_permission_mode() {
    let server = Server::new(Arc::new(NoBrowser), Arc::new(Recorder::default()), Arc::new(Notes::default()), Arc::new(Kite::default()));
    let r = server.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}), None).unwrap();
    let tools = r["result"]["tools"].as_array().unwrap();
    let kite: Vec<&Value> = tools.iter().filter(|t| t["name"].as_str().unwrap().starts_with("kite_")).collect();
    assert_eq!(kite.len(), 10);
    for t in kite {
        let text = t.to_string().to_lowercase();
        assert!(t["inputSchema"]["properties"].get("api_key").is_none() && t["inputSchema"]["properties"].get("tab").is_none(), "{t}");
        assert!(!text.contains("permission_mode") && !text.contains("\"rules\""), "{t}");
    }
}
/// Approves with the user's edit: the content they typed on the card.
struct Editor;

impl kite_mcp::Approver for Editor {
    fn approve(&self, _: Option<&str>, _: kite_perm::Action) -> bool {
        true
    }
    fn approve_edit(&self, _: Option<&str>, a: kite_perm::Action) -> Option<Value> {
        let mut args = a.args;
        args["content"] = json!("edited");
        Some(args)
    }
}

#[derive(Default)]
struct FakePanel {
    shown: std::sync::Mutex<Vec<(Option<String>, String, Value)>>,
}

impl kite_mcp::Panel for FakePanel {
    fn show(&self, chat: Option<&str>, kind: &str, data: Value) -> anyhow::Result<()> {
        self.shown.lock().unwrap().push((chat.map(String::from), kind.into(), data));
        Ok(())
    }
    fn propose_automation(&self, _: Option<&str>, spec: Value) -> anyhow::Result<String> {
        Ok(format!("auto-{}", spec["name"].as_str().unwrap_or("")))
    }
    /// The user picks each question's first option, and skips one without options.
    fn ask(&self, chat: Option<&str>, questions: Value) -> anyhow::Result<Vec<Option<String>>> {
        anyhow::ensure!(chat == Some("3"), "asked in chat {chat:?}");
        Ok(questions.as_array().unwrap().iter().map(|q| q["options"][0].as_str().map(String::from)).collect())
    }
}

#[test]
fn approve_returns_the_edited_input() {
    let server = Server::new(Arc::new(NoBrowser), Arc::new(Editor), Arc::new(Notes::default()), Arc::new(Kite::default()));
    let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "approve",
        "arguments": {"tool_name": "Write", "input": {"file_path": "a.txt", "content": "original"}}}});
    let resp = server.handle(&msg, None).unwrap();
    let v: Value = serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(v, json!({"behavior": "allow", "updatedInput": {"file_path": "a.txt", "content": "edited"}}));
}

/// kite-mcp keeps the first panel set in a process: every test here sets this one.
fn fake_panel() -> Arc<FakePanel> {
    static PANEL: std::sync::OnceLock<Arc<FakePanel>> = std::sync::OnceLock::new();
    let panel = PANEL.get_or_init(|| Arc::new(FakePanel::default())).clone();
    kite_mcp::set_panel(panel.clone());
    panel
}

#[test]
fn show_and_propose_reach_the_panel() {
    let panel = fake_panel();
    let server = Server::new(Arc::new(NoBrowser), Arc::new(Recorder::default()), Arc::new(Notes::default()), Arc::new(Kite::default()));
    let call = |name: &str, args: Value| {
        server.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}}), Some("3")).unwrap()
    };
    let r = call("show", json!({"kind": "checklist", "data": {"items": [{"text": "a"}]}}));
    assert_eq!(r["result"]["isError"], Value::Null, "{r}");
    assert_eq!(panel.shown.lock().unwrap()[0].1, "checklist");
    assert_eq!(panel.shown.lock().unwrap()[0].0.as_deref(), Some("3"));
    assert_eq!(call("show", json!({"kind": "poem", "data": {}}))["result"]["isError"], true);
    let r = call("automation_propose", json!({"name": "news", "prompt": "p", "schedule": "daily 08:00"}));
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("auto-news"));
    let list = server.handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}), None).unwrap();
    assert!(list["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "show"));
}

#[test]
fn ask_user_waits_for_the_answers() {
    fake_panel();
    let server = Server::new(Arc::new(NoBrowser), Arc::new(Recorder::default()), Arc::new(Notes::default()), Arc::new(Kite::default()));
    let call = |args: Value| {
        server.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "ask_user", "arguments": args}}), Some("3")).unwrap()
    };
    let r = call(json!({"questions": [
        {"question": "Which animal?", "options": ["Cat", "Goat", "Both"]},
        {"question": "Anything else?"}
    ]}));
    assert_eq!(r["result"]["isError"], Value::Null, "{r}");
    assert_eq!(r["result"]["content"][0]["text"], "Q: Which animal?\nA: Cat\n\nQ: Anything else?\nA: (skipped)");
    assert_eq!(call(json!({"questions": []}))["result"]["isError"], true);
    assert_eq!(call(json!({"questions": [{"question": " "}]}))["result"]["isError"], true);
    let list = server.handle(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}), None).unwrap();
    assert!(list["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "ask_user"));
}
