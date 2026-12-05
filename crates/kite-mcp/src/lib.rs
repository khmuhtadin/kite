//! kite-mcp: MCP server exposing Kite's browser tools. See INTERFACES.md.
//! JSON-RPC 2.0, protocol 2025-06-18, over stdio or Streamable HTTP (JSON responses; tool calls answer as an event stream).
use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub mod agents;
mod net;
pub use net::watch_text;
mod pages;
mod panel;
mod tools;

pub use panel::{set_panel, Panel};

pub const PROTOCOL_VERSION: &str = "2025-06-18";

pub type TabId = u64;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabInfo {
    pub id: TabId,
    pub url: String,
    pub title: String,
    pub active: bool,
    /// The Kite profile (cookies and storage) the tab is in: "default" or one the user made.
    pub profile: String,
}

pub trait Browser: Send + Sync {
    fn tabs(&self) -> Vec<TabInfo>;
    /// Open `url` in a new tab of `profile` (`chat_profile`).
    fn open(&self, url: &str, profile: &str) -> anyhow::Result<TabId>;
    /// The profile a chat's agent browses in; "default" for outside agents.
    fn chat_profile(&self, chat: Option<&str>) -> String;
    fn cdp(&self, tab: TabId) -> anyhow::Result<Arc<dyn kite_automation::Cdp>>;
    fn close(&self, tab: TabId) -> anyhow::Result<()>;
    /// The alert/confirm/prompt the tab's page shows, as text (`pages.rs`), or None.
    fn dialog(&self, _tab: TabId) -> Option<String> {
        None
    }
    /// Answer the tab's dialog: OK (`accept`) or Cancel, with `text` for a prompt.
    fn answer_dialog(&self, _tab: TabId, _accept: bool, _text: Option<String>) -> anyhow::Result<()> {
        bail!("this browser has no page dialogs")
    }
    /// Save a boost: CSS and JS Kite injects into every page of `host`.
    fn save_boost(&self, _host: &str, _css: &str, _js: &str) -> anyhow::Result<()> {
        bail!("this browser has no boosts")
    }
}

/// Blocks until the user answers. `chat` is the Kite chat the calling agent belongs to (`?chat=<id>` on
/// its MCP url); the app takes that chat's folder as the action's project_root. None: an outside agent
/// (`kite mcp`), which has no project.
pub trait Approver: Send + Sync {
    fn approve(&self, chat: Option<&str>, a: kite_perm::Action) -> bool;
    /// Like `approve`, returning the args to run with (the user may have edited them). None: denied.
    fn approve_edit(&self, chat: Option<&str>, a: kite_perm::Action) -> Option<Value> {
        let args = a.args.clone();
        self.approve(chat, a).then_some(args)
    }
    /// Outline the target element and attach `args.preview` (base64 JPEG around it) before asking.
    fn preview(&self, _chat: Option<&str>, _a: &kite_perm::Action) -> bool {
        false
    }
}

/// The user's long-term memory (Markdown files under `~/Kite/memory`, indexed by kite-store), for
/// `memory_search` / `memory_write`.
pub trait Memory: Send + Sync {
    /// Best matches first, as (file, heading, snippet).
    fn search(&self, query: &str) -> anyhow::Result<Vec<(String, String, String)>>;
    /// Append `text` to `file`, a path under the memory folder (None: preferences.md). `chat`: the chat it came from.
    fn write(&self, text: &str, file: Option<&str>, chat: Option<&str>) -> anyhow::Result<()>;
}

/// Kite itself, for the `kite_*` tools: `tool` is one of them (already approved), `args` its arguments.
/// Returns the text the agent sees. Nothing here changes permission mode or rules or reads API keys.
pub trait KiteControl: Send + Sync {
    fn run(&self, tool: &str, args: &Value) -> anyhow::Result<String>;
}

/// `mcp.json` written by a running Kite so other agents can reach it.
#[derive(Debug, Serialize, Deserialize)]
pub struct McpConfig {
    pub port: u16,
    pub token: String,
}

/// `~/Library/Application Support/Kite/mcp.json`
pub fn config_path() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Library/Application Support/Kite/mcp.json")
}

