//! The one approval path. Every action an agent wants to take (Claude's
//! `approve` tool, kite-mcp's browser checks, Codex/ACP/OpenAI permission
//! events) comes here: kite-perm's Policy decides; Allow runs, Deny refuses,
//! Ask queues a card for the asking chat and blocks the calling (worker)
//! thread until `answer` is called. A chat's card shows when that chat is open
//! (`kite.chat.pending`); `kite.pending_count` counts them all. Never call
//! `check` on the main thread.
mod full_latch;
use crate::{agent_runner, appearance, approval_edits, click_preview, main_thread, store_glue};
use kite_perm::{Action, Category, Check, Decision, Mode, Policy, Scope};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, LazyLock, Mutex,
    },
};

static POLICY: LazyLock<Mutex<Policy>> = LazyLock::new(|| {
    Mutex::new(FULL_ACCESS.load_policy(&rules_path(), agent_runner::cli_full_access()))
});
static WAITING: Mutex<Vec<Waiting>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
/// Chats the CLI started with `--permission full-access` (tasks.rs): nothing they do is asked. Until Kite quits.
static FULL_CHATS: Mutex<Vec<i64>> = Mutex::new(Vec::new());
/// A process launched with broad access can outlive a change back to Guard.
static FULL_ACCESS: full_latch::FullAccessLatch = full_latch::FullAccessLatch::new();

pub fn set_full_access(chat: i64) {
    FULL_ACCESS.observe(true);
    eprintln!("kite: chat {chat} runs with FULL ACCESS (asked for by the CLI)");
    FULL_CHATS.lock().unwrap().push(chat);
}

/// The composer's confirmation toggle: Full Access for this chat only (on), or asking again (off). Until Kite quits.
pub fn set_chat_full_access(chat: i64, on: bool) {
    FULL_ACCESS.observe(on);
    let mut list = FULL_CHATS.lock().unwrap();
    list.retain(|c| *c != chat);
    if on {
        eprintln!("kite: chat {chat} runs with FULL ACCESS (the composer's toggle)");
        list.push(chat);
    }
}

/// Whether `chat` itself skips confirmations (the toggle or the CLI), apart from the global mode.
pub fn chat_full_access(chat: i64) -> bool {
    FULL_CHATS.lock().unwrap().contains(&chat)
}

/// Whether nothing `chat` does is asked: the Full Access mode, or a chat the CLI started that way.
pub fn full_access(chat: i64) -> bool {
    permission_mode() == "full" || FULL_CHATS.lock().unwrap().contains(&chat)
}

/// Snapshot and latch the grant before it leaves Kite in a SessionConfig.
/// Subagents and automations still follow only the global mode.
pub fn launch_full_access(chat: Option<i64>) -> bool {
    FULL_ACCESS.observe(match chat {
        Some(id) => full_access(id),
        None => permission_mode() == "full",
    })
}

pub fn set_cli_full_access(enabled: bool) {
    // The CLI preference might be changed before the lazy policy is loaded.
    FULL_ACCESS.observe(enabled || agent_runner::cli_full_access());
    crate::prefs::set("cli_full_access", json!(enabled));
}

/// Trusted input is not available alongside processes granted Full Access. An
/// already-running process does not necessarily adopt a stricter setting, so
/// require a Guard-mode relaunch rather than treating a toggle as revocation.
pub fn ensure_secure_input_allowed() -> anyhow::Result<()> {
    anyhow::ensure!(
        std::env::var_os("KITE_DEBUG").is_none() && std::env::var_os("KITE_DATA_DIR").is_none(),
        "Secure input requires a regular Kite session."
    );
    let broad = permission_mode() == "full" || crate::agent_runner::cli_full_access();
    FULL_ACCESS.observe(broad);
    anyhow::ensure!(
        !FULL_ACCESS.used(),
        "Secure input needs Guard mode. Turn off Full Access and restart Kite."
    );
    Ok(())
}

