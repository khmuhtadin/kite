//! Chats with the agents installed on this Mac (kite-agents): the open chat
//! (`kite.chat`), the chat list, agents, providers and settings keys, and the
//! actions of ui/host/contract.luau's "Agent, chat, approvals, settings".
//!
//! The chat model lives on the main thread. A turn runs on a worker thread
//! that owns the agent session while it runs; its events come back to the
//! main thread (main_thread::run) and are published whole.
use crate::{approvals, external, library, main_thread, mcp_host, orchestra, projects, providers, store_glue, tabs};
use kite_agents::{AgentKind, Event, Installed, Session, SessionConfig};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};
use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use zgx_script::{ScriptHost, Value};

type SharedSession = Arc<Mutex<Box<dyn Session>>>;

/// contract.luau `Message`.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Msg {
    #[serde(default)]
    id: u64,
    role: String,
    text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    streaming: Option<bool>,
}

struct Chat {
    id: i64,
    title: String,
    agent: String,
    cwd: PathBuf,
    /// "idle" | "working" | "error" ("waiting" is derived from pending approvals).
    status: &'static str,
    messages: Vec<Msg>,
    /// Messages already in kite.db.
    saved: usize,
    /// Tool call id -> index of its message.
    calls: HashMap<String, usize>,
    session: Option<SharedSession>,
    stopper: Option<Box<dyn Fn() + Send>>,
    /// When the last turn ended while the agent process lives (idle agents are stopped, see `reap_idle`).
    idle: Option<Instant>,
    /// The person pressed stop: what the killed agent still sends (text, its exit error) is dropped.
    stopped: bool,
}

struct State {
    host: ScriptHost,
    chat: Option<Chat>,
    agents: Vec<Installed>,
    panel: bool,
    /// Picked before any chat was open: the next new chat's folder.
    next_cwd: Option<PathBuf>,
    next_msg: u64,
    /// What `codex app-server` lists (model/list), default first.
    codex_models: Vec<String>,
    /// Chat id -> the model picked for it (none: the agent's default). Kept while Kite runs.
    chat_models: HashMap<i64, String>,
    /// Chat id -> the agent's session/thread id, to resume after its process stopped. Kept while Kite runs.
    resumes: HashMap<i64, String>,
    notices: u64,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.borrow_mut().as_mut().map(f))
}

pub const ACTIONS: &[&str] = &[
    "toggle_panel",
    "new_chat",
    "open_chat",
    "send_message",
    "stop_agent",
    "answer_approval",
    "pick_folder",
    "save_provider",
    "remove_provider",
    "set_write_in_project",
    "set_permission_mode",
    "set_model",
    "import_browser",
    "suggest",
    "connect_external",
    "disconnect_external",
];

pub fn install(host: &ScriptHost) {
    STATE.with(|s| {
        *s.borrow_mut() =
            Some(State {
                host: host.clone(),
                chat: None,
                agents: Vec::new(),
                panel: false,
                next_cwd: None,
                next_msg: 1,
                codex_models: Vec::new(),
                chat_models: HashMap::new(),
                resumes: HashMap::new(),
                notices: 0,
            })
    });
    for name in ACTIONS {
        host.action(*name, move |arg| invoke(name, &arg));
    }
    orchestra::install();
    let port = mcp_host::start();
    host.shared("kite.mcp", Value::from_json(&json!({"port": port, "running": true}).to_string()).unwrap());
    publish();
    publish_chats();
    publish_settings();
    projects::install(host);
    library::install_skills();
    library::publish_browsers();
    external::publish();
    set_shared("kite.suggestions", json!([]));
    std::thread::spawn(|| {
        let found = kite_agents::detect();
        let codex = found.iter().any(|i| i.kind == AgentKind::Codex);
        orchestra::set_installed(found.clone());
        main_thread::run(move || {
            with(|st| st.agents = found);
            publish_settings();
        });
        if codex {
            let models = kite_agents::codex_models().unwrap_or_else(|e| {
                eprintln!("kite: codex models: {e:#}");
                Vec::new()
            });
            main_thread::run(move || {
                with(|st| st.codex_models = models);
                publish_settings();
            });
        }
    });
    let limit = idle_limit();
    std::thread::spawn(move || loop {
        std::thread::sleep((limit / 10).max(Duration::from_secs(1)));
        main_thread::run(reap_idle);
    });
}

