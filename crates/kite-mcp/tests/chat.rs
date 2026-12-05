//! Chat routing without a browser: `?chat=<id>` on the MCP url reaches the Approver.
mod common;
use common::{Notes, Recorder};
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
    fn open(&self, _: &str) -> anyhow::Result<TabId> {
        anyhow::bail!("no browser")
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
    let server = Server::new(Arc::new(NoBrowser), rec.clone(), Arc::new(Notes::default()));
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
    std::thread::spawn(move || kite_mcp::serve_http(listener, "tok".into(), Arc::new(NoBrowser), ap, Arc::new(Notes::default())).unwrap());
    let body = approve_msg().to_string();
    for path in ["/mcp?chat=42", "/mcp"] {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "POST {path} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer tok\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();
        assert!(resp.starts_with("HTTP/1.1 200"), "{resp}");
    }
    assert_eq!(*rec.chats.lock().unwrap(), [Some("42".to_string()), None]);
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

#[test]
fn approve_returns_the_edited_input() {
    let server = Server::new(Arc::new(NoBrowser), Arc::new(Editor), Arc::new(Notes::default()));
    let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "approve",
        "arguments": {"tool_name": "Write", "input": {"file_path": "a.txt", "content": "original"}}}});
    let resp = server.handle(&msg, None).unwrap();
    let v: Value = serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(v, json!({"behavior": "allow", "updatedInput": {"file_path": "a.txt", "content": "edited"}}));
}