struct Waiting {
    id: String,
    /// The asking chat; None: an agent from outside Kite.
    chat: Option<i64>,
    action: Action,
    card: Value,
    /// Rows may be edited (approval_edits); the answer then carries the edited args.
    editable: bool,
    /// The args to run with, or None: denied.
    answer: mpsc::Sender<Option<Value>>,
}

fn rules_path() -> PathBuf {
    crate::data_dir().join("rules.json")
}

/// Blocks until the user answers when the policy says Ask.
pub fn check(chat: Option<i64>, action: Action) -> bool {
    check_edit(chat, action, false).is_some()
}

/// `check`, returning the args to run with (the user may edit them when `editable`). None: denied.
/// A `preview` arg (kite-mcp's JPEG of the target) is taken out and shown on the card.
pub fn check_edit(chat: Option<i64>, mut action: Action, editable: bool) -> Option<Value> {
    let preview = action.args.as_object_mut().and_then(|o| o.remove("preview")).and_then(|v| v.as_str().map(String::from));
    let (category, decision) = POLICY.lock().unwrap().decide(&action);
    if crate::assistant::refuses(category) {
        return None;
    }
    if chat.is_some_and(|c| FULL_CHATS.lock().unwrap().contains(&c)) {
        return Some(action.args);
    }
    match decision {
        Decision::Allow => Some(action.args),
        Decision::Deny => None,
        Decision::Ask => ask(chat, action, category, editable, preview),
    }
}

fn ask(chat: Option<i64>, action: Action, category: Category, editable: bool, preview: Option<String>) -> Option<Value> {
    let id = format!("a{}", NEXT_ID.fetch_add(1, Ordering::Relaxed));
    let card = kite_perm::describe(&action);
    let card = json!({
        "id": id,
        "category": category,
        "headline": card.headline,
        "rows": card.rows.iter().map(|(label, value)| json!({"label": label, "value": value})).collect::<Vec<_>>(),
        // An outside client's yes is kept for the session whatever is picked: the card has no session/project choice.
        "rememberable": category != Category::Tasks && Policy::rememberable(&action),
    });
    let mut card = card;
    approval_edits::extend(&mut card, &action, editable);
    if preview.is_some() {
        card["preview"] = json!(format!("host:preview_{id}"));
        card["target"] = action.args["label"].clone();
    }
    eprintln!("kite: approval {id}: {}", card["headline"]);
    let headline = card["headline"].as_str().unwrap_or("").to_string();
    let (tx, rx) = mpsc::channel();
    WAITING.lock().unwrap().push(Waiting { id: id.clone(), chat, action, card, editable, answer: tx });
    main_thread::run(move || {
        if let Some(jpeg) = preview {
            click_preview::show(&id, &jpeg);
        }
        agent_runner::publish();
        crate::notify::post("An agent is waiting for your approval", &headline, chat);
    });
    rx.recv().unwrap_or(None)
}

/// The card to show in chat `open` (None: no chat open): its oldest, or an outside agent's.
pub fn pending(open: Option<i64>) -> Option<Value> {
    WAITING.lock().unwrap().iter().find(|w| w.chat == open || w.chat.is_none()).map(|w| w.card.clone())
}

/// Whether chat `chat` waits for an answer.
pub fn waiting(chat: i64) -> bool {
    WAITING.lock().unwrap().iter().any(|w| w.chat == Some(chat))
}

/// The headline of the card chat `chat` waits on.
pub fn waiting_headline(chat: i64) -> Option<String> {
    WAITING.lock().unwrap().iter().find(|w| w.chat == Some(chat)).and_then(|w| w.card["headline"].as_str().map(String::from))
}

/// `kite.pending_count`: cards waiting in every chat.
pub fn count() -> usize {
    WAITING.lock().unwrap().len()
}