/// Agents idle this long are stopped (5 minutes; `KITE_AGENT_IDLE_SECS` to try it quicker).
pub(crate) fn idle_limit() -> Duration {
    let secs = std::env::var("KITE_AGENT_IDLE_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(300);
    Duration::from_secs(secs)
}

/// Stop the open chat's agent process when it has been idle too long. The
/// next message starts a new one that resumes the conversation.
fn reap_idle() {
    let limit = idle_limit();
    with(|st| {
        let Some(c) = st.chat.as_mut() else { return };
        if c.session.is_some() && c.status != "working" && c.idle.is_some_and(|t| t.elapsed() >= limit) {
            eprintln!("kite: chat {}: agent idle for {}s, stopping it", c.id, limit.as_secs());
            c.stop_session();
            c.idle = None;
        }
    });
}

/// Run an action by name (also the debug driver's `invoke`).
pub fn invoke(name: &str, arg: &Value) {
    let arg: Json = serde_json::from_str(&arg.to_json()).unwrap_or(Json::Null);
    let s = |v: &Json| v.as_str().map(String::from);
    match name {
        "toggle_panel" => {
            with(|st| st.panel = !st.panel);
            publish();
        }
        "new_chat" => new_chat(s(&arg["agent"]).unwrap_or("claude-code".into()), s(&arg["cwd"]).map(PathBuf::from)),
        "open_chat" => {
            if let Some(id) = arg.as_i64() {
                open_chat(id);
            }
        }
        "send_message" => {
            if let Some(text) = s(&arg).filter(|t| !t.trim().is_empty()) {
                send_message(text);
            }
        }
        "stop_agent" => {
            if let Some(Some(id)) = with(|st| st.chat.as_ref().map(|c| c.id)) {
                orchestra::stop_children(id);
            }
            stop_agent();
        }
        "answer_approval" => {
            if let Some(id) = s(&arg["id"]) {
                approvals::answer(&id, arg["allow"].as_bool().unwrap_or(false), arg["remember"].as_str());
                publish();
            }
        }
        // A modal panel: outside the Luau call that asked for it, and from a
        // zgx frame, not a main-queue job (the main queue would wait out the
        // modal, and with it CEF's pump and the debug driver).
        "pick_folder" => zgx::native_view::post(|| {
            if let Some(dir) = choose_folder() {
                set_folder(dir);
            }
        }),
        "save_provider" => {
            if let (Some(name), Some(base_url), Some(model)) = (s(&arg["name"]), s(&arg["base_url"]), s(&arg["model"])) {
                providers::save(providers::Provider { name, base_url, model }, arg["api_key"].as_str());
                publish_settings();
            }
        }
        "remove_provider" => {
            if let Some(name) = s(&arg) {
                providers::remove(&name);
                publish_settings();
            }
        }
        "set_write_in_project" => {
            if let Some(v) = s(&arg) {
                approvals::set_write_in_project(&v);
                publish_settings();
            }
        }
        "set_permission_mode" => {
            if let Some(v) = s(&arg) {
                approvals::set_permission_mode(&v);
                publish_settings();
                publish();
            }
        }
        "set_model" => set_model(s(&arg)),
        "import_browser" => {
            if let Some(from) = s(&arg["from"]) {
                library::import(from);
            }
        }
        "suggest" => library::suggest(arg.as_str().unwrap_or("")),
        "connect_external" | "disconnect_external" => {
            if let Some(agent) = s(&arg["agent"]) {
                external::set(agent, name == "connect_external");
            }
        }
        _ if projects::invoke(name, &arg) => {}
        _ => eprintln!("kite: unknown action {name}"),
    }
}

fn default_cwd() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap()).join("Kite")
}

