//! Websocket Cdp and a headless Chrome launcher, for tests and dev tools.
use crate::{Cdp, Listener};
use anyhow::{anyhow, bail, Context};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tungstenite::{Message, WebSocket};

pub struct WsCdp {
    ws: Mutex<WebSocket<TcpStream>>,
    next_id: AtomicU64,
    /// Events seen while waiting for replies, oldest first (`take_events`).
    events: Mutex<Vec<Value>>,
    /// `subscribe`: event name and its listener, called from `send` as the event is read.
    listeners: Mutex<Vec<(String, Listener)>>,
}

impl WsCdp {
    /// `url` is a page target's webSocketDebuggerUrl.
    pub fn connect(url: &str) -> anyhow::Result<WsCdp> {
        let host = url.trim_start_matches("ws://").split('/').next().unwrap();
        let stream = TcpStream::connect(host)?;
        stream.set_read_timeout(Some(Duration::from_secs(60)))?;
        let (ws, _) = tungstenite::client(url, stream).map_err(|e| anyhow!("ws connect {url}: {e}"))?;
        Ok(WsCdp { ws: Mutex::new(ws), next_id: AtomicU64::new(1), events: Mutex::new(Vec::new()), listeners: Mutex::new(Vec::new()) })
    }
}

impl WsCdp {
    /// The events (`{method, params}`) seen so far; clears them.
    pub fn take_events(&self) -> Vec<Value> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }
}

impl Cdp for WsCdp {
    fn send(&self, method: &str, params: Value) -> anyhow::Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut ws = self.ws.lock().unwrap();
        ws.send(Message::text(json!({"id": id, "method": method, "params": params}).to_string()))?;
        loop {
            let Message::Text(t) = ws.read()? else { continue };
            let v: Value = serde_json::from_str(t.as_str())?;
            if v["method"].is_string() {
                for (event, listener) in self.listeners.lock().unwrap().iter() {
                    if v["method"] == event.as_str() {
                        listener(&v["params"]);
                    }
                }
                self.events.lock().unwrap().push(v);
                continue;
            }
            if v["id"].as_u64() != Some(id) {
                continue; // stale reply
            }
            if !v["error"].is_null() {
                bail!("{method}: {}", v["error"]["message"].as_str().unwrap_or("error"));
            }
            return Ok(v["result"].clone());
        }
    }

    /// Events are read only while a `send` waits for its reply.
    fn subscribe(&self, event: &str, listener: Listener) {
        let mut listeners = self.listeners.lock().unwrap();
        listeners.retain(|(e, _)| e != event);
        listeners.push((event.to_string(), listener));
    }
}

/// A headless Chrome with --remote-debugging-port. Killed on drop.
pub struct Chrome {
    child: Mutex<Child>,
    pub port: u16,
    dir: PathBuf,
}

impl Chrome {
    /// `$KITE_CHROME`, else chrome-headless-shell under ~/Projects/kite-target/chrome. None if missing.
    pub fn binary() -> Option<PathBuf> {
        let p = match std::env::var("KITE_CHROME") {
            Ok(p) => PathBuf::from(p),
            Err(_) => PathBuf::from(std::env::var("HOME").ok()?)
                .join("Projects/kite-target/chrome/chrome-headless-shell-mac-arm64/chrome-headless-shell"),
        };
        p.exists().then_some(p)
    }

    pub fn launch(bin: &Path) -> anyhow::Result<Chrome> {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!("kite-chrome-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let mut child = Command::new(bin)
            .args(["--headless", "--remote-debugging-port=0", "--no-first-run", "--window-size=1280,800"])
            .arg(format!("--user-data-dir={}", dir.display()))
            .arg("about:blank")
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("spawn {}", bin.display()))?;
        let mut lines = BufReader::new(child.stderr.take().unwrap()).lines();
        let mut port = None;
        for line in lines.by_ref() {
            let line = line?;
            if let Some(rest) = line.strip_prefix("DevTools listening on ws://127.0.0.1:") {
                port = rest.split('/').next().and_then(|p| p.parse().ok());
                break;
            }
        }
        // Keep draining stderr so Chrome never blocks on a full pipe.
        std::thread::spawn(move || lines.for_each(drop));
        let port = port.context("chrome did not print its DevTools port")?;
        Ok(Chrome { child: Mutex::new(child), port, dir })
    }

    /// Open a tab; returns (target id, webSocketDebuggerUrl).
    pub fn new_tab(&self, url: &str) -> anyhow::Result<(String, String)> {
        let v: Value = serde_json::from_str(&self.http("PUT", &format!("/json/new?{url}"))?)?;
        Ok((v["id"].as_str().context("no id")?.into(), v["webSocketDebuggerUrl"].as_str().context("no ws url")?.into()))
    }

    pub fn close_tab(&self, id: &str) -> anyhow::Result<()> {
        self.http("GET", &format!("/json/close/{id}"))?;
        Ok(())
    }

    /// Page targets from /json/list.
    pub fn targets(&self) -> anyhow::Result<Vec<Value>> {
        let v: Vec<Value> = serde_json::from_str(&self.http("GET", "/json/list")?)?;
        Ok(v.into_iter().filter(|t| t["type"] == "page").collect())
    }

    fn http(&self, method: &str, path: &str) -> anyhow::Result<String> {
        let mut s = TcpStream::connect(("127.0.0.1", self.port))?;
        write!(s, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n", self.port)?;
        // Chrome keeps the connection open, so read exactly Content-Length bytes.
        let mut r = BufReader::new(s);
        let mut status = String::new();
        r.read_line(&mut status)?;
        let mut len = 0;
        loop {
            let mut h = String::new();
            r.read_line(&mut h)?;
            if h.trim().is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                if k.eq_ignore_ascii_case("content-length") {
                    len = v.trim().parse()?;
                }
            }
        }
        if !status.starts_with("HTTP/1.1 200") {
            bail!("{method} {path}: {}", status.trim());
        }
        let mut body = vec![0; len];
        r.read_exact(&mut body)?;
        Ok(String::from_utf8(body)?)
    }
}

impl Chrome {
    /// Stop Chrome and remove its profile dir. Also done on drop.
    pub fn kill(&self) {
        let mut child = self.child.lock().unwrap();
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Drop for Chrome {
    fn drop(&mut self) {
        self.kill();
    }
}