/// The user's answer (main thread). `remember`: "session" | "project". `edits`: { row key = value }
/// for editable rows; `to_bin`: run a plain `rm` as a move to Kite's Bin.
pub fn answer(id: &str, allow: bool, remember: Option<&str>, edits: &Value, to_bin: bool) {
    let mut waiting = WAITING.lock().unwrap();
    let Some(index) = waiting.iter().position(|w| w.id == id) else { return };
    let w = waiting.remove(index);
    click_preview::clear(&w.id);
    let args = if allow { approval_edits::apply(&w.action, w.editable, edits, to_bin) } else { None };
    let allow = args.is_some();
    let picked = match remember {
        Some("session") => Scope::Session,
        Some("project") => Scope::Project,
        _ => Scope::Once,
    };
    let mut policy = POLICY.lock().unwrap();
    let scope = policy.answer_scope(&w.action, allow, picked);
    policy.remember(&w.action, allow, scope);
    if scope == Scope::Project {
        if let Err(e) = policy.save(&rules_path()) {
            eprintln!("kite: rules.json: {e:#}");
        }
        agent_runner::set_shared("kite.remembered", remembered_list(&policy));
    }
    let _ = w.answer.send(args);
    // A remembered answer may settle others that wait.
    waiting.retain(|w| match policy.decide(&w.action).1 {
        Decision::Ask => true,
        d => {
            click_preview::clear(&w.id);
            let _ = w.answer.send((d == Decision::Allow).then(|| w.action.args.clone()));
            false
        }
    });
}

/// Refuse what `chats` still wait for (they were stopped).
pub fn deny(chats: &[i64]) {
    WAITING.lock().unwrap().retain(|w| match w.chat {
        Some(c) if chats.contains(&c) => {
            click_preview::clear(&w.id);
            let _ = w.answer.send(None);
            false
        }
        _ => true,
    });
}

/// Refuse everything still waiting (Kite quits).
pub fn deny_all() {
    for w in WAITING.lock().unwrap().drain(..) {
        click_preview::clear(&w.id);
        let _ = w.answer.send(None);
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
    FULL_ACCESS.observe(mode == Mode::Full);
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
            click_preview::clear(&w.id);
            let _ = w.answer.send(Some(w.action.args.clone()));
        }
    } else {
        eprintln!("kite: permission mode guard");
    }
}

/// kite-mcp's approver: Claude's `approve` tool and every browser tool call. The project is the
/// folder of the chat the agent was started for (`?chat=<id>` on its MCP url); an agent from outside
/// Kite has none, so everything it does in files counts as outside.
pub struct KiteApprover;

/// An agent's `autofill`: its card names the login that would be filled (vault.rs), whatever the agent passed.
const LOGIN_TOOLS: &[&str] = &["autofill", "eval", "network", "request"];

/// `eval`, `network` and `request` where a saved password can be on the page get `saved_login` (kite-perm then
/// always asks).
fn mark_login(a: &mut Action) {
    let tool = a.tool.strip_prefix("mcp__kite__").unwrap_or(&a.tool).to_string();
    if !LOGIN_TOOLS.contains(&tool.as_str()) {
        return;
    }
    let Some(args) = a.args.as_object_mut() else { return };
    args.remove("username");
    args.remove("saved_login");
    let url = args.get("url").and_then(Value::as_str).unwrap_or("").to_string();
    if tool == "autofill" {
        let profile = args.get("profile").and_then(Value::as_str).unwrap_or(crate::profiles::DEFAULT);
        if let Some(user) = crate::vault::username_for(&url, profile) {
            args.insert("username".into(), json!(user));
        }
    } else if matches!(tool.as_str(), "eval" | "network" | "request") && crate::vault::guarded(&url) {
        args.insert("saved_login".into(), json!(true));
    }
}