fn new_chat(agent: String, cwd: Option<PathBuf>) {
    stop_agent();
    let cwd = cwd.or_else(|| with(|st| st.next_cwd.take()).flatten()).or_else(projects::default_cwd).unwrap_or_else(default_cwd);
    let _ = std::fs::create_dir_all(&cwd);
    let Some(id) = store_glue::with(|s| s.create_chat("New chat", &agent, &cwd.to_string_lossy())) else { return };
    projects::attach_new_chat(id);
    with(|st| {
        st.chat = Some(Chat::new(id, "New chat".into(), agent, cwd));
        st.panel = true;
    });
    publish();
    publish_chats();
}

fn open_chat(id: i64) {
    stop_agent();
    with(|st| st.panel = true);
    load_chat(id);
}

/// A chat run elsewhere (a subagent) saved new messages: show them when it is the open chat.
pub fn refresh(id: i64) {
    if with(|st| st.chat.as_ref().is_some_and(|c| c.id == id && c.session.is_none())) == Some(true) {
        load_chat(id);
    }
}

fn load_chat(id: i64) {
    let Some((row, rows)) = store_glue::with(|s| Ok((s.chat(id)?, s.messages(id)?))) else { return };
    with(|st| {
        let mut chat = Chat::new(row.id, row.title, row.agent, PathBuf::from(row.cwd));
        for r in rows {
            let mut m: Msg = serde_json::from_value(r.json).unwrap_or_default();
            m.id = st.next_msg;
            m.streaming = None;
            st.next_msg += 1;
            chat.messages.push(m);
        }
        chat.saved = chat.messages.len();
        st.chat = Some(chat);
    });
    publish();
}

impl Chat {
    fn new(id: i64, title: String, agent: String, cwd: PathBuf) -> Chat {
        Chat {
            id,
            title,
            agent,
            cwd,
            status: "idle",
            messages: Vec::new(),
            saved: 0,
            calls: HashMap::new(),
            session: None,
            stopper: None,
            idle: None,
            stopped: false,
        }
    }

    fn push(&mut self, next_msg: &mut u64, m: Msg) -> usize {
        self.end_stream();
        self.messages.push(Msg { id: *next_msg, ..m });
        *next_msg += 1;
        self.messages.len() - 1
    }

    fn end_stream(&mut self) {
        if let Some(last) = self.messages.last_mut() {
            last.streaming = None;
        }
    }

    /// Write the messages kite.db doesn't have yet.
    fn persist(&mut self) {
        for m in &self.messages[self.saved..] {
            store_glue::with(|s| s.add_message(self.id, &m.role, &serde_json::to_value(m)?));
        }
        self.saved = self.messages.len();
    }

    /// End the agent process (a new one starts with the next message).
    fn stop_session(&mut self) {
        if let Some(stop) = self.stopper.take() {
            stop();
        }
        self.session = None;
    }
}

fn set_folder(dir: PathBuf) {
    with(|st| match st.chat.as_mut() {
        Some(c) => {
            c.stop_session();
            // Sessions belong to their folder: the next agent starts fresh with the transcript.
            st.resumes.remove(&c.id);
            c.cwd = dir;
            store_glue::with(|s| s.update_chat(c.id, &c.title, &c.cwd.to_string_lossy()));
        }
        None => st.next_cwd = Some(dir),
    });
    publish();
}

/// The open chat's model (None: the agent's default). The agent restarts with it at the next message.
fn set_model(model: Option<String>) {
    with(|st| {
        let Some(c) = st.chat.as_mut() else { return };
        if c.status == "working" {
            eprintln!("kite: the agent is still working");
            return;
        }
        c.stop_session();
        match model.filter(|m| !m.is_empty()) {
            Some(m) => st.chat_models.insert(c.id, m),
            None => st.chat_models.remove(&c.id),
        };
    });
    publish();
}

