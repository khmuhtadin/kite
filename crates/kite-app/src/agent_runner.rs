//! Chats with the agents installed on this Mac (kite-agents): the open chat
//! (`kite.chat`), running chats (`kite.running`), the chat list, agents,
//! providers and settings keys, and the actions of ui/host/contract.luau's
//! "Agent, chat, approvals, settings".
//!
//! Chats run at the same time: kite-agents' `Sessions` keeps one agent process
//! per chat. The chats' messages live on the main thread (`State.chats`: the
//! open chat and every chat with a running turn); events come back there
//! (main_thread::run), are saved to kite.db when a turn ends, and are
//! published when their chat is open. Opening or closing a chat never stops
//! an agent; Stop stops the open chat and its subagents.
use crate::{agentux, ai, approvals, composer, questions, external, library, loadouts, main_thread, mcp_host, mcp_servers, memory, orchestra, projects, providers, rich, steer, store_glue, tabs};
use kite_agents::sessions::Sessions;
use kite_agents::{AcpOffer, AgentKind, AgentModel, Event, Installed, Session, SessionConfig};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};
use zgx_script::{ScriptHost, Value};

static SESSIONS: LazyLock<Sessions> = LazyLock::new(|| Sessions::new(Arc::new(Hooks)));
/// Chat id -> the model and effort its latest turn ran with (any thread reads it: subagents run what their parent
/// runs).
static PICKS: LazyLock<std::sync::Mutex<HashMap<i64, (Option<String>, Option<String>)>>> = LazyLock::new(Default::default);

/// The model and effort chat `chat`'s latest turn ran with (None: the agent's default).
pub fn picks(chat: i64) -> (Option<String>, Option<String>) {
    PICKS.lock().unwrap().get(&chat).cloned().unwrap_or_default()
}

pub fn set_picks(chat: i64, model: Option<String>, effort: Option<String>) {
    PICKS.lock().unwrap().insert(chat, (model, effort));
}

struct Hooks;

impl kite_agents::sessions::Hooks for Hooks {
    fn start(&self, kind: &AgentKind, cfg: SessionConfig) -> anyhow::Result<Box<dyn Session>> {
        kite_agents::start(kind, cfg)
    }
    fn approve(&self, chat: i64, action: kite_perm::Action) -> bool {
        approvals::check(Some(chat), action)
    }
    fn approve_edited(&self, chat: i64, action: kite_perm::Action) -> (bool, Option<serde_json::Value>) {
        let editable = crate::approval_edits::event_supports_edits(&action);
        let args = approvals::check_edit(Some(chat), action, editable);
        (args.is_some(), args.filter(|_| editable))
    }
    fn event(&self, chat: i64, event: Option<Event>) {
        deliver(chat, event);
    }
    fn run_queued(&self, chat: i64, prompt: String) {
        main_thread::run(move || {
            // Another turn started meanwhile (a steer ran on): wait for it to end too.
            if SESSIONS.queue(chat, prompt.clone()).is_none() && ai::enabled() {
                send_to(chat, prompt, Vec::new(), String::new());
            }
        });
    }
}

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
    /// What went with a user message: `{kind, title}` chips (composer.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context: Option<Vec<Json>>,
    /// The tool calls of Claude Code's own subagent (`Agent` / `Task`), on that call's message: `{tool, text}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    calls: Option<Vec<Json>>,
    /// A tool message's kind of step (`step_kind`): read, search, browse, code, edit, question, subagents, other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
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
    /// The tab the agent last used (take_over focuses it).
    agent_tab: Option<u64>,
    /// The user took over the browser (`take_over`) and has not handed it back yet.
    taken_over: bool,
    /// The current (or last) turn's start and end, unix ms (`kite.chat.run`); None before one ran here.
    started_at: Option<u64>,
    ended_at: Option<u64>,
}

struct State {
    host: ScriptHost,
    /// The open chat and every chat whose turn runs, by id.
    chats: HashMap<i64, Chat>,
    open: Option<i64>,
    agents: Vec<Installed>,
    panel: bool,
    /// Picked before any chat was open: the next new chat's folder.
    next_cwd: Option<PathBuf>,
    next_msg: u64,
    /// What `codex app-server` lists (model/list), default first, with each model's efforts.
    codex_models: Vec<(AgentModel, Vec<String>)>,
    /// ACP agent id -> what its `session/new` offers, and when it was asked (D4: again after 10 minutes).
    acp_offers: HashMap<String, (Instant, AcpOffer)>,
    /// Chat id -> the model its agent says it runs (`kite.chat.model_used`).
    models_used: HashMap<i64, String>,
    /// Chat id -> the model picked for it (none: the agent's default). Kept while Kite runs.
    chat_models: HashMap<i64, String>,
    /// Chat id -> the reasoning effort picked for it (a loadout or the slider). Kept while Kite runs.
    chat_efforts: HashMap<i64, String>,
    notices: u64,
    /// kite-agents' detection of the installed agents has finished.
    detected: bool,
    /// Chats with Personalization off: their agents start without the assistant's and memory's preamble.
    plain: HashSet<i64>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.borrow_mut().as_mut().map(f))
}

impl State {
    fn open_chat(&mut self) -> Option<&mut Chat> {
        self.chats.get_mut(&self.open?)
    }

    /// Mirror only the visible chat for worker-side private-input checks.
    /// Ordinary chat sessions and questions keep running when put away.
    fn set_panel(&mut self, visible: bool) {
        crate::secure_input::set_foreground(self.open.filter(|_| visible));
        self.panel = visible;
    }

    /// Drop chats that are neither open nor running (they are in kite.db).
    fn tidy(&mut self) {
        let open = self.open;
        self.chats.retain(|id, _| Some(*id) == open || SESSIONS.working(*id));
    }
}

pub const ACTIONS: &[&str] = &[
    "toggle_panel",
    "new_chat",
    "open_chat",
    "send_message",
    "stop_agent",
    "cancel_subagent",
    "take_tab",
    "close_agent_tabs",
    "answer_approval",
    "pick_folder",
    "save_provider",
    "remove_provider",
    "set_write_in_project",
    "set_permission_mode",
    "refresh_agent_models",
    "set_model",
    "import_browser",
    "suggest",
    "connect_external",
    "disconnect_external",
    "take_over",
    "hand_back",
    "queue_message",
    "unqueue_message",
    "install_cli",
    "set_cli_full_access",
    "set_chat_model",
    "set_effort",
    "set_chat_full_access",
    "save_loadouts",
    "secure_input_action",
    "answer_question",
    "set_chat_temporary",
    "set_chat_personalization",
    "archive_chat",
];

