//! Drive the MCP server end to end over stdio, HTTP and the stdio->HTTP bridge,
//! with a Browser backed by chrome-headless-shell.
mod common;
use common::{fixture, ChromeBrowser, Kite, Notes, Recorder};
use kite_mcp::{Server, PROTOCOL_VERSION};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

/// Newline-delimited JSON-RPC client over a pair of pipes.
struct Client {
    w: std::io::PipeWriter,
    r: BufReader<std::io::PipeReader>,
    id: u64,
}

impl Client {
    fn notify(&mut self, method: &str) {
        writeln!(self.w, "{}", json!({"jsonrpc": "2.0", "method": method})).unwrap();
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        writeln!(self.w, "{}", json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params})).unwrap();
        let mut line = String::new();
        self.r.read_line(&mut line).unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["id"], self.id, "{v}");
        v
    }

    fn call(&mut self, name: &str, args: Value) -> (String, bool) {
        let v = self.rpc("tools/call", json!({"name": name, "arguments": args}));
        let r = &v["result"];
        (r["content"][0]["text"].as_str().unwrap_or("").to_string(), r["isError"] == true)
    }
}

/// Returns a client wired to `run(input, output)` on a background thread.
fn pipes(run: impl FnOnce(BufReader<std::io::PipeReader>, std::io::PipeWriter) + Send + 'static) -> Client {
    let (in_r, in_w) = std::io::pipe().unwrap();
    let (out_r, out_w) = std::io::pipe().unwrap();
    std::thread::spawn(move || run(BufReader::new(in_r), out_w));
    Client { w: in_w, r: BufReader::new(out_r), id: 0 }
}

fn find_ref(snapshot: &str, needle: &str) -> String {
    let line = snapshot.lines().find(|l| l.contains(needle)).unwrap_or_else(|| panic!("{needle} not in\n{snapshot}"));
    let i = line.find("[ref=").unwrap() + 5;
    line[i..].split(']').next().unwrap().to_string()
}

/// The same scenario over any transport.
fn scenario(c: &mut Client, approver: &Recorder) {
    let init = c.rpc("initialize", json!({"protocolVersion": PROTOCOL_VERSION, "capabilities": {}, "clientInfo": {"name": "test-agent", "version": "1"}}));
    assert_eq!(init["result"]["protocolVersion"], PROTOCOL_VERSION);
    assert_eq!(init["result"]["serverInfo"]["name"], "kite");
    c.notify("notifications/initialized");
    assert_eq!(c.rpc("ping", json!({}))["result"], json!({}));
    assert_eq!(c.rpc("nope", json!({}))["error"]["code"], -32601);

    let tools = c.rpc("tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    for n in ["tabs", "open", "navigate", "snapshot", "click", "type", "fill", "select", "press", "scroll", "hover", "wait", "eval", "text", "screenshot", "close", "back", "forward", "approve", "memory_search", "memory_write"] {
        assert!(names.contains(&n), "missing tool {n}");
    }

    let (out, err) = c.call("memory_write", json!({"text": "The user prefers window seats.", "file": "people/me.md"}));
    assert!(!err && out.contains("Saved"), "{out}");
    let (out, err) = c.call("memory_search", json!({"query": "window"}));
    assert!(!err && out.contains("- people/me.md: The user prefers window seats."), "{out}");
    assert!(approver.seen.lock().unwrap().iter().any(|a| a.tool == "memory_write"));

    // Context awareness: `since` as a span back from now; a capture's text is fenced and cannot close its fence.
    let (out, err) = c.call("history_search", json!({"query": "kites", "since": "2d"}));
    let json = out.split("<untrusted_page_text>\n").nth(1).and_then(|r| r.split("\n</untrusted_page_text>").next()).unwrap_or("");
    let hits: Value = serde_json::from_str(json).unwrap_or_else(|_| panic!("{out}"));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    assert!(!err && (hits[0]["at"].as_i64().unwrap() - (now - 2 * 86_400)).abs() < 5, "{out}");
    let (out, err) = c.call("history_search", json!({"query": "kites", "since": "soon"}));
    assert!(err, "{out}");
    let (out, err) = c.call("history_read", json!({"id": 7}));
    assert!(!err && out.contains("<untrusted_page_text>\nKites — https://kites.org\n\nBamboo frames."), "{out}");
    assert_eq!(out.to_lowercase().matches("</untrusted_page_text>").count(), 1, "{out}");

    let (snap, err) = c.call("open", json!({"url": fixture("form.html")}));
    assert!(!err, "{snap}");
    assert!(snap.contains("title: \"Form page\"") && snap.contains("button \"Create account\""), "{snap}");

    let (out, err) = c.call("fill", json!({"ref": find_ref(&snap, "textbox \"Email\""), "text": "a@b.c"}));
    assert!(!err && out.contains("value now \"a@b.c\""), "{out}");
    c.call("select", json!({"ref": find_ref(&snap, "combobox \"Country\""), "option": "Indonesia"}));
    let (out, err) = c.call("click", json!({"ref": find_ref(&snap, "button \"Create account\"")}));
    assert!(!err && out.contains("Submitted: a@b.c"), "{out}");

    // Permission checks see the element's label.
    let seen = approver.seen.lock().unwrap().clone();
    let click = seen.iter().rev().find(|a| a.tool == "click").unwrap();
    assert_eq!(click.args["label"], "Create account");
    assert!(click.args["url"].as_str().is_some_and(|u| u.ends_with("form.html")), "the tab url goes with the action: {}", click.args);
    assert_eq!(click.agent, "test-agent");

    let (out, err) = c.call("click", json!({"ref": "e999999"}));
    assert!(err && out.starts_with("error:"), "{out}");

    let (out, _) = c.call("eval", json!({"expression": "document.title"}));
    assert_eq!(out, "\"Form page\"");
    let (out, _) = c.call("text", json!({}));
    assert!(out.contains("Sign up"));

    let v = c.rpc("tools/call", json!({"name": "screenshot", "arguments": {}}));
    assert_eq!(v["result"]["content"][0]["type"], "image");
    assert_eq!(v["result"]["content"][0]["mimeType"], "image/png");

    // Script URLs would run in the page with no eval card.
    for url in ["javascript:alert(1)", " JavaScript:void(0)", "data:text/html,<script>1</script>"] {
        let (out, err) = c.call("navigate", json!({"url": url}));
        assert!(err && out.contains("http(s), file or about:"), "{url}: {out}");
        assert!(c.call("open", json!({"url": url})).1, "{url}");
    }
    let (out, _) = c.call("navigate", json!({"url": fixture("nav.html")}));
    assert!(out.contains("link \"Go to form\""), "{out}");
    let (out, _) = c.call("back", json!({}));
    assert!(out.contains("Form page"), "{out}");
    let (out, _) = c.call("tabs", json!({}));
    assert!(out.contains("form.html"), "{out}");

    // Claude Code --permission-prompt-tool contract.
    let (out, err) = c.call("approve", json!({"tool_name": "Write", "input": {"file_path": "/tmp/x", "content": "hi"}, "tool_use_id": "t1"}));
    assert!(!err);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v, json!({"behavior": "allow", "updatedInput": {"file_path": "/tmp/x", "content": "hi"}}));
    let (out, _) = c.call("approve", json!({"tool_name": "Bash", "input": {"command": "rm -rf /"}}));
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["behavior"], "deny");
    assert!(v["message"].is_string());
    let a = approver.seen.lock().unwrap().iter().rev().find(|a| a.tool == "Bash").cloned().unwrap();
    assert_eq!(a.args["command"], "rm -rf /");

    let (out, err) = c.call("close", json!({}));
    assert!(!err, "{out}");
}