fn stop_agent() {
    approvals::deny_all();
    with(|st| {
        if let Some(c) = st.chat.as_mut() {
            c.stopped = true;
            c.stop_session();
            c.end_stream();
            if c.status == "working" {
                c.status = "idle";
            }
            c.persist();
        }
    });
    publish();
}

/// Called at quit: no agent outlives Kite.
pub fn shutdown() {
    stop_agent();
    mcp_host::stop();
}

fn send_message(prompt: String) {
    if with(|st| st.chat.is_none()) == Some(true) {
        new_chat("claude-code".into(), None);
    }
    let turn = with(|st| {
        let agents = st.agents.clone();
        let c = st.chat.as_mut()?;
        if c.status == "working" {
            eprintln!("kite: the agent is still working");
            return None;
        }
        let earlier = c.messages.clone();
        c.push(&mut st.next_msg, Msg { role: "user".into(), text: prompt.clone(), ..Default::default() });
        if c.title == "New chat" {
            c.title = clip(prompt.lines().next().unwrap_or(""), 60);
            store_glue::with(|s| s.update_chat(c.id, &c.title, &c.cwd.to_string_lossy()));
        }
        c.persist();
        let (kind, api_key) = match agent_kind(&c.agent, &agents) {
            Ok(k) => k,
            Err(e) => {
                c.push(&mut st.next_msg, Msg { role: "error".into(), text: format!("{e:#}"), ..Default::default() });
                c.status = "error";
                return None;
            }
        };
        c.status = "working";
        c.idle = None;
        c.stopped = false;
        let (mcp_url, mcp_token) = mcp_host::endpoint();
        // The chat id in the url: kite-mcp's approvals use this chat's folder as the project.
        let mcp_url = format!("{mcp_url}?chat={}", c.id);
        // A new agent process: resume the conversation where the agent can, else tell it what was said.
        let fresh = c.session.is_none();
        let resume = st.resumes.get(&c.id).cloned().filter(|_| fresh);
        let mut preface = String::new();
        if fresh {
            preface.push_str(PREAMBLE);
        }
        if fresh && kind != AgentKind::ClaudeCode {
            preface.push_str(&library::skills_index());
        }
        if fresh && resume.is_none() {
            preface.push_str(&transcript(&earlier));
        }
        let cfg = SessionConfig {
            cwd: c.cwd.clone(),
            mcp_url,
            mcp_token,
            model: st.chat_models.get(&c.id).cloned(),
            api_key,
            resume,
            plugin_dir: Some(library::plugin_dir()),
            session_dir: crate::data_dir().join("sessions").join(c.id.to_string()),
            full_access: approvals::permission_mode() == "full",
        };
        Some((c.id, c.session.clone(), kind, cfg, preface))
    })
    .flatten();
    publish();
    publish_chats();
    if let Some((chat, session, kind, cfg, preface)) = turn {
        let prompt = format!("{}{}{preface}{prompt}", context(), projects::context(chat));
        std::thread::spawn(move || run_turn(chat, session, kind, cfg, prompt));
    }
}