pub fn install(host: &ScriptHost) {
    crate::secure_input::set_foreground(None);
    STATE.with(|s| {
        *s.borrow_mut() =
            Some(State {
                host: host.clone(),
                chats: HashMap::new(),
                open: None,
                agents: Vec::new(),
                panel: false,
                next_cwd: None,
                next_msg: 1,
                codex_models: Vec::new(),
                acp_offers: HashMap::new(),
                models_used: HashMap::new(),
                chat_models: HashMap::new(),
                chat_efforts: HashMap::new(),
                notices: 0,
                detected: false,
                plain: HashSet::new(),
            })
    });
    for name in ACTIONS {
        host.action(*name, move |arg| invoke(name, &arg));
    }
    orchestra::install();
    // Temporary chats left over from a crash.
    store_glue::with(|s| s.delete_temporary_chats(None));
    // AI off: no MCP server either (ai.rs starts it when AI is turned on).
    let port = if ai::enabled() { mcp_host::start() } else { 0 };
    host.shared("kite.mcp", Value::from_json(&json!({"port": port, "running": port != 0}).to_string()).unwrap());
    agentux::install(host);
    crate::activity::install(host);
    crate::fullscreen::install(host);
    std::thread::spawn(crate::timeline::prune);
    composer::install(host);
    publish();
    publish_chats();
    publish_settings();
    projects::install(host);
    library::install_skills();
    library::publish_browsers();
    external::publish();
    set_shared("kite.suggestions", json!([]));
    std::thread::spawn(|| {
        providers::refresh_all();
        main_thread::run(publish_settings);
    });
    std::thread::spawn(|| {
        let found = kite_agents::detect();
        let codex = found.iter().any(|i| i.kind == AgentKind::Codex);
        orchestra::set_installed(found.clone());
        main_thread::run(move || {
            with(|st| {
                st.agents = found;
                st.detected = true;
            });
            probe_acp_agents();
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

/// Stop agent processes idle too long. The next message starts a new one that resumes the conversation.
fn reap_idle() {
    let limit = idle_limit();
    for id in SESSIONS.reap(limit) {
        eprintln!("kite: chat {id}: agent idle for {}s, stopping it", limit.as_secs());
    }
}

/// Run an action by name (also the debug driver's `invoke`).
pub fn invoke(name: &str, arg: &Value) {
    let arg: Json = serde_json::from_str(&arg.to_json()).unwrap_or(Json::Null);
    let s = |v: &Json| v.as_str().map(String::from);
    match name {
        "toggle_panel" => {
            let reopen = with(|st| !st.panel && st.open.is_none()) == Some(true) && ai::enabled();
            with(|st| st.set_panel(!st.panel && ai::enabled()));
            // The panel opens on the chat that was open last (also after a restart), with its whole history.
            match crate::prefs::get("last_chat").as_i64().filter(|_| reopen) {
                Some(id) => open_chat(id),
                None => publish(),
            }
        }
        "new_chat" => new_chat(s(&arg["agent"]).unwrap_or_else(crate::assistant::default_agent), s(&arg["cwd"]).map(PathBuf::from)),
        "open_chat" => {
            if let Some(id) = arg.as_i64() {
                open_chat(id);
            }
        }
        "send_message" => match s(&arg) {
            Some(text) if !text.trim().is_empty() => send_message(text),
            Some(_) => {}
            None => composer::send(&arg),
        },
        "stop_agent" => stop_agent(),
        "take_tab" => {
            if let Some(tab) = arg["tab"].as_u64() {
                orchestra::take_tab(tab);
            }
        }
        "close_agent_tabs" => {
            if let Some(chat) = arg["chat"].as_i64() {
                let ids = orchestra::group_tabs(chat);
                tabs::with(|t| ids.into_iter().for_each(|id| t.close(id)));
            }
        }
        "cancel_subagent" => {
            if let Some(chat) = arg["chat"].as_i64() {
                cancel_subagent(chat);
            }
        }
        "answer_approval" => {
            if let Some(id) = s(&arg["id"]) {
                let to_bin = arg["to_bin"].as_bool().unwrap_or(false);
                approvals::answer(&id, arg["allow"].as_bool().unwrap_or(false), arg["remember"].as_str(), &arg["edits"], to_bin);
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
                if !providers::save(providers::Provider { name: name.clone(), base_url, model }, arg["api_key"].as_str()) {
                    notice(json!({"text": "Provider not saved. Check Keychain access and enter a key for the new URL.", "kind": "error"}));
                    return;
                }
                publish_settings();
                notice(json!({"text": format!("Saved {name}"), "kind": "success"}));
                std::thread::spawn(move || {
                    providers::refresh(&name);
                    main_thread::run(publish_settings);
                });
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
        "refresh_agent_models" => probe_acp_agents(),
        "set_model" => set_model(s(&arg)),
        "set_chat_model" => {
            if let Some(agent) = s(&arg["agent"]) {
                set_chat_model(agent, s(&arg["model"]), s(&arg["effort"]));
            }
        }
        "set_effort" => set_effort(s(&arg)),
        "set_chat_full_access" => {
            if let Some(Some(id)) = with(|st| st.open) {
                approvals::set_chat_full_access(id, arg.as_bool().unwrap_or(false));
                publish();
            }
        }
        "save_loadouts" => {
            loadouts::save(&arg);
            publish_settings();
        }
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
        "queue_message" => {
            if let Some(text) = s(&arg).filter(|t| !t.trim().is_empty()) {
                queue_message(text);
            }
        }
        "unqueue_message" => {
            if let (Some(Some(chat)), Some(id)) = (with(|st| st.open), arg.as_u64()) {
                SESSIONS.unqueue(chat, id);
                publish();
            }
        }
        "install_cli" => external::install_cli(),
        "set_cli_full_access" => {
            approvals::set_cli_full_access(arg.as_bool().unwrap_or(false));
            publish_settings();
        }
        "secure_input_action" => {
            if let (Some(chat), Some(id), Some(action)) = (open_id(), arg["id"].as_str(), arg["action"].as_str()) {
                crate::secure_input::respond(chat, id, action);
                publish();
            }
        }
        "answer_question" => {
            if let Some(id) = s(&arg["id"]) {
                let answers = arg["answers"].as_array().map(|a| a.iter().map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
                questions::answer(&id, answers, arg["save"].as_bool().unwrap_or(false));
                publish();
            }
        }
        "set_chat_temporary" => set_temporary(arg.as_bool().unwrap_or(false)),
        "set_chat_personalization" => {
            if open_id().is_none() {
                new_chat(crate::assistant::default_agent(), None);
            }
            with(|st| {
                let Some(id) = st.open else { return };
                if arg.as_bool().unwrap_or(true) {
                    st.plain.remove(&id);
                } else {
                    st.plain.insert(id);
                }
            });
            publish();
        }
        "archive_chat" => {
            if let Some(chat) = arg["chat"].as_i64() {
                store_glue::with(|s| s.set_chat_archived(chat, arg["archived"].as_bool().unwrap_or(true)));
                publish_chats();
            }
        }
        "take_over" => take_over(),
        "hand_back" => hand_back(arg.as_str().unwrap_or("")),
        _ if projects::invoke(name, &arg) => {}
        _ if composer::invoke(name, &arg) => {}
        _ if crate::activity::invoke(name, &arg) => {}
        _ if crate::fullscreen::invoke(name, &arg) => {}
        _ => agentux::invoke(name, &arg),
    }
}

fn default_cwd() -> PathBuf {
    crate::assistant::default_folder()
}

fn new_chat(agent: String, cwd: Option<PathBuf>) {
    // Revoke before any potentially blocking filesystem or database work.
    crate::secure_input::set_foreground(None);
    let cwd = cwd.or_else(|| with(|st| st.next_cwd.take()).flatten()).or_else(projects::default_cwd).unwrap_or_else(default_cwd);
    let _ = std::fs::create_dir_all(&cwd);
    let Some(id) = store_glue::with(|s| s.create_chat("New chat", &agent, &cwd.to_string_lossy())) else {
        // Re-enable fresh requests in the unchanged view, never the old grant.
        with(|st| st.set_panel(st.panel));
        return;
    };
    projects::attach_new_chat(id);
    crate::fullscreen::carry(open_id(), id);
    let start = loadouts::default_loadout().filter(|l| l.agent == agent);
    with(|st| {
        if let Some(l) = start {
            if let Some(m) = l.model {
                st.chat_models.insert(id, m);
            }
            if let Some(e) = l.effort {
                st.chat_efforts.insert(id, e);
            }
        }
        st.chats.insert(id, Chat::new(id, "New chat".into(), agent, cwd));
        if let Some(left) = st.open {
            memory::chat_left(left);
        }
        st.open = Some(id);
        st.set_panel(true);
        st.tidy();
    });
    crate::prefs::set("last_chat", json!(id));
    drop_temporary();
    publish();
    publish_chats();
    projects::publish_board();
}

/// Show chat `id`; the chat that was open keeps running.
pub fn open_chat(id: i64) {
    // Revoke before loading or routing, including a switch to an idle chat
    // (which leaves SESSIONS.running() unchanged). Reselecting is a no-op.
    if open_id() != Some(id) {
        crate::secure_input::set_foreground(None);
    }
    if with(|st| st.chats.contains_key(&id)) != Some(true) {
        load_chat(id);
    }
    if with(|st| st.chats.contains_key(&id)) == Some(true) {
        crate::fullscreen::carry(open_id(), id);
    }
    with(|st| {
        if st.chats.contains_key(&id) {
            if let Some(left) = st.open.filter(|open| *open != id) {
                memory::chat_left(left);
            }
            st.open = Some(id);
        }
        st.set_panel(true);
        st.tidy();
    });
    if open_id() == Some(id) {
        crate::prefs::set("last_chat", json!(id));
    }
    drop_temporary();
    publish();
    projects::publish_board();
}

/// "Temporary chat" in the project menu: the open chat (a new one when none is open) stays out of the chat list
/// and of memory, and is deleted once another chat opens or Kite quits.
fn set_temporary(on: bool) {
    if open_id().is_none() {
        new_chat(crate::assistant::default_agent(), None);
    }
    let Some(id) = open_id() else { return };
    store_glue::with(|s| {
        s.set_chat_temporary(id, on)?;
        s.set_memory_chat_skipped(id, on)
    });
    if on {
        store_glue::with(|s| s.memory_mark_distilled(id));
    }
    publish();
    publish_chats();
}

/// Delete the temporary chats but the open one's (its tree's top chat: a subagent of it may be open); their agents
/// and subagents stop first.
fn drop_temporary() {
    let mut keep = open_id();
    while let Some(parent) = keep.and_then(|id| store_glue::with(|s| s.chat(id))).and_then(|c| c.parent_id) {
        keep = Some(parent);
    }
    let mut gone = store_glue::with(|s| s.temporary_chats()).unwrap_or_default();
    gone.retain(|id| Some(*id) != keep);
    for id in &gone {
        stop_chat(*id);
        SESSIONS.forget(*id);
        with(|st| {
            st.chats.remove(id);
            st.plain.remove(id);
        });
    }
    if !gone.is_empty() {
        store_glue::with(|s| s.delete_temporary_chats(keep));
    }
}

/// Secure input is foreground, single-chat only. No CLI-created task, parallel worker,
/// background automation or subagent may originate or race a native transaction.
pub(crate) fn secure_chat_allowed(chat: i64) -> bool {
    crate::secure_input::foreground(chat) && ai::enabled() && SESSIONS.running() == [chat] && orchestra::working().is_empty()
        && crate::automations::running_chats().is_empty()
        && store_glue::with(|s| s.chat(chat)).is_some_and(|r| !r.archived && r.origin.is_none() && r.parent_id.is_none())
}

/// The open chat, if any.
pub fn open_id() -> Option<i64> {
    with(|st| st.open).flatten()
}

/// A chat run elsewhere (a subagent) saved new messages: show them when it is the open chat.
pub fn refresh(id: i64) {
    if with(|st| st.open == Some(id) && !SESSIONS.working(id)) == Some(true) {
        load_chat(id);
    }
}

/// Chat `id` from kite.db into `State.chats`.
fn load_chat(id: i64) {
    let Some((row, rows)) = store_glue::with(|s| Ok((s.chat(id)?, s.messages(id)?))) else { return };
    with(|st| {
        let mut chat = Chat::new(row.id, row.title, row.agent, PathBuf::from(row.cwd));
        chat.messages = saved_messages(rows.into_iter().map(|r| r.json), &mut st.next_msg);
        chat.saved = chat.messages.len();
        st.chats.insert(id, chat);
    });
    publish();
}

/// A chat's saved messages (kite.db, oldest first) as the panel shows them: every user, assistant, tool and error
/// message, numbered on from `next_msg`, none streaming.
fn saved_messages(rows: impl Iterator<Item = Json>, next_msg: &mut u64) -> Vec<Msg> {
    rows.map(|json| {
        let mut m: Msg = serde_json::from_value(json).unwrap_or_default();
        m.id = *next_msg;
        m.streaming = None;
        *next_msg += 1;
        m
    })
    .collect()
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
            agent_tab: None,
            taken_over: false,
            started_at: None,
            ended_at: None,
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
}

fn set_folder(dir: PathBuf) {
    with(|st| match st.open_chat() {
        Some(c) => {
            if SESSIONS.working(c.id) {
                eprintln!("kite: the agent is still working");
                return;
            }
            // Sessions belong to their folder: the next agent starts fresh with the transcript.
            SESSIONS.forget(c.id);
            c.cwd = dir;
            store_glue::with(|s| s.update_chat(c.id, &c.title, &c.cwd.to_string_lossy()));
        }
        None => st.next_cwd = Some(dir),
    });
    publish();
}

/// The open chat's model (None: the agent's default). The agent restarts with it at the next message.
fn set_model(model: Option<String>) {
    let model = model.filter(|m| !m.is_empty());
    let agent = with(|st| st.open_chat().map(|c| c.agent.clone())).flatten().unwrap_or_default();
    if !offered(&agent, model.as_deref()) {
        return;
    }
    with(|st| {
        let Some(id) = st.open else { return };
        if SESSIONS.working(id) {
            eprintln!("kite: the agent is still working");
            return;
        }
        SESSIONS.stop(id);
        st.models_used.remove(&id);
        let efforts = efforts_for(st, &agent, model.as_deref());
        if agent == "acp:agy" || st.chat_efforts.get(&id).is_some_and(|e| !efforts.contains(e)) {
            st.chat_efforts.remove(&id);
        }
        match model {
            Some(m) => st.chat_models.insert(id, m),
            None => st.chat_models.remove(&id),
        };
    });
    publish();
}

/// A loadout or a model from the picker: the open chat's agent, model and effort (no chat open: a new chat with
/// that agent). Another agent takes over the conversation from its transcript; the agent restarts with them at the
/// next message.
fn set_chat_model(agent: String, model: Option<String>, effort: Option<String>) {
    let model = model.filter(|m| !m.is_empty());
    if !offered(&agent, model.as_deref()) {
        return;
    }
    if open_id().is_none() {
        new_chat(agent.clone(), None);
    }
    let busy = with(|st| {
        let id = st.open?;
        if SESSIONS.working(id) {
            return Some(true);
        }
        let efforts = efforts_for(st, &agent, model.as_deref());
        st.models_used.remove(&id);
        let c = st.chats.get_mut(&id)?;
        if c.agent != agent {
            SESSIONS.forget(id);
            c.agent = agent.clone();
            store_glue::with(|s| s.set_chat_agent(id, &agent));
        } else {
            SESSIONS.stop(id);
        }
        match model {
            Some(m) => st.chat_models.insert(id, m),
            None => st.chat_models.remove(&id),
        };
        match effort.filter(|e| efforts.contains(e)) {
            Some(e) => st.chat_efforts.insert(id, e),
            None => st.chat_efforts.remove(&id),
        };
        Some(false)
    })
    .flatten();
    if busy == Some(true) {
        notice(json!({"text": "The agent is working: switch the model after this turn", "kind": "info"}));
    }
    publish();
    publish_chats();
}

/// The open chat's reasoning effort (None: the agent's default), from the slider.
fn set_effort(effort: Option<String>) {
    let busy = with(|st| {
        let id = st.open?;
        if SESSIONS.working(id) {
            return Some(true);
        }
        SESSIONS.stop(id);
        st.models_used.remove(&id);
        let efforts = efforts_for(st, &st.chats.get(&id)?.agent, st.chat_models.get(&id).map(String::as_str));
        match effort.filter(|e| efforts.contains(e)) {
            Some(e) => st.chat_efforts.insert(id, e),
            None => st.chat_efforts.remove(&id),
        };
        Some(false)
    })
    .flatten();
    if busy == Some(true) {
        notice(json!({"text": "The agent is working: change the reasoning after this turn", "kind": "info"}));
    }
    publish();
}

/// Stop the open chat's agent and its subagents; other chats keep running.
pub fn stop_agent() {
    if let Some(Some(id)) = with(|st| st.open) {
        stop_chat(id);
    }
}

/// Stop chat `id`'s agent and its subagents.
pub fn stop_chat(id: i64) {
    let stopped = orchestra::stop(id);
    approvals::deny(&stopped);
    questions::cancel(&stopped);
    SESSIONS.stop(id);
    for chat in stopped.iter().chain([&id]) {
        orchestra::chat_done(*chat);
    }
    with(|st| {
        if let Some(c) = st.chats.get_mut(&id) {
            c.ended_at = Some(now_ms());
            c.end_stream();
            if c.status == "working" {
                c.status = "idle";
            }
            c.persist();
        }
    });
    publish();
}

/// Stop subagent `chat` and its subagents from the tree; what they wait for is refused.
fn cancel_subagent(chat: i64) {
    let stopped = orchestra::stop(chat);
    approvals::deny(&stopped);
    questions::cancel(&stopped);
    publish();
}

/// Stop every chat's agent and every subagent (AI turned off).
pub fn stop_all() {
    approvals::deny_all();
    questions::cancel_all();
    for id in orchestra::working() {
        orchestra::stop(id);
    }
    SESSIONS.stop_all();
    with(|st| {
        for c in st.chats.values_mut() {
            c.end_stream();
            if c.status == "working" {
                c.status = "idle";
            }
            c.persist();
        }
        st.tidy();
    });
    publish();
}

/// Called at quit: no agent outlives Kite.
pub fn shutdown() {
    approvals::deny_all();
    questions::cancel_all();
    SESSIONS.stop_all();
    with(|st| {
        for c in st.chats.values_mut() {
            c.end_stream();
            c.persist();
        }
    });
    store_glue::with(|s| s.delete_temporary_chats(None));
    mcp_host::stop();
}

pub fn send_message(prompt: String) {
    send_with(None, prompt, Vec::new(), String::new());
}

/// A message with what the composer attached: `chips` show with it, `attached` goes before it to the agent only.
/// `chat`: the chat it was written in (it is opened again if the user moved on meanwhile); None: the open chat.
pub fn send_with(chat: Option<i64>, prompt: String, chips: Vec<Json>, attached: String) {
    if let Some(id) = chat.filter(|id| Some(*id) != open_id()) {
        open_chat(id);
    }
    if !ai::enabled() {
        notice(json!({"text": "AI is off (Settings)", "kind": "info"}));
        return;
    }
    if with(|st| st.open.is_none()) == Some(true) {
        new_chat("claude-code".into(), None);
    }
    let Some(Some(id)) = with(|st| st.open) else { return };
    send_to(id, prompt, chips, attached);
}

/// `queue_message`: run after the open chat's current turn; with no turn running, send it now.
fn queue_message(prompt: String) {
    let open = with(|st| st.open).flatten();
    match open.and_then(|id| SESSIONS.queue(id, prompt.clone())) {
        Some(_) => publish(),
        None => send_message(prompt),
    }
}

/// A message to chat `id`, open or not (a queued message runs here when its turn comes).
fn send_to(id: i64, prompt: String, chips: Vec<Json>, attached: String) {
    if with(|st| st.chats.contains_key(&id)) == Some(false) {
        load_chat(id);
    }
    // A subagent's chat: the message steers it.
    if let Some(sent) = orchestra::steer(id, &prompt) {
        if let Err(e) = sent {
            notice(json!({"text": format!("{e:#}"), "kind": "error"}));
        }
        return;
    }
    // The agent works: the message steers its running turn.
    if SESSIONS.working(id) {
        with(|st| {
            let Some(c) = st.chats.get_mut(&id) else { return };
            let context = (!chips.is_empty()).then(|| chips.clone());
            c.push(&mut st.next_msg, Msg { role: "user".into(), text: prompt.clone(), steer: Some(true), context, ..Default::default() });
        });
        if !SESSIONS.steer(id, format!("{attached}{prompt}")) {
            eprintln!("kite: chat {id}: the turn ended before the steer");
        }
        publish();
        return;
    }
    let turn = with(|st| {
        let agents = st.agents.clone();
        let model = st.chat_models.get(&id).cloned();
        let effort = st.chat_efforts.get(&id).cloned();
        set_picks(id, model.clone(), effort.clone());
        let c = st.chats.get_mut(&id)?;
        let earlier = c.messages.clone();
        let context = (!chips.is_empty()).then(|| chips.clone());
        c.push(&mut st.next_msg, Msg { role: "user".into(), text: prompt.clone(), context, ..Default::default() });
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
        c.started_at = Some(now_ms());
        c.ended_at = None;
        memory::turn_started(id);
        let (mcp_url, mcp_token) = mcp_host::endpoint(id);
        // The chat id in the url: kite-mcp's approvals use this chat's folder as the project.
        let mcp_url = format!("{mcp_url}?chat={id}");
        // A new agent process: resume the conversation where the agent can, else tell it what was said.
        let fresh = !SESSIONS.alive(id);
        let mut preface = String::new();
        let mut system_prompt = String::new();
        if fresh {
            st.models_used.remove(&id);
            preface.push_str(PREAMBLE);
        }
        if fresh && !st.plain.contains(&id) {
            preface.push_str(&crate::assistant::preamble());
            preface.push_str(&memory::preamble());
            let instructions = loadouts::instructions_for(&c.agent, model.as_deref(), effort.as_deref());
            // ACP appends via the advertised system-prompt extension or prepends once if unsupported.
            if matches!(kind, AgentKind::Acp { .. }) {
                system_prompt = instructions;
            } else {
                preface.push_str(&instructions);
            }
        }
        if fresh && kind != AgentKind::ClaudeCode {
            preface.push_str(&library::skills_index());
        }
        if fresh && SESSIONS.resume(id).is_none() {
            preface.push_str(&transcript(&earlier));
        }
        let cfg = SessionConfig {
            cwd: c.cwd.clone(),
            mcp_url,
            mcp_token,
            model,
            effort,
            api_key,
            resume: None,
            plugin_dir: Some(library::plugin_dir()),
            session_dir: crate::data_dir().join("sessions").join(id.to_string()),
            full_access: approvals::launch_full_access(Some(id)),
            mcp_servers: mcp_servers::load(),
            system_prompt,
        };
        Some((kind, cfg, preface))
    })
    .flatten();
    if let Some((kind, cfg, preface)) = turn {
        let prompt = format!("{}{}{preface}{attached}{prompt}", context(id), projects::context(id));
        if let Err(e) = SESSIONS.send(id, kind, cfg, prompt) {
            eprintln!("kite: chat {id}: {e:#}");
        }
    }
    publish();
    publish_chats();
}

// --- Tasks from outside Kite (tasks.rs; main thread) ---

/// Whether the installed agents are known yet (a task that arrives right after launch waits for it).
pub fn detected() -> bool {
    with(|st| st.detected) == Some(true)
}

/// `run_task`: a new chat labelled with who asked, and its first turn. The chat the user has open stays open.
pub fn run_task(t: kite_mcp::tasks::Task) -> anyhow::Result<i64> {
    // No agent named: the cheapest one installed and signed in (Claude Code when it is).
    let agent = match t.agent {
        Some(a) => a,
        None => one_shot_agents().into_iter().next().map_or("claude-code".into(), |a| a.id),
    };
    resolve_agent(&agent)?;
    let cwd = t.cwd.map(PathBuf::from).unwrap_or_else(default_cwd);
    std::fs::create_dir_all(&cwd)?;
    let title = clip(t.title.as_deref().unwrap_or(&t.task).lines().next().unwrap_or(""), 60);
    let saved = store_glue::with(|s| {
        let id = s.create_chat(&title, &agent, &cwd.to_string_lossy())?;
        s.set_chat_origin(id, &t.origin)?;
        Ok(id)
    });
    let id = saved.ok_or_else(|| anyhow::anyhow!("cannot save the chat"))?;
    if let Some(profile) = &t.profile {
        crate::profiles::set_chat(id, profile);
    }
    if t.full_access {
        approvals::set_full_access(id);
    }
    if let Some(model) = t.model {
        with(|st| st.chat_models.insert(id, model));
    }
    send_to(id, t.task, Vec::new(), String::new());
    if open_id().is_none() {
        open_chat(id);
    }
    Ok(id)
}

/// A chat started with `run_task`, as `session_status` reports it. Err: no such chat, or one of the user's own.
pub fn task_session(id: i64) -> anyhow::Result<kite_mcp::tasks::Session> {
    let row = store_glue::with(|s| s.chat(id)).ok_or_else(|| anyhow::anyhow!("no session {id}"))?;
    let Some(origin) = row.origin else { anyhow::bail!("chat {id} was not started from outside Kite") };
    // A message sent mid-turn (a steer) starts no turn of its own.
    let pair = |m: &Msg| match &m.tool {
        Some(tool) if m.role == "tool" => ("tool".to_string(), step_line(tool, &m.text)),
        _ => (if m.steer == Some(true) { "steer".to_string() } else { m.role.clone() }, m.text.clone()),
    };
    let live = with(|st| st.chats.get(&id).map(|c| c.messages.iter().map(pair).collect::<Vec<_>>())).flatten();
    let messages = live.unwrap_or_else(|| {
        let rows = store_glue::with(|s| s.messages(id)).unwrap_or_default();
        rows.into_iter().map(|r| pair(&serde_json::from_value(r.json).unwrap_or_default())).collect()
    });
    Ok(kite_mcp::tasks::Session {
        id,
        title: row.title,
        agent: row.agent,
        origin,
        working: SESSIONS.working(id),
        pending: approvals::waiting_headline(id),
        messages,
    })
}

/// `session_list`: the 20 newest chats started from outside.
pub fn task_sessions() -> Vec<kite_mcp::tasks::Session> {
    let rows = store_glue::with(|s| s.list_chats()).unwrap_or_default();
    rows.iter().filter(|c| c.origin.is_some()).take(20).filter_map(|c| task_session(c.id).ok()).collect()
}

/// `session_steer` (`queue`: `session_queue`): as the user's message in that chat would.
pub fn task_message(id: i64, message: String, queue: bool) -> anyhow::Result<()> {
    task_session(id)?;
    if queue && SESSIONS.queue(id, message.clone()).is_some() {
        publish();
        return Ok(());
    }
    send_to(id, message, Vec::new(), String::new());
    Ok(())
}

/// An agent event of chat `chat` (None: its process ended), on any thread.
fn deliver(chat: i64, mut event: Option<Event>) {
    // Even malformed secure-input arguments from an agent must not enter history or the timeline.
    if let Some(Event::ToolCall { name, input, .. }) = &mut event {
        if short_tool(name) == "secure_input" {
            *input = json!({"action":"Private input"});
        }
    }
    // Here, not on the main thread: the step is there before kite-mcp pictures it.
    if let Some(Event::ToolCall { name, input, .. }) = &event {
        crate::timeline::record(chat, name, &summary(input));
    }
    let streaming = matches!(event, Some(Event::Text(_)));
    main_thread::run(move || {
        let mut saved_reply = false;
        // More after a Done (a steer started another turn) for a chat that was put away.
        if event.is_some() && with(|st| st.chats.contains_key(&chat)) == Some(false) && SESSIONS.working(chat) {
            load_chat(chat);
        }
        with(|st| {
            let Some(c) = st.chats.get_mut(&chat) else { return };
            if matches!(event, Some(Event::Text(_) | Event::ToolCall { .. } | Event::ToolResult { .. })) && c.status != "working" {
                c.status = "working";
            }
            let next = &mut st.next_msg;
            let mut ended = false;
            match event {
                Some(Event::Text(t)) => match c.messages.last_mut() {
                    Some(m) if m.role == "assistant" && m.streaming == Some(true) => m.text.push_str(&t),
                    _ => {
                        c.push(next, Msg { role: "assistant".into(), text: t, streaming: Some(true), ..Default::default() });
                    }
                },
                Some(Event::Thinking(_)) | Some(Event::Permission { .. }) => {}
                Some(Event::Model(m)) => {
                    st.models_used.insert(chat, m);
                }
                Some(Event::ToolCall { id, name, input, parent }) => {
                    c.agent_tab = steer::agent_tab(&input).or(c.agent_tab);
                    // A call of Claude Code's own subagent: listed under its `Agent` call, not as a row of its own.
                    if let Some(m) = parent.and_then(|p| c.calls.get(&p).copied()).and_then(|i| c.messages.get_mut(i)) {
                        m.calls.get_or_insert_default().push(json!({"tool": short_tool(&name), "text": summary(&input)}));
                        return;
                    }
                    let text = summary(&input);
                    let detail = serde_json::to_string_pretty(&input).unwrap_or_default();
                    let tool = Some(short_tool(&name).to_string());
                    let kind = Some(step_kind(&name).to_string());
                    let i = c.push(next, Msg { role: "tool".into(), text, tool, detail: Some(detail), kind, ..Default::default() });
                    c.calls.insert(id, i);
                }
                Some(Event::ToolResult { id, output, is_error }) => {
                    c.agent_tab = steer::opened_tab(&output).or(c.agent_tab);
                    if let Some(m) = c.calls.get(&id).and_then(|&i| c.messages.get_mut(i)) {
                        if m.tool.as_deref() == Some("secure_input") {
                            m.detail = None;
                            m.text = if is_error { "Private input unavailable" } else { "Private input request ended" }.into();
                            return;
                        }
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
                    ended = true;
                }
                None => ended = true,
            }
            if ended {
                questions::cancel(&[chat]);
                c.ended_at = Some(now_ms());
                c.end_stream();
                if c.status == "working" {
                    c.status = "idle";
                }
                saved_reply = c.saved < c.messages.len();
                c.persist();
                memory::turn_ended(chat);
                st.tidy();
            }
        });
        if saved_reply {
            publish_chats();
        }
        if streaming {
            publish_soon();
        } else {
            publish();
        }
    });
}

thread_local! {
    static PUBLISH_PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A streamed token: publish at most every 50 ms. Any other event publishes at once.
fn publish_soon() {
    if PUBLISH_PENDING.replace(true) {
        return;
    }
    crate::engine::run_after(Duration::from_millis(50), || {
        PUBLISH_PENDING.set(false);
        publish();
    });
}

/// `take_over`: stop the open chat's agent (the conversation stays resumable) and give the user its tab.
fn take_over() {
    stop_agent();
    let tab = with(|st| {
        let c = st.open_chat()?;
        c.taken_over = true;
        c.agent_tab
    })
    .flatten();
    if let Some(tab) = tab {
        crate::activity::drop_cursor(tab);
        tabs::with(|t| {
            t.select(tab);
            t.focus_page();
        });
    }
    publish();
}

/// `hand_back`: the agent continues, told what the user did meanwhile.
fn hand_back(note: &str) {
    with(|st| st.open_chat().map(|c| c.taken_over = false));
    send_message(steer::hand_back_prompt(note));
}

/// The folder a message would run in: the open chat's, else the next new chat's.
pub fn chat_cwd() -> PathBuf {
    with(|st| st.open_chat().map(|c| c.cwd.clone()).or(st.next_cwd.clone()))
        .flatten()
        .or_else(projects::default_cwd)
        .unwrap_or_else(default_cwd)
}

/// A new open chat Kite answers itself (a one-shot run, composer.rs's selection actions): the user's message is
/// shown with its chip, and the chat works until `local_reply`. Follow-ups go to the chat's agent as usual.
pub fn local_chat(title: &str, text: String, chip: Json) -> Option<i64> {
    let agent = with(|st| st.open_chat().map(|c| c.agent.clone())).flatten().unwrap_or("claude-code".into());
    new_chat(agent, None);
    let id = with(|st| {
        let c = st.chats.get_mut(&st.open?)?;
        c.title = clip(title, 60);
        c.status = "working";
        c.push(&mut st.next_msg, Msg { role: "user".into(), text, context: Some(vec![chip]), ..Default::default() });
        store_glue::with(|s| s.update_chat(c.id, &c.title, &c.cwd.to_string_lossy()));
        c.persist();
        Some(c.id)
    })
    .flatten();
    publish();
    publish_chats();
    id
}

/// The answer (or error) of a `local_chat`.
pub fn local_reply(chat: i64, reply: anyhow::Result<String>) {
    let m = match reply {
        Ok(text) => Msg { role: "assistant".into(), math: Some(rich::math_spans(&text)).filter(|m| !m.is_empty()), text, ..Default::default() },
        Err(e) => Msg { role: "error".into(), text: format!("{e:#}"), ..Default::default() },
    };
    let shown = with(|st| {
        let c = st.chats.get_mut(&chat)?;
        c.push(&mut st.next_msg, m.clone());
        c.status = "idle";
        c.persist();
        Some(())
    })
    .flatten();
    match shown {
        Some(()) => publish(),
        None => {
            store_glue::with(|s| s.add_message(chat, &m.role, &serde_json::to_value(&m)?));
        }
    }
    publish_chats();
}

/// A `show` block (or an automation proposal) into a chat: in memory when loaded, else straight to kite.db.
pub fn add_block(chat: i64, block: Json) {
    let added = with(|st| {
        let c = st.chats.get_mut(&chat)?;
        c.push(&mut st.next_msg, Msg { role: "assistant".into(), blocks: Some(vec![block.clone()]), ..Default::default() });
        if !SESSIONS.working(chat) {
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

/// An agent for one-shot jobs (page summaries, memory, tidy tabs): its id and name, and what starts it.
#[derive(Clone)]
pub struct OneShotAgent {
    pub id: String,
    pub name: String,
    pub kind: AgentKind,
    pub api_key: Option<String>,
    pub model: Option<String>,
}

/// The installed agents that are not signed out, cheapest first: Claude Code (haiku), Codex (a mini model), the
/// providers, ACP agents. One-shot jobs and `run_task` try the next one when the first fails.
pub fn one_shot_agents() -> Vec<OneShotAgent> {
    with(|st| {
        let usable: Vec<&Installed> = st.agents.iter().filter(|i| i.signed_in != Some(false)).collect();
        let mut out = Vec::new();
        if usable.iter().any(|i| i.kind == AgentKind::ClaudeCode) {
            out.push(OneShotAgent { id: "claude-code".into(), name: "Claude Code".into(), kind: AgentKind::ClaudeCode, api_key: None, model: Some("claude-haiku-5-5".into()) });
        }
        if usable.iter().any(|i| i.kind == AgentKind::Codex) {
            let mini = st.codex_models.iter().map(|(m, _)| &m.id).find(|m| m.contains("mini")).cloned();
            out.push(OneShotAgent { id: "codex".into(), name: "Codex".into(), kind: AgentKind::Codex, api_key: None, model: mini });
        }
        for p in providers::load() {
            let api_key = providers::key_for(&p);
            out.push(OneShotAgent { id: format!("openai:{}", p.name), name: p.name, kind: AgentKind::OpenAi { base_url: p.base_url, model: p.model }, api_key, model: None });
        }
        for i in usable {
            if let AgentKind::Acp { name, .. } = &i.kind {
                out.push(OneShotAgent { id: agent_id(&i.kind), name: name.clone(), kind: i.kind.clone(), api_key: None, model: None });
            }
        }
        out
    })
    .unwrap_or_default()
}

/// The cheapest agent for one-shot jobs: (kind, api key, model).
pub fn cheapest_agent() -> Option<(AgentKind, Option<String>, Option<String>)> {
    one_shot_agents().into_iter().next().map(|a| (a.kind, a.api_key, a.model))
}

/// The agent a task that failed with `after` tries next (`kite "task"` without --agent), if any.
pub fn next_agent(after: &str) -> Option<String> {
    one_shot_agents().into_iter().map(|a| a.id).find(|id| id != after)
}

pub fn open_panel() {
    with(|st| st.set_panel(ai::enabled()));
    publish();
}

/// Before the first prompt of every agent process.
pub(crate) const PREAMBLE: &str = "You are running inside Kite, an AI web browser on the user's Mac; the user answers your approvals in Kite.\n\
To look at or change Kite itself (providers, imports from other browsers, settings, status) use the `kite_*` tools and read the `kite` skill first.\n\
Never ask the user to paste API keys or passwords in chat: they go in Kite's Settings.\n\
For parallel work (several agents, subagents, research split in parts) use Kite's subagents: the `kite` MCP \
server's `agents_start` with one self-contained task each, then `agents_wait` for their results. Each runs as its own chat the user \
can watch; tell each to browse with Kite's tools (`open`, `text`) in its own tabs. Never use another subagent tool.\n\n";

/// The browser as the agent should know it, put before each prompt.
pub(crate) fn context(chat: i64) -> String {
    let profile = crate::profiles::of_chat(chat);
    let mut tabs = kite_mcp::tabs_for_prompt(&tabs::SNAPSHOT.lock().unwrap(), &profile);
    tabs.retain(|t| !kite_store::secret_in_url(&t.url));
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
    let lines: Vec<String> = said[said.len().saturating_sub(40)..].iter().map(|m| format!("{}: {}", m.role, clip(&m.text, 1500))).collect();
    format!("<earlier_conversation>\nThis chat continues an earlier conversation. What was said:\n{}\n</earlier_conversation>\n\n", lines.join("\n"))
}

pub(crate) fn agent_kind(agent: &str, agents: &[Installed]) -> anyhow::Result<(AgentKind, Option<String>)> {
    if let Some(name) = agent.strip_prefix("openai:") {
        let p = providers::load().into_iter().find(|p| p.name == name);
        let p = p.ok_or_else(|| anyhow::anyhow!("no provider named {name}"))?;
        let api_key = providers::key_for(&p);
        return Ok((AgentKind::OpenAi { base_url: p.base_url, model: p.model }, api_key));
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

/// One line for a tool row: the command, path or URL it acts on; "" when it names none (the row shows the tool).
pub(crate) fn summary(input: &Json) -> String {
    let value = ["command", "file_path", "path", "url", "pattern", "query", "expression", "ref", "skill", "text", "description"]
        .iter()
        .find_map(|k| input[*k].as_str())
        .or(input["changes"][0]["path"].as_str());
    value.map(|v| clip(v.lines().next().unwrap_or(""), 120)).unwrap_or_default()
}

/// A tool's name as people read it: "mcp__kite__scroll" (Claude, Codex) is "scroll".
pub(crate) fn short_tool(name: &str) -> &str {
    name.strip_prefix("mcp__").and_then(|rest| rest.split_once("__")).map_or(name, |(_, tool)| tool)
}

/// What kind of step a tool call is, for the run's step list (its icon): "read", "search", "browse", "code", "edit",
/// "question" (`ask_user`), "subagents" or "other".
pub(crate) fn step_kind(name: &str) -> &'static str {
    let tool = short_tool(name).to_ascii_lowercase();
    match tool.as_str() {
        "ask_user" | "ask_form" | "secure_input" | "card_add" => "question",
        "cards" => "read",
        "agent" | "task" => "subagents",
        t if t.starts_with("agents_") => "subagents",
        "grep" | "glob" | "search" | "websearch" | "web_search" | "memory_search" | "history_search" | "kite_history_search" => "search",
        "read" | "read_file" | "list" | "ls" | "snapshot" | "text" | "web_read" | "webfetch" | "fetch" | "screenshot" | "network"
        | "board_read" | "project_info" | "history_read" | "notebookread" => "read",
        "write" | "write_file" | "edit" | "edit_file" | "multiedit" | "notebookedit" | "filechange" | "memory_write" => "edit",
        "bash" | "shell" | "commandexecution" | "execute" | "eval" => "code",
        "open" | "navigate" | "click" | "type" | "fill" | "select" | "press" | "hover" | "scroll" | "wait" | "back" | "forward"
        | "tabs" | "request" | "upload" | "autofill" | "new_password" | "autofill_card" | "close" | "dialog" => "browse",
        "sms_codes" | "verify_in_tab" => "read",
        _ => "other",
    }
}

/// A step as one line: "click e12", "scroll".
pub(crate) fn step_line(name: &str, summary: &str) -> String {
    let tool = short_tool(name);
    if summary.is_empty() || summary == tool || summary == name {
        tool.to_string()
    } else {
        format!("{tool} {summary}")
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

/// The UI host. Setting a shared key can run Luau effects that call back into this file at once, so keys are
/// set with this clone, never under `with`.
fn host() -> Option<ScriptHost> {
    with(|st| st.host.clone())
}

/// Set shared keys (contract.luau).
fn set_all(values: Vec<(&str, Json)>) {
    if let Some(host) = host() {
        for (key, value) in values {
            set(&host, key, value);
        }
    }
}

/// Publish a shared key (contract.luau).
pub fn set_shared(key: &str, value: Json) {
    set_all(vec![(key, value)]);
}

/// A shared key's value (main thread), e.g. `kite.agents`; null when unset.
pub fn get_shared(key: &str) -> Json {
    with(|st| serde_json::from_str(&st.host.shared(key, Value::Nil).signal().get().to_json()).unwrap_or(Json::Null)).unwrap_or(Json::Null)
}

/// Register (or with None, drop) an image the UI shows as `host:<name>` (main thread).
pub fn set_image(name: &str, image: Option<std::sync::Arc<zgx::image::ImageData>>) {
    if let Some(host) = host() {
        host.image(name, image);
    }
}

/// `kite.notice`: a toast. `value`: { text, kind }; each gets a new id.
pub fn notice(mut value: Json) {
    value["id"] = json!(with(|st| {
        st.notices += 1;
        st.notices
    }));
    set_shared("kite.notice", value);
}

/// `kite.chat` and `kite.panel`. An approval opens the panel; with no chat
/// open (an outside agent through `kite mcp`) it shows on its own.
pub fn publish() {
    let open = with(|st| st.open).flatten();
    let pending = approvals::pending(open);
    let running = running();
    let values = with(|st| {
        if pending.is_some() && !st.panel {
            st.set_panel(true);
        }
        let chat = match open.and_then(|id| st.chats.get(&id)) {
            Some(c) => {
                let row = store_glue::with(|s| s.chat(c.id));
                let question = questions::pending(c.id);
                let waits = pending.is_some() || question.is_some();
                json!({
                    "id": c.id,
                    "title": c.title,
                    "agent": c.agent,
                    "cwd": c.cwd.to_string_lossy(),
                    "model": st.chat_models.get(&c.id),
                    "effort": st.chat_efforts.get(&c.id),
                    "model_used": st.models_used.get(&c.id),
                    "status": if waits { "waiting" } else { orchestra::status(c.id).unwrap_or(c.status) },
                    "messages": c.messages,
                    "pending": pending,
                    "question": question,
                    "run": run(c),
                    "temporary": row.as_ref().is_some_and(|r| r.temporary),
                    "personalization": !st.plain.contains(&c.id),
                    "project": row.as_ref().and_then(|r| r.project_id),
                    "parent": row.as_ref().and_then(|r| r.parent_id),
                    "children": orchestra::children(c.id),
                    "taken_over": c.taken_over,
                    "profile": crate::profiles::of_chat(c.id),
                    "remember": memory::remembers(c.id),
                    "origin": row.as_ref().and_then(|r| r.origin.clone()),
                    "full_access": approvals::full_access(c.id),
                    "chat_full_access": approvals::chat_full_access(c.id),
                    "queue": SESSIONS.queued(c.id).into_iter().map(|(id, text)| json!({"id": id, "text": text})).collect::<Vec<_>>(),
                })
            }
            None if pending.is_some() => json!({
                "id": 0, "title": "Approval", "agent": "external", "cwd": "", "status": "waiting",
                "messages": [], "pending": pending,
            }),
            None => Json::Null,
        };
        vec![
            ("kite.chat", chat),
            ("kite.panel", json!(st.panel && ai::enabled())),
            ("kite.running", running),
            ("kite.pending_count", json!(approvals::count())),
        ]
    });
    set_all(values.unwrap_or_default());
    crate::activity::changed();
}

/// A chat's status for the Activity view: "waiting" (an approval), "working" or "idle".
pub fn status_of(chat: i64) -> &'static str {
    if approvals::waiting(chat) || questions::waiting(chat) {
        "waiting"
    } else if SESSIONS.working(chat) || orchestra::status(chat) == Some("working") {
        "working"
    } else {
        "idle"
    }
}

/// `kite.chat.run`: the turn's start and end (unix ms) and what it does now: its last step, one line ("open
/// https://…"), or "" before the first. Null before a turn ran since the chat was loaded.
fn run(c: &Chat) -> Json {
    let Some(started) = c.started_at else { return Json::Null };
    let turn = c.messages.iter().rposition(|m| m.role == "user" && m.steer != Some(true)).map_or(0, |i| i + 1);
    let last = c.messages[turn.min(c.messages.len())..].iter().rev().find(|m| m.role == "tool");
    let activity = last.map(|m| step_line(m.tool.as_deref().unwrap_or(""), &m.text)).unwrap_or_default();
    json!({"started_at": started, "ended_at": c.ended_at, "activity": activity})
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Chats whose agent works now, subagents included.
pub fn busy_chats() -> Vec<i64> {
    let mut ids = SESSIONS.running();
    ids.extend(orchestra::working());
    ids
}

/// The tabs the user took over from an agent (`take_over`) and has not handed back.
pub fn taken_over_tabs() -> Vec<u64> {
    with(|st| st.chats.values().filter(|c| c.taken_over).filter_map(|c| c.agent_tab).collect()).unwrap_or_default()
}

/// `kite.running`: chats whose agent works or waits for an approval, subagents included.
fn running() -> Json {
    let mut ids = SESSIONS.running();
    ids.extend(orchestra::working());
    ids.extend(crate::automations::running_chats());
    let list: Vec<Json> = ids
        .into_iter()
        .filter_map(|id| {
            let row = store_glue::with(|s| s.chat(id))?;
            let question = questions::waiting(id);
            let pending = approvals::waiting(id);
            Some(json!({
                "chat": id,
                "title": row.title,
                "agent": row.agent,
                "status": if pending || question { "waiting" } else { "working" },
                "pending_approval": pending,
                "question": question,
                "profile": crate::profiles::of_chat(id),
                "origin": row.origin,
            }))
        })
        .collect();
    Json::Array(list)
}

/// `kite.chats`, by latest activity, including replies in older conversations.
pub fn publish_chats() {
    let list = store_glue::with(|s| s.chat_history()).unwrap_or_default();
    // The newest chats carry the first lines of the agent's answer (the history's hover card).
    let list: Vec<Json> = list
        .iter()
        .enumerate()
        .map(|(i, (c, last))| {
            let preview = if i < 60 { store_glue::with(|s| s.chat_preview(c.id)).flatten().map(|t| clip(&t, 240)) } else { None };
            json!({"id": c.id, "title": c.title, "agent": c.agent, "updated": last.unwrap_or(c.created_at),
                   "draft": last.is_none() && c.title == "New chat", "project": c.project_id, "parent": c.parent_id,
                   "origin": c.origin, "preview": preview, "archived": c.archived})
        })
        .collect();
    set_shared("kite.chats", Json::Array(list));
}

/// The models (default first) and efforts agent `agent` (AgentInfo.id) offers: its `kite.agents[]` `models` and
/// `efforts`.
fn offer_for(st: &State, agent: &str) -> (Vec<AgentModel>, Vec<String>) {
    if let Some(name) = agent.strip_prefix("openai:") {
        return (providers::models(name), Vec::new());
    }
    match st.agents.iter().find(|i| agent_id(&i.kind) == agent).map(|i| &i.kind) {
        Some(kind @ AgentKind::ClaudeCode) => (
            kite_agents::CLAUDE_MODELS.iter().map(|(id, name)| AgentModel { id: id.to_string(), name: name.to_string() }).collect(),
            kite_agents::efforts(kind).iter().map(|e| e.to_string()).collect(),
        ),
        // The default row supplies the agent-wide fallback. Individual choices use efforts_for.
        Some(AgentKind::Codex) => (
            st.codex_models.iter().map(|(m, _)| m.clone()).collect(),
            st.codex_models.first().map(|(_, e)| e.clone()).unwrap_or_default(),
        ),
        Some(AgentKind::Acp { .. }) => st.acp_offers.get(agent).map(|(_, o)| (o.models.clone(), o.efforts.clone())).unwrap_or_default(),
        _ => Default::default(),
    }
}

fn efforts_for(st: &State, agent: &str, model: Option<&str>) -> Vec<String> {
    if agent == "codex" {
        if let Some(id) = model {
            return st.codex_models.iter().find(|(m, _)| m.id == id).map(|(_, levels)| levels.clone()).unwrap_or_default();
        }
    }
    offer_for(st, agent).1
}

/// `model` (None: the agent's default) is one agent `agent` offers; else a notice says it is not.
fn offered(agent: &str, model: Option<&str>) -> bool {
    let Some(m) = model else { return true };
    if with(|st| offer_for(st, agent).0.iter().any(|o| o.id == m)) == Some(true) {
        return true;
    }
    let name = match agent {
        "claude-code" => "Claude Code",
        "codex" => "Codex",
        "acp:agy" => "Antigravity",
        a => a.split_once(':').map_or(a, |(_, n)| n),
    };
    notice(json!({"text": format!("{name} no longer offers {m}"), "kind": "info"}));
    false
}

/// D4: ask each ACP agent what it offers (models, efforts) at launch and again when that is older than 10 minutes,
/// each on its own thread; `kite.agents` shows it when it comes. A failed probe keeps the older offer.
fn probe_acp_agents() {
    if !ai::enabled() {
        return;
    }
    let due: Vec<AgentKind> = with(|st| {
        let mut due = Vec::new();
        for i in st.agents.iter().filter(|i| matches!(i.kind, AgentKind::Acp { .. })) {
            let id = agent_id(&i.kind);
            if st.acp_offers.get(&id).is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(600)) {
                continue;
            }
            // Asked now: not again while this probe runs.
            let offer = st.acp_offers.remove(&id).map(|(_, o)| o).unwrap_or_default();
            st.acp_offers.insert(id, (Instant::now(), offer));
            due.push(i.kind.clone());
        }
        due
    })
    .unwrap_or_default();
    for kind in due {
        std::thread::spawn(move || {
            let AgentKind::Acp { name, command } = &kind else { return };
            let result = kite_agents::acp_offer(name, command);
            if let Err(e) = &result {
                eprintln!("kite: {name} models: {e:#}");
                if name != "agy" || !e.to_string().contains("Authentication required.") {
                    return; // Offline is not signed out. Keep the last offer and status.
                }
            }
            main_thread::run(move || {
                with(|st| {
                    let id = agent_id(&kind);
                    if id == "acp:agy" {
                        if let Some(i) = st.agents.iter_mut().find(|i| i.kind == kind) {
                            i.signed_in = Some(result.is_ok());
                        }
                    }
                    if let Ok(offer) = result {
                        st.acp_offers.insert(id, (Instant::now(), offer));
                    }
                });
                publish_settings();
            });
        });
    }
}

/// Publish cached settings. Only launch and opening a picker should start ACP processes.
pub fn publish_settings() {
    let providers = providers::load();
    let agents = with(|st| {
        st
            .agents
            .iter()
            .map(|i| {
                let (name, kind) = match &i.kind {
                    AgentKind::ClaudeCode => ("Claude Code".to_string(), "claude"),
                    AgentKind::Codex => ("Codex".to_string(), "codex"),
                    AgentKind::Acp { name, .. } if name == "agy" => ("Antigravity".into(), "acp"),
                    AgentKind::Acp { name, .. } => (name.clone(), "acp"),
                    AgentKind::OpenAi { .. } => (String::new(), "openai"),
                };
                let (models, efforts) = offer_for(st, &agent_id(&i.kind));
                let mut row = json!({"id": agent_id(&i.kind), "name": name, "version": i.version, "signed_in": i.signed_in, "kind": kind,
                                     "models": models, "efforts": efforts});
                if i.kind == AgentKind::Codex {
                    let levels: HashMap<_, _> = st.codex_models.iter().map(|(model, levels)| (&model.id, levels)).collect();
                    row["efforts_by_model"] = json!(levels);
                }
                row
            })
            .collect::<Vec<Json>>()
    });
    let mut agents = agents.unwrap_or_default();
    agents.extend(providers.iter().map(|p| {
        json!({"id": format!("openai:{}", p.name), "name": p.name, "version": p.model, "kind": "openai", "models": providers::models(&p.name), "efforts": []})
    }));
    let ids: Vec<String> = agents.iter().filter_map(|a| a["id"].as_str().map(String::from)).collect();
    let list: Vec<Json> = providers
        .iter()
        .map(|p| json!({"name": p.name, "base_url": p.base_url, "model": p.model, "has_key": providers::key(&p.name).is_some(),
                        "models": providers::models(&p.name), "listed": providers::listed(&p.name)}))
        .collect();
    set_all(vec![
        ("kite.agents", Json::Array(agents)),
        ("kite.providers", Json::Array(list)),
        ("kite.write_in_project", json!(approvals::write_in_project())),
        ("kite.permission_mode", json!(approvals::permission_mode())),
        ("kite.cli_full_access", json!(cli_full_access())),
        ("kite.cli_installed", json!(external::cli_installed())),
        ("kite.loadouts", json!(loadouts::load(&ids))),
    ]);
}

/// Settings > Permissions "Allow CLI to request Full Access" (off by default): `kite run --permission full-access`.
pub fn cli_full_access() -> bool {
    crate::prefs::get("cli_full_access") == json!(true)
}

/// NSOpenPanel for a folder (main thread).
pub fn choose_folder() -> Option<PathBuf> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_have_kinds() {
        let kinds: Vec<&str> = ["mcp__kite__ask_user", "Read", "mcp__kite__open", "Bash", "Grep", "Edit", "mcp__kite__agents_start", "Thinking"]
            .iter()
            .map(|t| step_kind(t))
            .collect();
        assert_eq!(kinds, ["question", "read", "browse", "code", "search", "edit", "subagents", "other"]);
    }

    #[test]
    fn the_run_says_its_last_step() {
        let mut c = Chat::new(1, "t".into(), "codex".into(), PathBuf::from("/tmp"));
        assert_eq!(run(&c), Json::Null, "no turn ran yet");
        c.started_at = Some(1000);
        let msg = |role: &str, tool: Option<&str>, text: &str| Msg { role: role.into(), tool: tool.map(String::from), text: text.into(), ..Default::default() };
        c.messages = vec![msg("user", None, "a"), msg("tool", Some("open"), "https://a.com"), msg("user", None, "b")];
        assert_eq!(run(&c)["activity"], "", "the last turn has no step yet");
        c.messages.push(msg("tool", Some("click"), "e12"));
        c.messages.push(msg("assistant", None, "done"));
        assert_eq!(run(&c), json!({"started_at": 1000, "ended_at": null, "activity": "click e12"}));
    }

    #[test]
    fn reopened_chat_has_its_whole_history() {
        let rows = vec![
            json!({"role": "user", "text": "Find flights", "context": [{"kind": "tab", "title": "Google"}]}),
            json!({"role": "tool", "text": "open", "tool": "mcp__kite__open", "detail": "url: x"}),
            json!({"role": "assistant", "text": "TAP, €182", "streaming": true}),
            json!({"role": "error", "text": "rate limit"}),
            json!({"role": "user", "text": "and hotels", "steer": true}),
        ];
        let mut next = 40;
        let msgs = saved_messages(rows.into_iter(), &mut next);
        let roles: Vec<&str> = msgs.iter().map(|m| m.role.as_str()).collect();
        assert_eq!(roles, ["user", "tool", "assistant", "error", "user"]);
        assert_eq!(msgs.iter().map(|m| m.id).collect::<Vec<_>>(), [40, 41, 42, 43, 44]);
        assert_eq!(next, 45);
        assert!(msgs.iter().all(|m| m.streaming.is_none()), "nothing streams after a reopen");
        assert_eq!(msgs[1].tool.as_deref(), Some("mcp__kite__open"));
        assert_eq!(msgs[4].steer, Some(true));
        assert!(msgs[0].context.is_some());
    }
}
