//! kite-mcp: MCP server exposing Kite's browser tools. See INTERFACES.md.
//! JSON-RPC 2.0, protocol 2025-06-18, over stdio or Streamable HTTP (JSON responses; tool calls answer as an event stream).
use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

pub mod agents;
pub mod capabilities;
pub mod cli;
pub mod computer;
mod net;
pub use net::watch_text;
mod pages;
mod panel;
pub mod tasks;
mod tools;

pub use panel::{set_panel, Panel, SecureRequest, SecureStatus};

pub const PROTOCOL_VERSION: &str = "2025-06-18";
const MAX_REQUEST_BYTES: usize = 10 * 1024 * 1024;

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
    /// `tool` just acted on `tab`'s page for `chat` (the app pictures the step for its timeline).
    fn acted(&self, _chat: Option<&str>, _tab: TabId, _tool: &str) {}
    /// Fill the user's saved login for the tab's site into its login form (the one around ref `within`), after the
    /// Approver allowed `autofill` for `approved_url` (the tab's url then; refused if the tab left that origin).
    /// Returns what the agent is told: never the username or the password.
    fn autofill(&self, _tab: TabId, _within: Option<&str>, _approved_url: &str) -> anyhow::Result<String> {
        bail!("this browser has no saved logins")
    }
    /// Type a new random password into the fields `refs` of the tab's page and save it in the vault as `username`'s
    /// login for the tab's site (a new entry, or the saved one's password replaced), after the Approver allowed
    /// `new_password` for `approved_url`. Returns what the agent is told: never the password.
    fn new_password(&self, _tab: TabId, _refs: &[&str], _username: &str, _approved_url: &str) -> anyhow::Result<String> {
        bail!("this browser has no password vault")
    }
    /// Incoming text messages of the last `minutes` that hold a one-time code, as text for the agent.
    fn sms_codes(&self, _minutes: i64) -> anyhow::Result<String> {
        bail!("this browser cannot read text messages")
    }
    /// The saved payment cards as text for the agent: id, name, brand, last 4 digits, expiry. Never number or CVC.
    fn cards(&self) -> anyhow::Result<String> {
        bail!("this browser has no saved cards")
    }
    /// Fill saved card `card` into the checkout fields `fields` (`{number, name, expiry, exp_month, exp_year, cvc}`:
    /// refs) of the tab's page, after the Approver allowed `autofill_card` for `approved_url`. Returns what the agent
    /// is told: never the number or the CVC.
    fn autofill_card(&self, _tab: TabId, _card: i64, _fields: &Value, _approved_url: &str) -> anyhow::Result<String> {
        bail!("this browser has no saved cards")
    }
    /// Refuse a screenshot that could show a filled-in saved password (e.g. after a "show password" click).
    fn screenshot_allowed(&self, _tab: TabId) -> anyhow::Result<()> {
        Ok(())
    }
    /// `text` (a tool's output about the tab) with the saved passwords of the tab's site masked. Every page tool's
    /// output goes through it before the agent gets it.
    fn scrub(&self, _tab: TabId, text: String) -> String {
        text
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
    /// `history_search`: browsing history, plus context-awareness captures while capture is on, matching `query`
    /// at or after `since` (unix seconds), best first: {id? (captures only), kind: page|app|visit, title, url, at, snippet?}.
    fn history_search(&self, _query: &str, _since: i64) -> anyhow::Result<Vec<Value>> {
        anyhow::bail!("history is not available here")
    }
    /// `history_read`: capture `id` as {kind, url, title, at, text}. Fails while capture is off.
    fn history_read(&self, _id: i64) -> anyhow::Result<Value> {
        anyhow::bail!("context awareness is off (Settings > Memory > Awareness)")
    }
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

/// `~/Library/Application Support/Kite/mcp.json` (`$KITE_DATA_DIR/mcp.json` when that is set).
pub fn config_path() -> PathBuf {
    match std::env::var_os("KITE_DATA_DIR") {
        Some(dir) => PathBuf::from(dir).join("mcp.json"),
        None => PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Library/Application Support/Kite/mcp.json"),
    }
}

const INSTRUCTIONS: &str = "Kite browser tools. Start with `open` (or `snapshot` for the current tab). \
Snapshots list elements as `role \"name\" [ref=e12]`; pass refs to click, type, fill, select, press and hover. \
Every action returns what changed (url, title, new text, dialogs, element gone), so you don't need a new snapshot after each step. \
To sign in, use `autofill` (the user's saved login, typed in for you); never ask the user for a password. \
Use `new_password` only for an explicitly requested sign-up or reset after the user verifies the account. \
For a private field, use `secure_input` from an interactive Kite chat on a clean tab. The user chooses any Gmail code privately. Never read codes, search mail, request secrets, or submit a private field. \
Never solve a CAPTCHA or other human check yourself. Use a fresh tab without network recording for private verification. \
For private verification, account selection, CAPTCHA or when the user wants to handle a code in the tab, use `verify_in_tab`. \
That private path never reads messages or asks for a secret in chat. Never switch browser profiles yourself. \
Use `web_read` for public text; for authorized bulk reads prefer same-origin `request` over repeated clicks. \
`memory_search` searches what Kite remembers about the user (Markdown files: preferences, people, projects, sites, what was done on which day): \
search it before tasks that depend on the user's preferences, and save new lasting facts with `memory_write`. \
The `kite_*` tools look at and change Kite itself (status, providers, imports, settings); read the `kite` skill before using them. \
For big tasks, run parts in parallel with `agents_start` / `agents_wait`; share findings with `board_post` / `board_read`; \
`project_info` has the chat's project; `tabs_handoff` gives a tab you opened to the user. \
When you cannot go on without the user's decision, ask with `ask_user` (short options) and wait for the answer. \
For details only the user knows (an address, contact or company details a form needs), use `ask_form`. \
To pay by card, use `cards` / `card_add` and `autofill_card`; never ask for a card number in chat.";

thread_local! {
    /// The `?client=` of the request this thread handles (each request has its own thread).
    static CLIENT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// An MCP client's `clientInfo.name` as approval cards and chat labels show it.
fn client_label(name: &str) -> String {
    match name {
        "codex-mcp-client" => "Codex".into(),
        "claude-code" => "Claude Code".into(),
        _ => name.to_string(),
    }
}

// Kite builds chat prompts outside the MCP server. Hide the entire tab
// there while the user verifies, including its title, URL and active state.
static VERIFYING: LazyLock<Mutex<HashSet<TabId>>> = LazyLock::new(Mutex::default);

/// For non-MCP capture paths. Check before starting a capture and before
/// forwarding its result; a user may have entered verification in between.
pub fn is_verifying(tab: TabId) -> bool {
    VERIFYING.lock().unwrap().contains(&tab)
}

// The app reserves both secure tabs through the same gate as all network
// recorders and browser actions. Never try to "unrecord" an instrumented page.
static HTTP_SERVER: std::sync::OnceLock<std::sync::Weak<Server>> = std::sync::OnceLock::new();

pub struct SecureLease {
    server: Arc<Server>,
    _private: PrivateHandoff,
}

pub fn secure_lease(tab: TabId) -> anyhow::Result<SecureLease> {
    let server = HTTP_SERVER.get().and_then(std::sync::Weak::upgrade).context("browser unavailable")?;
    let private = acquire_private(tab, &server.busy, &server.recorded)?;
    Ok(SecureLease { server, _private: private })
}

fn acquire_private(tab: TabId, busy: &Mutex<HashSet<TabId>>, recorded: &Mutex<HashSet<TabId>>) -> anyhow::Result<PrivateHandoff> {
    let mut busy = busy.lock().unwrap();
    anyhow::ensure!(!busy.contains(&tab), "tab is busy");
    anyhow::ensure!(!recorded.lock().unwrap().contains(&tab), "use a fresh tab without recording or injected scripts");
    let private = PrivateHandoff::start(tab)?;
    busy.insert(tab);
    Ok(private)
}

#[test]
fn a_busy_or_instrumented_tab_cannot_be_reserved() {
    let tab = 901;
    let busy = Mutex::new(HashSet::from([tab]));
    let recorded = Mutex::default();
    assert!(acquire_private(tab, &busy, &recorded).is_err());
    assert!(!is_verifying(tab));
    busy.lock().unwrap().clear();
    recorded.lock().unwrap().insert(tab);
    assert!(acquire_private(tab, &busy, &recorded).is_err());
    assert!(!is_verifying(tab));
    assert!(busy.lock().unwrap().is_empty());
}

impl Drop for SecureLease {
    fn drop(&mut self) {
        self.server.busy.lock().unwrap().remove(&self._private.0);
    }
}

struct PrivateHandoff(TabId);

impl PrivateHandoff {
    fn start(tab: TabId) -> anyhow::Result<Self> {
        anyhow::ensure!(VERIFYING.lock().unwrap().insert(tab), "verification already in progress");
        Ok(Self(tab))
    }
}

impl Drop for PrivateHandoff {
    fn drop(&mut self) {
        VERIFYING.lock().unwrap().remove(&self.0);
    }
}

/// Call directly on the live snapshot. Copy eligible entries while the
/// handoff registry is locked; never copy private metadata then filter later.
pub fn tabs_for_prompt(snapshot: &[TabInfo], profile: &str) -> Vec<TabInfo> {
    let private = VERIFYING.lock().unwrap();
    snapshot.iter().filter(|t| t.profile == profile && !private.contains(&t.id)).cloned().collect()
}

/// Tool calls run on independent threads. Keep cursor glide, input and the
/// user's private handoff exclusive within one tab, not the whole browser.
struct TabLease<'a>(&'a Mutex<HashSet<TabId>>, TabId);

impl Drop for TabLease<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap().remove(&self.1);
    }
}