/// One turn on a worker thread. Approvals block here, never on the main thread.
fn run_turn(chat: i64, session: Option<SharedSession>, kind: AgentKind, cfg: SessionConfig, prompt: String) {
    let session = match session {
        Some(s) => s,
        None => match kite_agents::start(&kind, cfg) {
            Ok(s) => {
                let stopper = s.stopper();
                let s = Arc::new(Mutex::new(s));
                let attached = s.clone();
                main_thread::run(move || attach(chat, attached, stopper));
                s
            }
            Err(e) => {
                deliver(chat, Some(Event::Error(format!("{e:#}"))));
                deliver(chat, None);
                return;
            }
        },
    };
    let mut s = session.lock().unwrap();
    if let Err(e) = s.send(&prompt) {
        deliver(chat, Some(Event::Error(format!("{e:#}"))));
        deliver(chat, None);
        return;
    }
    loop {
        match s.next_event() {
            Some(Event::Permission { id, action }) => {
                let allow = approvals::check(action);
                if let Err(e) = s.respond(&id, allow) {
                    eprintln!("kite: respond {id}: {e:#}");
                }
            }
            Some(e) => {
                let done = matches!(e, Event::Done { .. });
                if done {
                    let id = s.resume_id();
                    main_thread::run(move || {
                        with(|st| id.map(|id| st.resumes.insert(chat, id)));
                    });
                }
                deliver(chat, Some(e));
                if done {
                    return;
                }
            }
            None => {
                deliver(chat, None);
                return;
            }
        }
    }
}

fn attach(chat: i64, session: SharedSession, stopper: Box<dyn Fn() + Send>) {
    with(|st| match st.chat.as_mut().filter(|c| c.id == chat) {
        Some(c) => {
            c.session = Some(session);
            c.stopper = Some(stopper);
        }
        // The chat was closed while the agent started.
        None => stopper(),
    });
}

/// An agent event (None: the session ended) into the open chat.
fn deliver(chat: i64, event: Option<Event>) {
    main_thread::run(move || {
        with(|st| {
            let Some(c) = st.chat.as_mut().filter(|c| c.id == chat) else { return };
            if c.stopped && event.is_some() {
                return;
            }
            let next = &mut st.next_msg;
            match event {
                Some(Event::Text(t)) => match c.messages.last_mut() {
                    Some(m) if m.role == "assistant" && m.streaming == Some(true) => m.text.push_str(&t),
                    _ => {
                        c.push(next, Msg { role: "assistant".into(), text: t, streaming: Some(true), ..Default::default() });
                    }
                },
                Some(Event::Thinking(_)) | Some(Event::Permission { .. }) => {}
                Some(Event::ToolCall { id, name, input }) => {
                    let text = summary(&name, &input);
                    let detail = serde_json::to_string_pretty(&input).unwrap_or_default();
                    let i = c.push(next, Msg { role: "tool".into(), text, tool: Some(name), detail: Some(detail), ..Default::default() });
                    c.calls.insert(id, i);
                }
                Some(Event::ToolResult { id, output, is_error }) => {
                    if let Some(m) = c.calls.get(&id).and_then(|&i| c.messages.get_mut(i)) {
                        let detail = m.detail.get_or_insert_default();
                        detail.push_str(if is_error { "\n\nError:\n" } else { "\n\nResult:\n" });
                        detail.push_str(&clip(&output, 4000));
                        if is_error {
                            m.text.push_str(" (failed)");
                        }
                    }
                }
                Some(Event::Error(e)) => {
                    c.push(next, Msg { role: "error".into(), text: e, ..Default::default() });
                    c.status = "error";
                }
                Some(Event::Done { .. }) => {
                    orchestra::chat_done(chat);
                    c.idle = Some(Instant::now());
                    c.end_stream();
                    if c.status == "working" {
                        c.status = "idle";
                    }
                    c.persist();
                }
                None => {
                    c.session = None;
                    c.stopper = None;
                    c.end_stream();
                    if c.status == "working" {
                        c.status = "idle";
                    }
                    c.persist();
                }
            }
        });
        publish();
    });
}

/// Before the first prompt of every agent process.
pub(crate) const PREAMBLE: &str = "You are running inside Kite, an AI web browser on the user's Mac; the user answers your approvals in Kite.\n\
To look at or change Kite itself (providers, imports from other browsers, settings, status) use the `kite_*` tools and read the `kite` skill first.\n\
Never ask the user to paste API keys or passwords in chat: they go in Kite's Settings.\n\n";