/// `autofill_card`: its card names the saved card (name, brand and last 4 digits, expiry) from the vault, whatever the
/// agent passed. Taken out again before the tool runs.
fn mark_card(a: &mut Action) {
    if a.tool.strip_prefix("mcp__kite__").unwrap_or(&a.tool) != "autofill_card" {
        return;
    }
    let card = a.args["card"].as_i64().and_then(|id| store_glue::with(|s| s.card(id)).flatten());
    let Some(args) = a.args.as_object_mut() else { return };
    for k in CARD_KEYS {
        args.remove(*k);
    }
    if let Some(c) = card {
        args.insert("card_name".into(), json!(c.name));
        args.insert("card_label".into(), json!(c.label()));
        args.insert("card_expires".into(), json!(c.expires()));
    }
}

const CARD_KEYS: &[&str] = &["card_name", "card_label", "card_expires"];

/// What goes back to the caller: never the username the card showed.
fn unmark_login(tool: &str, args: Option<Value>) -> Option<Value> {
    if !LOGIN_TOOLS.contains(&tool.strip_prefix("mcp__kite__").unwrap_or(tool)) {
        return args;
    }
    args.map(|mut v| {
        if let Some(o) = v.as_object_mut() {
            o.remove("username");
            o.remove("saved_login");
        }
        v
    })
}

/// A form submit (kite-mcp sets `submits`) on a site with no visit before today gets `new_site` (kite-perm's
/// submit_new_site); the agent's own `new_site` is never trusted.
fn mark_new_site(a: &mut Action) {
    let Some(args) = a.args.as_object_mut() else { return };
    args.remove("new_site");
    if args.get("submits") != Some(&json!(true)) {
        return;
    }
    let origin = kite_perm::origin(args.get("url").and_then(Value::as_str).unwrap_or(""));
    if !origin.starts_with("http") {
        return;
    }
    let visited = store_glue::with(|s| s.visited_origin_before(&origin, start_of_today()));
    args.insert("new_site".into(), json!(visited != Some(true)));
}

/// Local midnight, unix seconds.
fn start_of_today() -> i64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&now, &mut tm) };
    now - (tm.tm_hour as i64 * 3600 + tm.tm_min as i64 * 60 + tm.tm_sec as i64)
}

fn project_root(chat: Option<&str>) -> Option<PathBuf> {
    let id = chat.and_then(|c| c.parse::<i64>().ok());
    id.and_then(|id| store_glue::with(|s| s.chat(id))).map(|row| PathBuf::from(row.cwd))
}

impl kite_mcp::Approver for KiteApprover {
    fn approve(&self, chat: Option<&str>, mut a: Action) -> bool {
        // AI off: the server may still run, but no tool does anything.
        if !crate::ai::enabled() {
            return false;
        }
        let id = chat.and_then(|c| c.parse::<i64>().ok());
        a.agent = crate::orchestra::label(id, &a.agent);
        a.project_root = project_root(chat);
        mark_new_site(&mut a);
        mark_login(&mut a);
        mark_card(&mut a);
        check(id, a)
    }

    /// Claude's permission prompt (`updatedInput`) and Kite's browser tools take edits.
    fn approve_edit(&self, chat: Option<&str>, mut a: Action) -> Option<Value> {
        if !crate::ai::enabled() {
            return None;
        }
        let id = chat.and_then(|c| c.parse::<i64>().ok());
        a.agent = crate::orchestra::label(id, &a.agent);
        a.project_root = project_root(chat);
        mark_new_site(&mut a);
        mark_login(&mut a);
        mark_card(&mut a);
        let tool = a.tool.clone();
        let approved_user = a.args["username"].clone();
        let checked = check_edit(id, a, true)?;
        if tool == "autofill" {
            let profile = checked["profile"].as_str().unwrap_or(crate::profiles::DEFAULT);
            let current = crate::vault::username_for(checked["url"].as_str()?, profile);
            if current.as_deref() != approved_user.as_str() {
                return None; // Account changed while the approval was open.
            }
        }
        let mut out = unmark_login(&tool, Some(checked));
        if let Some(o) = out.as_mut().and_then(Value::as_object_mut) {
            for k in CARD_KEYS {
                o.remove(*k);
            }
        }
        out
    }

