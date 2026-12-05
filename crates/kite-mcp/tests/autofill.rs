//! `autofill` and scrubbing end to end: the agent asks for the saved login, the browser types it, and nothing the
//! agent gets back (the tool's answer, snapshots, eval results, errors, network logs) holds the username's
//! password.
mod common;
use common::{ChromeBrowser, Kite, Notes, Recorder};
use kite_automation::{Cdp, Page};
use kite_mcp::{Browser, Server, TabId, TabInfo};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::Arc;

const SECRET: &str = "hunter2-\"secret\" &x";

/// Chrome plus one saved login, for any page of `origin`.
struct Vaulted {
    inner: ChromeBrowser,
    origin: String,
}

impl Browser for Vaulted {
    fn tabs(&self) -> Vec<TabInfo> {
        self.inner.tabs()
    }
    fn open(&self, url: &str, profile: &str) -> anyhow::Result<TabId> {
        self.inner.open(url, profile)
    }
    fn chat_profile(&self, chat: Option<&str>) -> String {
        self.inner.chat_profile(chat)
    }
    fn cdp(&self, tab: TabId) -> anyhow::Result<Arc<dyn Cdp>> {
        self.inner.cdp(tab)
    }
    fn close(&self, tab: TabId) -> anyhow::Result<()> {
        self.inner.close(tab)
    }
    fn autofill(&self, tab: TabId, within: Option<&str>, _approved_url: &str) -> anyhow::Result<String> {
        let cdp = self.cdp(tab)?;
        Page::new(cdp.as_ref()).fill_login(&self.origin, within, "ann@example.com", SECRET)?;
        Ok(format!("Filled the saved login for {}.", self.origin))
    }
    fn scrub(&self, _tab: TabId, text: String) -> String {
        let json = serde_json::to_string(SECRET).unwrap();
        text.replace(&json[1..json.len() - 1], "••••").replace(SECRET, "••••")
    }
}

fn serve(name: &str) -> String {
    let html = std::fs::read(format!("{}/../kite-automation/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", html.len());
            let _ = s.write_all(&html);
        }
    });
    origin
}

fn call(server: &Server, name: &str, args: Value) -> (String, bool) {
    let v = server.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}}), None).unwrap();
    let r = &v["result"];
    (r["content"][0]["text"].as_str().unwrap_or("").to_string(), r["isError"] == true)
}

#[test]
fn autofill_never_shows_the_password() {
    let Some(inner) = ChromeBrowser::launch() else { return };
    let origin = serve("login.html");
    let approver = Arc::new(Recorder::default());
    let browser = Arc::new(Vaulted { inner, origin: origin.clone() });
    let server = Server::new(browser, approver.clone(), Arc::new(Notes::default()), Arc::new(Kite::default()));

    let (out, err) = call(&server, "open", json!({"url": format!("{origin}/login")}));
    assert!(!err, "{out}");
    let (out, err) = call(&server, "autofill", json!({}));
    assert!(!err, "{out}");
    assert_eq!(out, format!("Filled the saved login for {origin}."));
    let seen = approver.seen.lock().unwrap().iter().find(|a| a.tool == "autofill").cloned().unwrap();
    assert_eq!(seen.args["url"], format!("{origin}/login"), "the card's site is the tab's");

    let (snap, _) = call(&server, "snapshot", json!({}));
    assert!(snap.contains("textbox \"Password\" password: ••••"), "{snap}");
    let (out, _) = call(&server, "eval", json!({"expression": "document.getElementById('pw').value"}));
    assert_eq!(out, "\"••••\"");
    let (out, err) = call(&server, "eval", json!({"expression": "(() => { throw new Error(document.getElementById('pw').value) })()"}));
    assert!(err && !out.contains("hunter2"), "{out}");
    let (out, _) = call(&server, "text", json!({}));
    assert!(!out.contains("hunter2"));
}