/// The browser as the agent should know it, put before each prompt.
pub(crate) fn context() -> String {
    let tabs = tabs::SNAPSHOT.lock().unwrap().clone();
    let mut s = String::from(
        "<kite_context>\nYou run inside Kite, a web browser. For web pages use the `kite` MCP browser tools \
         (open, snapshot, text, click, ...).\n",
    );
    if let Some(t) = tabs.iter().find(|t| t.active) {
        s.push_str(&format!("Active tab: {} {} (tab {})\n", t.title, t.url, t.id));
    }
    s.push_str("Open tabs:\n");
    for t in &tabs {
        s.push_str(&format!("- tab {}: {} {}\n", t.id, t.title, t.url));
    }
    s.push_str("</kite_context>\n\n");
    s
}

/// What was said before, for an agent that starts without the conversation (no resume).
fn transcript(messages: &[Msg]) -> String {
    let said: Vec<&Msg> = messages.iter().filter(|m| m.role == "user" || m.role == "assistant").collect();
    if said.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = said[said.len().saturating_sub(20)..].iter().map(|m| format!("{}: {}", m.role, clip(&m.text, 600))).collect();
    format!("<earlier_conversation>\nThis chat continues an earlier conversation. What was said:\n{}\n</earlier_conversation>\n\n", lines.join("\n"))
}

pub(crate) fn agent_kind(agent: &str, agents: &[Installed]) -> anyhow::Result<(AgentKind, Option<String>)> {
    if let Some(name) = agent.strip_prefix("openai:") {
        let p = providers::load().into_iter().find(|p| p.name == name);
        let p = p.ok_or_else(|| anyhow::anyhow!("no provider named {name}"))?;
        return Ok((AgentKind::OpenAi { base_url: p.base_url, model: p.model }, providers::key(name)));
    }
    let kind = agents.iter().map(|i| &i.kind).find(|k| agent_id(k) == agent);
    match kind {
        Some(k) => Ok((k.clone(), None)),
        None => anyhow::bail!("{agent} is not installed (or still being detected)"),
    }
}

pub(crate) fn agent_id(kind: &AgentKind) -> String {
    match kind {
        AgentKind::ClaudeCode => "claude-code".into(),
        AgentKind::Codex => "codex".into(),
        AgentKind::Acp { name, .. } => format!("acp:{name}"),
        AgentKind::OpenAi { .. } => String::new(),
    }
}

/// One line for a tool row: the command, path or URL it acts on.
pub(crate) fn summary(name: &str, input: &Json) -> String {
    let value = ["command", "file_path", "path", "url", "pattern", "query", "expression", "ref", "skill", "text"]
        .iter()
        .find_map(|k| input[*k].as_str())
        .or(input["changes"][0]["path"].as_str());
    match value {
        Some(v) => clip(v.lines().next().unwrap_or(""), 120),
        None => name.to_string(),
    }
}

