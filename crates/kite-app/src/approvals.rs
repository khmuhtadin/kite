//! The one approval path. Every action an agent wants to take (Claude's
//! `approve` tool, kite-mcp's browser checks, Codex/ACP/OpenAI permission
//! events) comes here: kite-perm's Policy decides; Allow runs, Deny refuses,
//! Ask queues a card for the asking chat and blocks the calling (worker)
//! thread until `answer` is called. A chat's card shows when that chat is open
//! (`kite.chat.pending`); `kite.pending_count` counts them all. Never call
//! `check` on the main thread.
use crate::{agent_runner, main_thread, store_glue};
use kite_perm::{Action, Category, Decision, Mode, Policy, Scope};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, LazyLock, Mutex,
    },
};

static POLICY: LazyLock<Mutex<Policy>> = LazyLock::new(|| Mutex::new(Policy::load(&rules_path()).unwrap_or_default()));
static WAITING: Mutex<Vec<Waiting>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct Waiting {
    id: String,
    /// The asking chat; None: an agent from outside Kite.
    chat: Option<i64>,
    action: Action,
    card: Value,
    answer: mpsc::Sender<bool>,
}

fn rules_path() -> PathBuf {
    crate::data_dir().join("rules.json")
}

/// Blocks until the user answers when the policy says Ask.
pub fn check(chat: Option<i64>, action: Action) -> bool {
    let (category, decision) = POLICY.lock().unwrap().decide(&action);
    match decision {
        Decision::Allow => true,
        Decision::Deny => false,
        Decision::Ask => ask(chat, action, category),
    }
}

fn ask(chat: Option<i64>, action: Action, category: Category) -> bool {
    let id = format!("a{}", NEXT_ID.fetch_add(1, Ordering::Relaxed));
    let card = kite_perm::describe(&action);
    let card = json!({
        "id": id,
        "category": category,
        "headline": card.headline,
        "rows": card.rows.iter().map(|(label, value)| json!({"label": label, "value": value})).collect::<Vec<_>>(),
        "rememberable": Policy::rememberable(&action),
    });
    eprintln!("kite: approval {id}: {}", card["headline"]);
    let (tx, rx) = mpsc::channel();
    WAITING.lock().unwrap().push(Waiting { id, chat, action, card, answer: tx });
    main_thread::run(agent_runner::publish);
    rx.recv().unwrap_or(false)
}

/// The card to show in chat `open` (None: no chat open): its oldest, or an outside agent's.
pub fn pending(open: Option<i64>) -> Option<Value> {
    WAITING.lock().unwrap().iter().find(|w| w.chat == open || w.chat.is_none()).map(|w| w.card.clone())
}

/// Whether chat `chat` waits for an answer.
pub fn waiting(chat: i64) -> bool {
    WAITING.lock().unwrap().iter().any(|w| w.chat == Some(chat))
}

/// `kite.pending_count`: cards waiting in every chat.
pub fn count() -> usize {
    WAITING.lock().unwrap().len()
}

/// The user's answer (main thread). `remember`: "session" | "project".
pub fn answer(id: &str, allow: bool, remember: Option<&str>) {
    let mut waiting = WAITING.lock().unwrap();
    let Some(index) = waiting.iter().position(|w| w.id == id) else { return };
    let w = waiting.remove(index);
    let scope = match remember {
        Some("session") => Scope::Session,
        Some("project") => Scope::Project,
        _ => Scope::Once,
    };
    let mut policy = POLICY.lock().unwrap();
    policy.remember(&w.action, allow, scope);
    if scope == Scope::Project {
        if let Err(e) = policy.save(&rules_path()) {
            eprintln!("kite: rules.json: {e:#}");
        }
    }
    let _ = w.answer.send(allow);
    // A remembered answer may settle others that wait.
    waiting.retain(|w| match policy.decide(&w.action).1 {
        Decision::Ask => true,
        d => {
            let _ = w.answer.send(d == Decision::Allow);
            false
        }
    });
}

/// Refuse what `chats` still wait for (they were stopped).
pub fn deny(chats: &[i64]) {
    WAITING.lock().unwrap().retain(|w| match w.chat {
        Some(c) if chats.contains(&c) => {
            let _ = w.answer.send(false);
            false
        }
        _ => true,
    });
}

/// Refuse everything still waiting (Kite quits).
pub fn deny_all() {
    for w in WAITING.lock().unwrap().drain(..) {
        let _ = w.answer.send(false);
    }
}

pub fn write_in_project() -> &'static str {
    match POLICY.lock().unwrap().write_in_project {
        Decision::Ask => "ask",
        _ => "allow",
    }
}

pub fn set_write_in_project(value: &str) {
    let mut policy = POLICY.lock().unwrap();
    policy.write_in_project = if value == "ask" { Decision::Ask } else { Decision::Allow };
    if let Err(e) = policy.save(&rules_path()) {
        eprintln!("kite: rules.json: {e:#}");
    }
}

pub fn permission_mode() -> &'static str {
    match POLICY.lock().unwrap().mode {
        Mode::Full => "full",
        Mode::Guard => "guard",
    }
}

/// Applies at once: `check` reads the live policy. Going Full allows every card still waiting.
/// Codex's sandbox follows at its next session (codex::thread_params).
pub fn set_permission_mode(value: &str) {
    let mode = if value == "full" { Mode::Full } else { Mode::Guard };
    {
        let mut policy = POLICY.lock().unwrap();
        policy.mode = mode;
        if let Err(e) = policy.save(&rules_path()) {
            eprintln!("kite: rules.json: {e:#}");
        }
    }
    if mode == Mode::Full {
        eprintln!("kite: permission mode FULL ACCESS: every agent action is allowed without asking");
        for w in WAITING.lock().unwrap().drain(..) {
            let _ = w.answer.send(true);
        }
    } else {
        eprintln!("kite: permission mode guard");
    }
}

/// kite-mcp's approver: Claude's `approve` tool and every browser tool call. The project is the
/// folder of the chat the agent was started for (`?chat=<id>` on its MCP url); an agent from outside
/// Kite has none, so everything it does in files counts as outside.
pub struct KiteApprover;

impl kite_mcp::Approver for KiteApprover {
    fn approve(&self, chat: Option<&str>, mut a: Action) -> bool {
        let id = chat.and_then(|c| c.parse::<i64>().ok());
        a.agent = crate::orchestra::label(id, &a.agent);
        a.project_root = id.and_then(|id| store_glue::with(|s| s.chat(id))).map(|row| PathBuf::from(row.cwd));
        check(id, a)
    }
}