const INSTRUCTIONS: &str = "Kite browser tools. Start with `open` (or `snapshot` for the current tab). \
Snapshots list elements as `role \"name\" [ref=e12]`; pass refs to click, type, fill, select, press and hover. \
Every action returns what changed (url, title, new text, dialogs, element gone), so you don't need a new snapshot after each step. \
`memory_search` searches what Kite remembers about the user (Markdown files: preferences, people, projects, sites, what was done on which day): \
search it before tasks that depend on the user's preferences, and save new lasting facts with `memory_write`. \
The `kite_*` tools look at and change Kite itself (status, providers, imports, settings); read the `kite` skill before using them. \
For big tasks, run parts in parallel with `agents_start` / `agents_wait`; share findings with `board_post` / `board_read`; \
`project_info` has the chat's project; `tabs_handoff` gives a tab you opened to the user.";

pub struct Server {
    browser: Arc<dyn Browser>,
    approver: Arc<dyn Approver>,
    memory: Arc<dyn Memory>,
    control: Arc<dyn KiteControl>,
    current: Mutex<Option<TabId>>,
    agent: Mutex<String>,
}

impl Server {
    pub fn new(browser: Arc<dyn Browser>, approver: Arc<dyn Approver>, memory: Arc<dyn Memory>, control: Arc<dyn KiteControl>) -> Server {
        Server { browser, approver, memory, control, current: Mutex::new(None), agent: Mutex::new("agent".into()) }
    }

    /// Handle one JSON-RPC message from an agent of `chat`. Returns the response, or None for
    /// notifications and responses.
    pub fn handle(&self, msg: &Value, chat: Option<&str>) -> Option<Value> {
        let method = msg["method"].as_str()?;
        let id = msg.get("id")?.clone();
        let params = &msg["params"];
        let result = match method {
            "initialize" => {
                if let Some(name) = params["clientInfo"]["name"].as_str() {
                    // Codex's MCP client calls itself "codex-mcp-client"; approval cards show this name.
                    *self.agent.lock().unwrap() = if name == "codex-mcp-client" { "Codex".into() } else { name.to_string() };
                }
                Ok(json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "kite", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS,
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": ([tools::list().as_array().unwrap().clone(), net::list()].concat())})),
            "tools/call" => match params["name"].as_str() {
                None => Err((-32602, "missing tool name".to_string())),
                Some(name) => {
                    let args = if params["arguments"].is_object() { params["arguments"].clone() } else { json!({}) };
                    Ok(match self.call_tool(name, args, chat) {
                        Ok(content) => json!({"content": content}),
                        Err(e) => json!({"content": [{"type": "text", "text": format!("error: {e:#}")}], "isError": true}),
                    })
                }
            },
            _ => Err((-32601, format!("method not found: {method}"))),
        };
        Some(match result {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
        })
    }

    fn handle_text(&self, body: &str, chat: Option<&str>) -> Option<Value> {
        match serde_json::from_str::<Value>(body) {
            Ok(msg) => self.handle(&msg, chat),
            Err(e) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("parse error: {e}")}})),
        }
    }

    fn agent(&self) -> String {
        self.agent.lock().unwrap().clone()
    }

    fn set_current(&self, tab: TabId) {
        *self.current.lock().unwrap() = Some(tab);
    }
}

pub fn serve_stdio(b: Arc<dyn Browser>, ap: Arc<dyn Approver>, mem: Arc<dyn Memory>, kite: Arc<dyn KiteControl>) -> anyhow::Result<()> {
    serve_io(Arc::new(Server::new(b, ap, mem, kite)), std::io::stdin().lock(), std::io::stdout())
}

/// Newline-delimited JSON-RPC. Each request runs on its own thread, so a pending
/// approval does not block other calls.
pub fn serve_io(server: Arc<Server>, input: impl BufRead, output: impl Write + Send + 'static) -> anyhow::Result<()> {
    let output = Arc::new(Mutex::new(output));
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let (server, output) = (server.clone(), output.clone());
        std::thread::spawn(move || {
            if let Some(resp) = server.handle_text(&line, None) {
                let mut out = output.lock().unwrap();
                let _ = writeln!(out, "{resp}");
                let _ = out.flush();
            }
        });
    }
    Ok(())
}