pub(crate) fn clip(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

// --- Publishing (contract.luau keys) ---

fn set(host: &ScriptHost, key: &str, value: Json) {
    host.shared(key, Value::Nil).set(Value::from_json(&value.to_string()).unwrap_or(Value::Nil));
}

/// Publish a shared key (contract.luau).
pub fn set_shared(key: &str, value: Json) {
    with(|st| set(&st.host, key, value));
}

/// A shared key's value (main thread), e.g. `kite.agents`; null when unset.
pub fn get_shared(key: &str) -> Json {
    with(|st| serde_json::from_str(&st.host.shared(key, Value::Nil).signal().get().to_json()).unwrap_or(Json::Null)).unwrap_or(Json::Null)
}

/// `kite.notice`: a toast. `value`: { text, kind }; each gets a new id.
pub fn notice(mut value: Json) {
    with(|st| {
        st.notices += 1;
        value["id"] = json!(st.notices);
        set(&st.host, "kite.notice", value);
    });
}

/// `kite.chat` and `kite.panel`. An approval opens the panel; with no chat
/// open (an outside agent through `kite mcp`) it shows on its own.
pub fn publish() {
    let pending = approvals::pending();
    with(|st| {
        if pending.is_some() {
            st.panel = true;
        }
        let chat = match &st.chat {
            Some(c) => {
                let row = store_glue::with(|s| s.chat(c.id));
                json!({
                    "id": c.id,
                    "title": c.title,
                    "agent": c.agent,
                    "cwd": c.cwd.to_string_lossy(),
                    "model": st.chat_models.get(&c.id),
                    "status": if pending.is_some() { "waiting" } else { orchestra::status(c.id).unwrap_or(c.status) },
                    "messages": c.messages,
                    "pending": pending,
                    "project": row.as_ref().and_then(|r| r.project_id),
                    "parent": row.as_ref().and_then(|r| r.parent_id),
                    "children": orchestra::children(c.id),
                })
            }
            None if pending.is_some() => json!({
                "id": 0, "title": "Approval", "agent": "external", "cwd": "", "status": "waiting",
                "messages": [], "pending": pending,
            }),
            None => Json::Null,
        };
        set(&st.host, "kite.chat", chat);
        set(&st.host, "kite.panel", json!(st.panel));
    });
}

/// `kite.chats`, newest first.
pub(crate) fn publish_chats() {
    let list = store_glue::with(|s| s.list_chats()).unwrap_or_default();
    let list: Vec<Json> = list
        .iter()
        .map(|c| json!({"id": c.id, "title": c.title, "agent": c.agent, "updated": c.created_at, "project": c.project_id, "parent": c.parent_id}))
        .collect();
    with(|st| set(&st.host, "kite.chats", Json::Array(list)));
}

/// `kite.agents`, `kite.providers`, `kite.write_in_project`, `kite.permission_mode`.
pub fn publish_settings() {
    let providers = providers::load();
    with(|st| {
        let mut agents: Vec<Json> = st
            .agents
            .iter()
            .map(|i| {
                let (name, kind) = match &i.kind {
                    AgentKind::ClaudeCode => ("Claude Code".to_string(), "claude"),
                    AgentKind::Codex => ("Codex".to_string(), "codex"),
                    AgentKind::Acp { name, .. } => (name.clone(), "acp"),
                    AgentKind::OpenAi { .. } => (String::new(), "openai"),
                };
                let models = match &i.kind {
                    AgentKind::ClaudeCode => vec!["opus".to_string(), "sonnet".into(), "haiku".into()],
                    AgentKind::Codex => st.codex_models.clone(),
                    _ => Vec::new(),
                };
                json!({"id": agent_id(&i.kind), "name": name, "version": i.version, "signed_in": i.signed_in, "kind": kind, "models": models})
            })
            .collect();
        agents.extend(providers.iter().map(|p| {
            json!({"id": format!("openai:{}", p.name), "name": p.name, "version": p.model, "kind": "openai", "models": [p.model]})
        }));
        set(&st.host, "kite.agents", Json::Array(agents));
        let list: Vec<Json> = providers
            .iter()
            .map(|p| json!({"name": p.name, "base_url": p.base_url, "model": p.model, "has_key": providers::key(&p.name).is_some()}))
            .collect();
        set(&st.host, "kite.providers", Json::Array(list));
        set(&st.host, "kite.write_in_project", json!(approvals::write_in_project()));
        set(&st.host, "kite.permission_mode", json!(approvals::permission_mode()));
    });
}

/// NSOpenPanel for a folder (main thread).
fn choose_folder() -> Option<PathBuf> {
    use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
    let mtm = objc2::MainThreadMarker::new().unwrap();
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setCanCreateDirectories(true);
    panel.setAllowsMultipleSelection(false);
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    let path = panel.URL()?.path()?;
    Some(PathBuf::from(path.to_string()))
}