    /// Outline the target when the user wants it always, or when this action will be asked.
    fn preview(&self, chat: Option<&str>, a: &Action) -> bool {
        let mut a = a.clone();
        a.project_root = project_root(chat);
        mark_new_site(&mut a);
        appearance::show_click_target() || POLICY.lock().unwrap().decide(&a).1 == Decision::Ask
    }
}

// --- Per-category checks (Settings) ---

/// Categories the user can set, and whether turning one off deserves a warning.
const CHECKABLE: &[(Category, bool)] = &[
    (Category::ReadOutside, false),
    (Category::WriteInProject, false),
    (Category::WriteOutside, false),
    (Category::WriteConfig, true),
    (Category::Shell, false),
    (Category::ShellDestructive, true),
    (Category::Send, false),
    (Category::Pay, true),
    (Category::Signin, false),
    (Category::Browse, false),
    (Category::Script, false),
    (Category::Upload, false),
    (Category::SubmitNewSite, false),
];

fn check_name(c: Check) -> &'static str {
    match c {
        Check::Always => "always",
        Check::FirstTime => "first_time",
        Check::Never => "never",
    }
}

/// `kite.checks`: { category, check ("always" | "first_time" | "never", what applies now), warn }.
pub fn checks() -> Value {
    let policy = POLICY.lock().unwrap();
    let list: Vec<Value> = CHECKABLE
        .iter()
        .map(|&(c, warn)| {
            let check = policy.checks.get(&c).copied().unwrap_or(match c {
                Category::Browse => Check::Never,
                Category::WriteInProject if policy.write_in_project == Decision::Allow => Check::Never,
                _ => Check::Always,
            });
            json!({"category": c, "check": check_name(check), "warn": warn})
        })
        .collect();
    Value::Array(list)
}

/// `set_check`: { category, check }.
pub fn set_check(category: &str, check: &str) {
    let Ok(c) = serde_json::from_value::<Category>(json!(category)) else { return };
    let check = match check {
        "always" => Check::Always,
        "first_time" => Check::FirstTime,
        "never" => Check::Never,
        _ => return,
    };
    if check == Check::Never && CHECKABLE.iter().any(|&(k, warn)| k == c && warn) {
        eprintln!("kite: the {category} check is now OFF");
    }
    let mut policy = POLICY.lock().unwrap();
    policy.checks.insert(c, check);
    if let Err(e) = policy.save(&rules_path()) {
        eprintln!("kite: rules.json: {e:#}");
    }
}

// --- Computer use's denylist (the user's additions; kite-perm has the built-in one) ---

pub fn computer_deny() -> Vec<String> {
    POLICY.lock().unwrap().computer_deny.clone()
}

pub fn set_computer_deny(list: Vec<String>) {
    let mut policy = POLICY.lock().unwrap();
    policy.computer_deny = list;
    if let Err(e) = policy.save(&rules_path()) {
        eprintln!("kite: rules.json: {e:#}");
    }
}

// --- Remembered answers (Settings › Permissions) ---

fn remembered_list(policy: &Policy) -> Value {
    Value::Array(policy.rules.iter().map(|r| json!({"category": r.category, "subject": r.subject, "allow": r.allow})).collect())
}

/// `kite.remembered`: { category, subject, allow } answers kept in rules.json.
pub fn remembered() -> Value {
    remembered_list(&POLICY.lock().unwrap())
}

/// `forget_rule`: { category, subject } the next such action asks again.
pub fn forget_rule(category: &str, subject: &str) {
    let Ok(c) = serde_json::from_value::<Category>(json!(category)) else { return };
    let mut policy = POLICY.lock().unwrap();
    policy.rules.retain(|r| !(r.category == c && r.subject == subject));
    if let Err(e) = policy.save(&rules_path()) {
        eprintln!("kite: rules.json: {e:#}");
    }
}