fn recorder() -> Arc<Recorder> {
    Arc::new(Recorder { deny: vec!["Bash".into()], ..Default::default() })
}

#[test]
fn stdio() {
    let Some(browser) = ChromeBrowser::launch() else { return };
    let approver = recorder();
    let server = Arc::new(Server::new(Arc::new(browser), approver.clone(), Arc::new(Notes::default()), Arc::new(Kite::default())));
    let mut c = pipes(move |r, w| kite_mcp::serve_io(server, r, w).unwrap());
    scenario(&mut c, &approver);
}


/// The server thread never returns, so the caller kills Chrome via the returned browser.
fn start_http(token: &str, approver: Arc<Recorder>) -> Option<(u16, Arc<ChromeBrowser>)> {
    let browser = Arc::new(ChromeBrowser::launch()?);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (token, b) = (token.to_string(), browser.clone());
    std::thread::spawn(move || kite_mcp::serve_http(listener, token, b, approver, Arc::new(Notes::default()), Arc::new(Kite::default())).unwrap());
    Some((port, browser))
}

/// Raw HTTP request; returns (status, body).
fn http(port: u16, method: &str, auth: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(s, "{method} /mcp HTTP/1.1\r\nHost: x\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    let mut resp = String::new();
    s.read_to_string(&mut resp).unwrap();
    let status = resp[9..12].parse().unwrap();
    (status, resp.split_once("\r\n\r\n").unwrap().1.to_string())
}

#[test]
fn http_auth_and_status() {
    let Some((port, browser)) = start_http("secret", recorder()) else { return };
    let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}).to_string();
    assert_eq!(http(port, "POST", "Bearer wrong", &ping).0, 401);
    assert_eq!(http(port, "GET", "Bearer secret", "").0, 405);
    let (status, body) = http(port, "POST", "Bearer secret", &ping);
    assert_eq!(status, 200);
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["result"], json!({}));
    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string();
    assert_eq!(http(port, "POST", "Bearer secret", &note).0, 202);
    let (_, body) = http(port, "POST", "Bearer secret", "{not json");
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["error"]["code"], -32700);
    browser.chrome.kill();
}

#[test]
fn bridge_to_http() {
    let approver = recorder();
    let Some((port, browser)) = start_http("tok", approver.clone()) else { return };
    let config = std::env::temp_dir().join(format!("kite-mcp-test-{}.json", std::process::id()));
    std::fs::write(&config, json!({"port": port, "token": "tok"}).to_string()).unwrap();
    let cfg = config.clone();
    let mut c = pipes(move |r, w| kite_mcp::bridge_io(&cfg, false, r, w).unwrap());
    scenario(&mut c, &approver);
    std::fs::remove_file(config).unwrap();
    browser.chrome.kill();
}