pub struct Server {
    browser: Arc<dyn Browser>,
    approver: Arc<dyn Approver>,
    memory: Arc<dyn Memory>,
    control: Arc<dyn KiteControl>,
    // One server serves parallel chats. Never share an implicit tab between
    // them; keep only recent cursors rather than retaining every chat ID.
    current: Mutex<VecDeque<(String, TabId)>>,
    busy: Mutex<HashSet<TabId>>,
    // The app assigns monotonically increasing tab IDs. Remember only IDs,
    // never URLs or capture contents. Neither clearing a log nor finishing
    // an arbitrary eval proves that page hooks are no longer installed.
    recorded: Mutex<HashSet<TabId>>,
    agent: Mutex<String>,
}

impl Server {
    pub fn new(browser: Arc<dyn Browser>, approver: Arc<dyn Approver>, memory: Arc<dyn Memory>, control: Arc<dyn KiteControl>) -> Server {
        Server { browser, approver, memory, control, current: Mutex::default(), busy: Mutex::default(), recorded: Mutex::default(), agent: Mutex::new("agent".into()) }
    }

    /// Handle one JSON-RPC message from an agent of `chat`. Returns the response, or None for
    /// notifications and responses.
    pub fn handle(&self, msg: &Value, chat: Option<&str>) -> Option<Value> {
        if msg.get("method").is_none() && (msg.get("result").is_some() || msg.get("error").is_some()) {
            return None;
        }
        if msg["jsonrpc"] != "2.0" || !msg["method"].is_string()
            || msg.get("id").is_some_and(|id| !id.is_null() && !id.is_string() && !id.is_number()) {
            return Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32600, "message": "invalid request"}}));
        }
        let method = msg["method"].as_str()?;
        let id = msg.get("id")?.clone();
        let params = &msg["params"];
        let result = match method {
            _ if msg.get("params").is_some_and(|p| !p.is_object()) => Err((-32602, "params must be an object".to_string())),
            "initialize" => {
                if let Some(name) = params["clientInfo"]["name"].as_str() {
                    *self.agent.lock().unwrap() = client_label(name);
                }
                Ok(json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "kite", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS,
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => {
                // Starting chats from outside is for agents outside Kite; a chat's own agent has `agents_start`.
                let tasks = if chat.is_none() { tasks::list() } else { Vec::new() };
                // Driving other apps is for Kite's own chats, whose Stop and cards are in Kite.
                let computer = if chat.is_some() { computer::list() } else { Vec::new() };
                let all = [tools::list().as_array().unwrap().clone(), net::list(), tasks, computer].concat();
                Ok(json!({"tools": capabilities::filter(all)}))
            }
            "tools/call" if params.get("arguments").is_some_and(|a| !a.is_object()) => Err((-32602, "arguments must be an object".to_string())),
            "tools/call" => match params["name"].as_str() {
                None => Err((-32602, "missing tool name".to_string())),
                Some(name) if capabilities::hidden(name) => {
                    Ok(json!({"content": [{"type": "text", "text": format!("error: {name} is off in Kite's Settings › Capabilities")}], "isError": true}))
                }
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

    /// `handle_text` for a caller that named itself on the url (`?client=`, the `kite mcp` bridge and the CLI).
    fn handle_from(&self, body: &str, chat: Option<&str>, client: Option<&str>) -> Option<Value> {
        CLIENT.with(|c| *c.borrow_mut() = client.map(client_label));
        self.handle_text(body, chat)
    }

    /// The calling agent's name, for approval cards: this call's `?client=`, else the last `initialize`.
    pub(crate) fn agent(&self) -> String {
        CLIENT.with(|c| c.borrow().clone()).unwrap_or_else(|| self.agent.lock().unwrap().clone())
    }

    fn lease(&self, tab: TabId) -> anyhow::Result<TabLease<'_>> {
        anyhow::ensure!(self.busy.lock().unwrap().insert(tab), "tab is busy; let the current step finish before acting");
        Ok(TabLease(&self.busy, tab))
    }

    fn scope(chat: Option<&str>) -> String {
        match chat {
            Some(id) => format!("chat:{id}"),
            None => CLIENT.with(|c| format!("external:{}", c.borrow().as_deref().unwrap_or(""))),
        }
    }

    fn current_tab(&self, chat: Option<&str>) -> Option<TabId> {
        let key = Self::scope(chat);
        self.current.lock().unwrap().iter().find(|(k, _)| *k == key).map(|(_, id)| *id)
    }

    fn set_current(&self, chat: Option<&str>, tab: TabId) {
        let key = Self::scope(chat);
        let mut cursors = self.current.lock().unwrap();
        cursors.retain(|(k, _)| *k != key);
        cursors.push_front((key, tab));
        cursors.truncate(256);
    }
}

pub fn serve_stdio(b: Arc<dyn Browser>, ap: Arc<dyn Approver>, mem: Arc<dyn Memory>, kite: Arc<dyn KiteControl>) -> anyhow::Result<()> {
    serve_io(Arc::new(Server::new(b, ap, mem, kite)), std::io::stdin().lock(), std::io::stdout())
}

/// Newline-delimited JSON-RPC. Each request runs on its own thread, so a pending
/// approval does not block other calls.
pub fn serve_io(server: Arc<Server>, mut input: impl BufRead, output: impl Write + Send + 'static) -> anyhow::Result<()> {
    let output = Arc::new(Mutex::new(output));
    while let Some(line) = read_message(&mut input)? {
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

fn read_message(input: &mut impl BufRead) -> anyhow::Result<Option<String>> {
    let mut line = String::new();
    if input.take(MAX_REQUEST_BYTES as u64 + 1).read_line(&mut line)? == 0 {
        return Ok(None);
    }
    anyhow::ensure!(line.len() <= MAX_REQUEST_BYTES, "MCP request is too large");
    Ok(Some(line))
}

// The bearer in mcp.json identifies an outside client. A query parameter
// alone must never turn it into a trusted in-app chat. Mint separate random
// capabilities in-process, never on an HTTP request.
static CHAT_TOKENS: LazyLock<Mutex<std::collections::HashMap<String, String>>> = LazyLock::new(Mutex::default);

pub fn chat_token(chat: i64) -> std::io::Result<String> {
    let mut tokens = CHAT_TOKENS.lock().unwrap();
    let key = chat.to_string();
    if let Some(token) = tokens.get(&key) {
        return Ok(token.clone());
    }
    let mut bytes = [0; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    tokens.insert(key, token.clone());
    Ok(token)
}

/// Streamable HTTP on an already bound listener: POST /mcp with `Authorization: Bearer <token>`, JSON
/// responses. `/mcp?chat=<id>` tells the Approver which chat the agent works for; `/mcp?client=<name>`
/// names an outside caller (the bridge passes its client's name, the CLI says "CLI").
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
    let _ = HTTP_SERVER.set(Arc::downgrade(&server));
    let auth = format!("Bearer {token}");
    for mut req in http.incoming_requests() {
        let (server, auth) = (server.clone(), auth.clone());
        std::thread::spawn(move || {
            let (path, query) = req.url().split_once('?').unwrap_or((req.url(), ""));
            let param = |key: &str| query.split('&').find_map(|kv| kv.strip_prefix(key)).map(str::to_string);
            let (chat, client) = (param("chat="), param("client="));
            let authorized = req.headers().iter().any(|h| {
                if !h.field.equiv("Authorization") {
                    return false;
                }
                match &chat {
                    None => h.value.as_str() == auth,
                    Some(id) => client.is_none() && CHAT_TOKENS.lock().unwrap().get(id)
                        .is_some_and(|t| h.value.as_str().strip_prefix("Bearer ") == Some(t.as_str())),
                }
            });
            let status = if path != "/mcp" {
                404
            } else if !authorized {
                401
            } else if *req.method() != tiny_http::Method::Post {
                405
            } else {
                let mut body = String::new();
                if req.as_reader().take(MAX_REQUEST_BYTES as u64 + 1).read_to_string(&mut body).is_err() {
                    400
                } else if body.len() > MAX_REQUEST_BYTES {
                    413
                } else if body.contains("\"tools/call\"") {
                    respond_stream(req, move || server.handle_from(&body, chat.as_deref(), client.as_deref()));
                    return;
                } else if let Some(resp) = server.handle_from(&body, chat.as_deref(), client.as_deref()) {
                    let header = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
                    let _ = req.respond(tiny_http::Response::from_string(resp.to_string()).with_header(header).with_chunked_threshold(usize::MAX));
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

/// What `kite mcp --memory` exposes: reading the user's memory and history, nothing else.
const MEMORY_TOOLS: &[&str] = &["memory_search", "kite_history_search"];

/// `kite mcp`: relay stdio to a running Kite's HTTP server (port + token from `config`).
/// `memory`: only [`MEMORY_TOOLS`] are listed and callable.
pub fn bridge(config: &Path, memory: bool) -> anyhow::Result<()> {
    bridge_io(config, memory, std::io::stdin().lock(), std::io::stdout())
}

pub fn bridge_io(config: &Path, memory: bool, mut input: impl BufRead, output: impl Write + Send + 'static) -> anyhow::Result<()> {
    let text = std::fs::read_to_string(config).with_context(|| format!("is Kite running? cannot read {}", config.display()))?;
    let cfg: Arc<McpConfig> = Arc::new(serde_json::from_str(&text)?);
    let output = Arc::new(Mutex::new(output));
    // The client's name from its `initialize`, sent with every later call: Kite's cards and chat labels name it.
    let mut query = String::new();
    while let Some(line) = read_message(&mut input)? {
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
        if let Some(name) = msg["params"]["clientInfo"]["name"].as_str() {
            let mut name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
            // "CLI" is the kite command, the one client that may ask for Full Access.
            if name == "CLI" {
                name = "CLI-bridge".into();
            }
            query = format!("?client={name}");
        }
        let (cfg, output, query) = (cfg.clone(), output.clone(), query.clone());
        std::thread::spawn(move || {
            let error = |message: String| json!({"jsonrpc": "2.0", "id": msg["id"], "error": {"code": -32603, "message": message}}).to_string();
            let blocked = memory && msg["method"] == "tools/call" && !MEMORY_TOOLS.iter().any(|t| msg["params"]["name"] == *t);
            let resp = if blocked {
                error("kite mcp --memory only has memory_search and kite_history_search".into())
            } else {
                match post(&cfg, &query, &line) {
                    Ok(body) if body.is_empty() => return,
                    Ok(body) if memory => memory_only(&body),
                    Ok(body) => body,
                    Err(_) if msg.get("id").is_none() => return,
                    Err(e) => error(format!("kite bridge: {e:#}")),
                }
            };
            let mut out = output.lock().unwrap();
            let _ = writeln!(out, "{}", resp.trim());
            let _ = out.flush();
        });
    }
    Ok(())
}

/// A response as `kite mcp --memory` passes it on: `tools/list` keeps [`MEMORY_TOOLS`], `initialize` says what is here.
fn memory_only(body: &str) -> String {
    let Ok(mut resp) = serde_json::from_str::<Value>(body) else { return body.to_string() };
    if let Some(tools) = resp["result"]["tools"].as_array_mut() {
        tools.retain(|t| MEMORY_TOOLS.iter().any(|m| t["name"] == *m));
    }
    if resp["result"]["instructions"].is_string() {
        resp["result"]["instructions"] = json!("Read-only: `memory_search` holds what the user told Kite to remember; `kite_history_search` searches their browsing history.");
    }
    resp.to_string()
}

/// Minimal HTTP/1.1 POST to the local server (`query`: "" or "?client=<name>"). Returns the body ("" for 202).
pub(crate) fn post(cfg: &McpConfig, query: &str, body: &str) -> anyhow::Result<String> {
    let mut s = TcpStream::connect(("127.0.0.1", cfg.port))?;
    write!(
        s,
        "POST /mcp{query} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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
