#![allow(dead_code)]
//! Test helpers: a tiny HTTP server and an MCP stub (tabs + approve tools).
use kite_agents::{Event, Session};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

pub struct Req {
    pub path: String,
    pub auth: String,
    pub body: Value,
}

/// (status, content type, body)
pub type Handler = dyn Fn(&Req) -> (u16, &'static str, String) + Send + Sync;

/// Serves on 127.0.0.1, one thread per connection. Returns "http://127.0.0.1:port".
pub fn serve(h: Arc<Handler>) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let h = h.clone();
            std::thread::spawn(move || {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut first = String::new();
                r.read_line(&mut first).unwrap();
                let path = first.split_whitespace().nth(1).unwrap_or("").to_string();
                let (mut len, mut auth) = (0, String::new());
                loop {
                    let mut line = String::new();
                    r.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    let (k, v) = line.split_once(':').unwrap();
                    match k.to_ascii_lowercase().as_str() {
                        "content-length" => len = v.trim().parse().unwrap(),
                        "authorization" => auth = v.trim().to_string(),
                        _ => {}
                    }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
                let (status, ctype, out) = h(&Req { path, auth, body });
                let mut s = s;
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nMcp-Session-Id: sess-1\r\nConnection: close\r\n\r\n",
                    out.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(out.as_bytes());
            });
        }
    });
    format!("http://{addr}")
}

/// MCP stub: `tabs` and Claude's `approve` (always allows). Records every tools/call.
pub fn mcp_stub(calls: Arc<Mutex<Vec<Value>>>, token: &'static str) -> Arc<Handler> {
    Arc::new(move |r: &Req| {
        if r.auth != format!("Bearer {token}") {
            return (401, "text/plain", "unauthorized".into());
        }
        let id = r.body["id"].clone();
        let result = match r.body["method"].as_str().unwrap_or("") {
            "initialize" => json!({"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "kite", "version": "0"}}),
            "tools/list" => json!({"tools": [
                {"name": "tabs", "description": "List open browser tabs", "inputSchema": {"type": "object", "properties": {}}},
                {"name": "approve", "description": "Permission prompt", "inputSchema": {"type": "object", "properties": {"tool_name": {"type": "string"}, "input": {"type": "object"}}, "required": ["tool_name", "input"]}},
            ]}),
            "tools/call" => {
                calls.lock().unwrap().push(r.body["params"].clone());
                let p = &r.body["params"];
                let text = if p["name"] == "approve" {
                    json!({"behavior": "allow", "updatedInput": p["arguments"]["input"]}).to_string()
                } else {
                    "1 tab: https://example.com".to_string()
                };
                json!({"content": [{"type": "text", "text": text}], "isError": false})
            }
            "ping" => json!({}),
            _ if id.is_null() => return (202, "text/plain", String::new()),
            m => return (200, "application/json", json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": m}}).to_string()),
        };
        let msg = json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string();
        // Answer tools/list as SSE to exercise both response styles.
        if r.body["method"] == "tools/list" {
            (200, "text/event-stream", format!("event: message\ndata: {msg}\n\n"))
        } else {
            (200, "application/json", msg)
        }
    })
}

/// Collect one turn. Permissions are answered with `allow`.
pub fn turn(s: &mut dyn Session, allow: bool) -> Vec<Event> {
    let mut out = Vec::new();
    while let Some(e) = s.next_event() {
        println!("{e:?}");
        if let Event::Permission { id, .. } = &e {
            s.respond(id, allow).unwrap();
        }
        let done = matches!(e, Event::Done { .. });
        out.push(e);
        if done {
            break;
        }
    }
    out
}

pub fn text(events: &[Event]) -> String {
    events.iter().filter_map(|e| if let Event::Text(t) = e { Some(t.as_str()) } else { None }).collect()
}

pub fn tmp_dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("kite-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