/// Streamable HTTP on an already bound listener: POST /mcp with `Authorization: Bearer <token>`, JSON
/// responses. `/mcp?chat=<id>` tells the Approver which chat the agent works for.
pub fn serve_http(
    listener: TcpListener,
    token: String,
    b: Arc<dyn Browser>,
    ap: Arc<dyn Approver>,
    mem: Arc<dyn Memory>,
    kite: Arc<dyn KiteControl>,
) -> anyhow::Result<()> {
    let http = tiny_http::Server::from_listener(listener, None).map_err(|e| anyhow::anyhow!("mcp http server: {e}"))?;
    let server = Arc::new(Server::new(b, ap, mem, kite));
    let auth = format!("Bearer {token}");
    for mut req in http.incoming_requests() {
        let (server, auth) = (server.clone(), auth.clone());
        std::thread::spawn(move || {
            let (path, query) = req.url().split_once('?').unwrap_or((req.url(), ""));
            let chat = query.split('&').find_map(|kv| kv.strip_prefix("chat=")).map(str::to_string);
            let status = if path != "/mcp" {
                404
            } else if !req.headers().iter().any(|h| h.field.equiv("Authorization") && h.value.as_str() == auth) {
                401
            } else if *req.method() != tiny_http::Method::Post {
                405
            } else {
                let mut body = String::new();
                if req.as_reader().read_to_string(&mut body).is_err() {
                    400
                } else if body.contains("\"tools/call\"") {
                    respond_stream(req, move || server.handle_text(&body, chat.as_deref()));
                    return;
                } else if let Some(resp) = server.handle_text(&body, chat.as_deref()) {
                    let header = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
                    let _ = req.respond(tiny_http::Response::from_string(resp.to_string()).with_header(header));
                    return;
                } else {
                    202
                }
            };
            let _ = req.respond(tiny_http::Response::empty(status));
        });
    }
    Ok(())
}

/// A tool call can wait minutes for the user's approval. Clients give up on a POST with no answer (Claude Code
/// after 60 s), so the answer is an event stream: headers now, a comment every 15 s, the response at the end.
fn respond_stream(req: tiny_http::Request, work: impl FnOnce() -> Option<Value> + Send + 'static) {
    let mut w = req.into_writer();
    let _ = w.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n");
    let _ = w.flush();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(work()));
    loop {
        let event = match rx.recv_timeout(std::time::Duration::from_secs(15)) {
            Ok(Some(resp)) => format!("event: message\ndata: {resp}\n\n"),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => ": waiting\n\n".to_string(),
            _ => return,
        };
        if w.write_all(event.as_bytes()).is_err() || w.flush().is_err() || event.starts_with("event") {
            return;
        }
    }
}

/// `kite mcp`: relay stdio to a running Kite's HTTP server (port + token from `config`).
pub fn bridge(config: &Path) -> anyhow::Result<()> {
    bridge_io(config, std::io::stdin().lock(), std::io::stdout())
}

pub fn bridge_io(config: &Path, input: impl BufRead, output: impl Write + Send + 'static) -> anyhow::Result<()> {
    let text = std::fs::read_to_string(config).with_context(|| format!("is Kite running? cannot read {}", config.display()))?;
    let cfg: Arc<McpConfig> = Arc::new(serde_json::from_str(&text)?);
    let output = Arc::new(Mutex::new(output));
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let (cfg, output) = (cfg.clone(), output.clone());
        std::thread::spawn(move || {
            let resp = match post(&cfg, &line) {
                Ok(body) if body.is_empty() => return,
                Ok(body) => body,
                Err(e) => {
                    let Some(id) = serde_json::from_str::<Value>(&line).ok().and_then(|m| m.get("id").cloned()) else { return };
                    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": format!("kite bridge: {e:#}")}}).to_string()
                }
            };
            let mut out = output.lock().unwrap();
            let _ = writeln!(out, "{}", resp.trim());
            let _ = out.flush();
        });
    }
    Ok(())
}

/// Minimal HTTP/1.1 POST to the local server. Returns the body ("" for 202).
fn post(cfg: &McpConfig, body: &str) -> anyhow::Result<String> {
    let mut s = TcpStream::connect(("127.0.0.1", cfg.port))?;
    write!(
        s,
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        cfg.port,
        cfg.token,
        body.len()
    )?;
    let mut r = BufReader::new(s);
    let mut status = String::new();
    r.read_line(&mut status)?;
    let mut len = 0;
    let mut stream = false;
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
            stream |= k.eq_ignore_ascii_case("content-type") && v.contains("text/event-stream");
        }
    }
    let code = status.split_whitespace().nth(1).unwrap_or("");
    if code == "202" {
        return Ok(String::new());
    }
    if code != "200" {
        bail!("HTTP {}", status.trim());
    }
    // A tool call's answer: an event stream that ends with the response (`respond_stream`).
    if stream {
        let mut all = String::new();
        r.read_to_string(&mut all)?;
        return Ok(all.lines().find_map(|l| l.strip_prefix("data: ")).unwrap_or("").to_string());
    }
    let mut buf = vec![0; len];
    r.read_exact(&mut buf)?;
    Ok(String::from_utf8(buf)?)
}
