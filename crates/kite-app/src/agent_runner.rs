//! Chats with the agents installed on this Mac (kite-agents): the open chat
//! (`kite.chat`), the chat list, agents, providers and settings keys, and the
//! actions of ui/host/contract.luau's "Agent, chat, approvals, settings".
//!
//! The chat model lives on the main thread. A turn runs on a worker thread
//! that owns the agent session while it runs; its events come back to the
//! main thread (main_thread::run) and are published whole.
use crate::{agentux, ai, approvals, library, main_thread, mcp_host, mcp_servers, providers, rich, steer, store_glue, tabs};
use kite_agents::{AgentKind, Event, Installed, SessionConfig};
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

/// Sends prompts to the running agent process (steer.rs).
type SharedSender = Arc<Mutex<kite_agents::Sender>>;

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
    /// A user message sent while the agent worked: it steered the running turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    steer: Option<bool>,
    /// Rich answer blocks `{kind, data}` (the `show` tool).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    blocks: Option<Vec<Json>>,
    /// TeX spans in `text` (rich::math_spans).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    math: Option<Vec<Json>>,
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
    /// The agent process's prompt line while it runs (its pump thread owns the session).
    sender: Option<SharedSender>,
    stopper: Option<Box<dyn Fn() + Send>>,
    /// Steers sent while the agent process was still starting.
    queued: Vec<String>,
    /// The tab the agent last used (take_over focuses it).
    agent_tab: Option<u64>,
    /// The user took over the browser (`take_over`) and has not handed it back yet.
    taken_over: bool,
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
    "take_over",
    "hand_back",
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
    // AI off: no MCP server either (ai.rs starts it when AI is turned on).
    let port = if ai::enabled() { mcp_host::start() } else { 0 };
    host.shared("kite.mcp", Value::from_json(&json!({"port": port, "running": port != 0}).to_string()).unwrap());
    agentux::install(host);
    publish();
    publish_chats();
    publish_settings();
    library::install_skills();
    library::publish_browsers();
    set_shared("kite.suggestions", json!([]));
    std::thread::spawn(|| {
        let found = kite_agents::detect();
        let codex = found.iter().any(|i| i.kind == AgentKind::Codex);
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
fn idle_limit() -> Duration {
    let secs = std::env::var("KITE_AGENT_IDLE_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(300);
    Duration::from_secs(secs)
}

/// Stop the open chat's agent process when it has been idle too long. The
/// next message starts a new one that resumes the conversation.
fn reap_idle() {
    let limit = idle_limit();
    with(|st| {
        let Some(c) = st.chat.as_mut() else { return };
        if c.sender.is_some() && c.status != "working" && c.idle.is_some_and(|t| t.elapsed() >= limit) {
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
            with(|st| st.panel = !st.panel && ai::enabled());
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
        "stop_agent" => stop_agent(),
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
        "take_over" => take_over(),
        "hand_back" => hand_back(arg.as_str().unwrap_or("")),
        _ => agentux::invoke(name, &arg),
    }
}

fn default_cwd() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap()).join("Kite")
}

fn new_chat(agent: String, cwd: Option<PathBuf>) {
    stop_agent();
    let cwd = cwd.or_else(|| with(|st| st.next_cwd.take()).flatten()).unwrap_or_else(default_cwd);
    let _ = std::fs::create_dir_all(&cwd);
    let Some(id) = store_glue::with(|s| s.create_chat("New chat", &agent, &cwd.to_string_lossy())) else { return };
    with(|st| {
        st.chat = Some(Chat::new(id, "New chat".into(), agent, cwd));
        st.panel = true;
    });
    publish();
    publish_chats();
}

fn open_chat(id: i64) {
    stop_agent();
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
        st.panel = true;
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
            sender: None,
            stopper: None,
            queued: Vec::new(),
            agent_tab: None,
            taken_over: false,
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
            if last.streaming.take().is_some() && last.role == "assistant" {
                let spans = rich::math_spans(&last.text);
                last.math = (!spans.is_empty()).then_some(spans);
            }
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
        self.sender = None;
        self.queued.clear();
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

pub fn stop_agent() {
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

pub fn send_message(prompt: String) {
    if !ai::enabled() {
        notice(json!({"text": "AI is off (Settings)", "kind": "info"}));
        return;
    }
    if with(|st| st.chat.is_none()) == Some(true) {
        new_chat("claude-code".into(), None);
    }
    let turn = with(|st| {
        let agents = st.agents.clone();
        let c = st.chat.as_mut()?;
        let working = c.status == "working";
        let earlier = c.messages.clone();
        c.push(&mut st.next_msg, Msg { role: "user".into(), text: prompt.clone(), steer: working.then_some(true), ..Default::default() });
        if c.title == "New chat" {
            c.title = clip(prompt.lines().next().unwrap_or(""), 60);
            store_glue::with(|s| s.update_chat(c.id, &c.title, &c.cwd.to_string_lossy()));
        }
        c.persist();
        if working {
            // Steer the running turn, or once the agent process has started.
            match &c.sender {
                Some(sender) => send_to(c.id, sender.clone(), prompt.clone()),
                None => c.queued.push(prompt.clone()),
            }
            return None;
        }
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
        if let Some(sender) = &c.sender {
            send_to(c.id, sender.clone(), format!("{}{prompt}", context()));
            return None;
        }
        let (mcp_url, mcp_token) = mcp_host::endpoint();
        // The chat id in the url: kite-mcp's approvals use this chat's folder as the project.
        let mcp_url = format!("{mcp_url}?chat={}", c.id);
        // A new agent process: resume the conversation where the agent can, else tell it what was said.
        let resume = st.resumes.get(&c.id).cloned();
        let mut preface = String::new();
        if kind != AgentKind::ClaudeCode {
            preface.push_str(&library::skills_index());
        }
        if resume.is_none() {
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
            mcp_servers: mcp_servers::load(),
        };
        Some((c.id, kind, cfg, format!("{}{preface}{prompt}", context())))
    })
    .flatten();
    publish();
    publish_chats();
    if let Some((chat, kind, cfg, prompt)) = turn {
        std::thread::spawn(move || run_session(chat, kind, cfg, prompt));
    }
}

/// A prompt into the running agent process, off the main thread (Codex may wait for its turn id).
fn send_to(chat: i64, sender: SharedSender, prompt: String) {
    std::thread::spawn(move || {
        if let Err(e) = (sender.lock().unwrap())(&prompt) {
            deliver(chat, Some(Event::Error(format!("{e:#}"))));
        }
    });
}

/// Start an agent process and pump its events into the chat until it ends (steer.rs).
fn run_session(chat: i64, kind: AgentKind, cfg: SessionConfig, prompt: String) {
    let mut s = match kite_agents::start(&kind, cfg) {
        Ok(s) => s,
        Err(e) => {
            deliver(chat, Some(Event::Error(format!("{e:#}"))));
            deliver(chat, None);
            return;
        }
    };
    // The first prompt before `attach`, which sends the steers queued meanwhile.
    if let Err(e) = s.send(&prompt) {
        deliver(chat, Some(Event::Error(format!("{e:#}"))));
        deliver(chat, None);
        return;
    }
    let (sender, stopper) = (Arc::new(Mutex::new(s.sender())), s.stopper());
    main_thread::run(move || attach(chat, sender, stopper));
    steer::pump(
        s.as_mut(),
        approvals::check,
        |e| deliver(chat, e),
        |id| {
            main_thread::run(move || {
                with(|st| id.map(|id| st.resumes.insert(chat, id)));
            })
        },
    );
}

fn attach(chat: i64, sender: SharedSender, stopper: Box<dyn Fn() + Send>) {
    with(|st| match st.chat.as_mut().filter(|c| c.id == chat && !c.stopped) {
        Some(c) => {
            for p in c.queued.drain(..) {
                send_to(chat, sender.clone(), p);
            }
            c.sender = Some(sender);
            c.stopper = Some(stopper);
        }
        // The chat was closed (or stopped) while the agent started.
        None => stopper(),
    });
}

/// An agent event (None: the process ended) into the open chat.
fn deliver(chat: i64, event: Option<Event>) {
    main_thread::run(move || {
        with(|st| {
            let Some(c) = st.chat.as_mut().filter(|c| c.id == chat) else { return };
            if c.stopped && event.is_some() {
                return;
            }
            // More after a Done: a steer started another turn.
            if matches!(event, Some(Event::Text(_) | Event::ToolCall { .. } | Event::ToolResult { .. })) && c.status != "working" {
                c.status = "working";
                c.idle = None;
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
                    c.agent_tab = steer::agent_tab(&input).or(c.agent_tab);
                    let text = summary(&name, &input);
                    let detail = serde_json::to_string_pretty(&input).unwrap_or_default();
                    let i = c.push(next, Msg { role: "tool".into(), text, tool: Some(name), detail: Some(detail), ..Default::default() });
                    c.calls.insert(id, i);
                }
                Some(Event::ToolResult { id, output, is_error }) => {
                    c.agent_tab = steer::opened_tab(&output).or(c.agent_tab);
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
                    c.idle = Some(Instant::now());
                    c.end_stream();
                    if c.status == "working" {
                        c.status = "idle";
                    }
                    c.persist();
                }
                None => {
                    c.sender = None;
                    c.stopper = None;
                    c.queued.clear();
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

/// `take_over`: stop the agent (the conversation stays resumable) and give the user its tab.
fn take_over() {
    stop_agent();
    let tab = with(|st| {
        let c = st.chat.as_mut()?;
        c.taken_over = true;
        c.agent_tab
    })
    .flatten();
    if let Some(tab) = tab {
        tabs::with(|t| {
            t.select(tab);
            t.focus_page();
        });
    }
    publish();
}

/// `hand_back`: the agent continues, told what the user did meanwhile.
fn hand_back(note: &str) {
    with(|st| st.chat.as_mut().map(|c| c.taken_over = false));
    send_message(steer::hand_back_prompt(note));
}

/// A `show` block (or an automation proposal) into a chat: the open one, else straight to kite.db.
pub fn add_block(chat: i64, block: Json) {
    let added = with(|st| {
        let c = st.chat.as_mut().filter(|c| c.id == chat)?;
        c.push(&mut st.next_msg, Msg { role: "assistant".into(), blocks: Some(vec![block.clone()]), ..Default::default() });
        if c.status != "working" {
            c.persist();
        }
        Some(())
    })
    .flatten();
    match added {
        Some(()) => publish(),
        None => {
            let m = Msg { role: "assistant".into(), blocks: Some(vec![block]), ..Default::default() };
            store_glue::with(|s| s.add_message(chat, "assistant", &serde_json::to_value(&m)?));
        }
    }
}

/// An agent id to what kite-agents starts (main thread: the detected agents live here).
pub fn resolve_agent(agent: &str) -> anyhow::Result<(AgentKind, Option<String>)> {
    let agents = with(|st| st.agents.clone()).unwrap_or_default();
    agent_kind(agent, &agents)
}

/// The cheapest agent for one-shot jobs (page summaries): (kind, api key, model).
pub fn cheapest_agent() -> Option<(AgentKind, Option<String>, Option<String>)> {
    with(|st| {
        let has = |id: &str| st.agents.iter().any(|i| agent_id(&i.kind) == id);
        if has("claude-code") {
            return Some((AgentKind::ClaudeCode, None, Some("haiku".to_string())));
        }
        if has("codex") {
            let mini = st.codex_models.iter().find(|m| m.contains("mini")).cloned();
            return Some((AgentKind::Codex, None, mini));
        }
        if let Some(p) = providers::load().into_iter().next() {
            let key = providers::key(&p.name);
            return Some((AgentKind::OpenAi { base_url: p.base_url, model: p.model }, key, None));
        }
        st.agents.iter().find(|i| matches!(i.kind, AgentKind::Acp { .. })).map(|i| (i.kind.clone(), None, None))
    })
    .flatten()
}

pub fn open_panel() {
    with(|st| st.panel = ai::enabled());
    publish();
}

/// The browser as the agent should know it, put before each prompt.
fn context() -> String {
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

fn agent_kind(agent: &str, agents: &[Installed]) -> anyhow::Result<(AgentKind, Option<String>)> {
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

fn agent_id(kind: &AgentKind) -> String {
    match kind {
        AgentKind::ClaudeCode => "claude-code".into(),
        AgentKind::Codex => "codex".into(),
        AgentKind::Acp { name, .. } => format!("acp:{name}"),
        AgentKind::OpenAi { .. } => String::new(),
    }
}

/// One line for a tool row: the command, path or URL it acts on.
fn summary(name: &str, input: &Json) -> String {
    let value = ["command", "file_path", "path", "url", "pattern", "query", "expression", "ref", "skill", "text"]
        .iter()
        .find_map(|k| input[*k].as_str())
        .or(input["changes"][0]["path"].as_str());
    match value {
        Some(v) => clip(v.lines().next().unwrap_or(""), 120),
        None => name.to_string(),
    }
}

fn clip(s: &str, max: usize) -> String {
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
            Some(c) => json!({
                "id": c.id,
                "title": c.title,
                "agent": c.agent,
                "cwd": c.cwd.to_string_lossy(),
                "model": st.chat_models.get(&c.id),
                "status": if pending.is_some() { "waiting" } else { c.status },
                "messages": c.messages,
                "pending": pending,
                "taken_over": c.taken_over,
            }),
            None if pending.is_some() => json!({
                "id": 0, "title": "Approval", "agent": "external", "cwd": "", "status": "waiting",
                "messages": [], "pending": pending,
            }),
            None => Json::Null,
        };
        set(&st.host, "kite.chat", chat);
        set(&st.host, "kite.panel", json!(st.panel && ai::enabled()));
    });
}

/// `kite.chats`, newest first.
pub fn publish_chats() {
    let list = store_glue::with(|s| s.list_chats()).unwrap_or_default();
    let list: Vec<Json> = list
        .iter()
        .map(|c| json!({"id": c.id, "title": c.title, "agent": c.agent, "updated": c.created_at}))
        .collect();
    with(|st| set(&st.host, "kite.chats", Json::Array(list)));
}

/// `kite.agents`, `kite.providers`, `kite.write_in_project`, `kite.permission_mode`.
fn publish_settings() {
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
