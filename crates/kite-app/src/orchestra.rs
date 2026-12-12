//! Agents working together: subagents (kite-agents' Orchestra, each a child chat in kite.db), agent tabs
//! (tabs an agent opened belong to its chat), the board, and kite-mcp's agent tools (`agents_*`, `board_*`,
//! `project_*`, `tabs_handoff`). The tools run on MCP server threads; what the UI shows is published on the
//! main thread.
use crate::{agent_runner, approvals, library, loadouts, main_thread, mcp_host, projects, providers, store_glue, tabs};
use anyhow::{bail, Context};
use kite_agents::orchestra::{Hooks, Info, Orchestra, Spec, Status, Update};
use kite_agents::{AgentKind, Event, Installed, Session, SessionConfig};
use serde_json::{json, Value as Json};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

static ORCHESTRA: LazyLock<Orchestra> = LazyLock::new(|| Orchestra::new(Arc::new(AppHooks), agent_runner::idle_limit()));
/// What kite-agents `detect()` found (agent_runner sets it).
static INSTALLED: Mutex<Vec<Installed>> = Mutex::new(Vec::new());
/// Tab -> the chat whose agent opened it, and how it stands.
static TAB_OWNERS: LazyLock<Mutex<HashMap<tabs::TabId, Owner>>> = LazyLock::new(Default::default);
/// Subagent chat -> assistant text of the running turn, saved as one message when the turn ends.
static TEXT: LazyLock<Mutex<HashMap<i64, String>>> = LazyLock::new(Default::default);

/// Before the MCP server starts.
pub fn install() {
    kite_mcp::agents::set_orchestra(Arc::new(AppOrchestra));
}

pub fn set_installed(found: Vec<Installed>) {
    *INSTALLED.lock().unwrap() = found;
}

/// The user stopped chat `chat`: it (when a subagent) and its subagents stop. Returns the chats stopped.
pub fn stop(chat: i64) -> Vec<i64> {
    match ORCHESTRA.info(chat) {
        Some(_) => ORCHESTRA.cancel(chat),
        None => ORCHESTRA.cancel_children(chat),
    }
    tree(chat)
}

/// `chat` and every chat under it.
pub fn tree(chat: i64) -> Vec<i64> {
    let mut ids = vec![chat];
    let mut i = 0;
    while i < ids.len() {
        let rows = store_glue::with(|s| s.child_chats(ids[i])).unwrap_or_default();
        ids.extend(rows.iter().map(|c| c.id));
        i += 1;
    }
    ids
}

/// The person wrote in a subagent's chat: a follow-up for it. None: `chat` is no subagent this run.
pub fn steer(chat: i64, text: &str) -> Option<anyhow::Result<()>> {
    let info = ORCHESTRA.info(chat)?;
    Some(ORCHESTRA.send(info.parent, chat, text))
}

/// The chats of the subagents working now.
pub fn working() -> Vec<i64> {
    ORCHESTRA.all().into_iter().filter(|i| i.status == Status::Working).map(|i| i.id).collect()
}

/// The approval card's agent: a subagent says which one it is.
pub fn label(chat: Option<i64>, agent: &str) -> String {
    let row = chat.and_then(|id| store_glue::with(|s| s.chat(id)));
    match row {
        Some(c) if c.parent_id.is_some() => format!("{agent} · subagent {}: {}", c.id, c.title),
        _ => agent.to_string(),
    }
}

/// A subagent's live status ("working" | "done" | "error" | "cancelled"), None for other chats.
pub fn status(chat: i64) -> Option<&'static str> {
    ORCHESTRA.info(chat).map(|i| i.status.as_str())
}

/// `kite.chat.children`: the subagents a chat started, each with its own children (the tree), the step it is on,
/// its model, when its run started and ended, the first line of its result and its tabs.
pub fn children(chat: i64) -> Json {
    let rows = store_glue::with(|s| s.child_chats(chat)).unwrap_or_default();
    let list: Vec<Json> = rows
        .iter()
        .map(|c| {
            let step = crate::timeline::with(|t| t.steps(c.id).last().map(crate::timeline::line));
            let info = ORCHESTRA.info(c.id);
            let summary = info.as_ref().and_then(|i| i.result.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| agent_runner::clip(l, 140)));
            json!({"id": c.id, "title": c.title, "agent": c.agent, "status": info.as_ref().map_or("done", |i| i.state()),
                   "model": info.as_ref().map(|i| i.model.clone()), "started_at": info.as_ref().map(|i| i.started_at),
                   "ended_at": info.as_ref().and_then(|i| i.ended_at), "summary": summary,
                   "step": step, "tabs": tabs_of(c.id), "children": children(c.id)})
        })
        .collect();
    Json::Array(list)
}

/// Words agents put in tasks that say nothing about the task.
const BOILERPLATE: &[&str] = &[
    "dengan tools kite", "dengan tool kite", "menggunakan tool kite", "pakai tool kite", "dengan kite",
    "using kite's tools", "with kite's tools", "using kite tools", "with kite tools", "in kite",
];

/// A few words for a subagent the parent gave no `title`: the task's first line without URLs (a page's name or
/// its site instead) and boilerplate, at most 6 words.
pub fn short_title(task: &str) -> String {
    let mut line = task.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string();
    for phrase in BOILERPLATE {
        // ASCII lowercase keeps the byte offsets.
        while let Some(at) = line.to_ascii_lowercase().find(phrase) {
            line.replace_range(at..at + phrase.len(), "");
        }
    }
    let words: Vec<String> = line.split_whitespace().map(url_word).filter(|w| !w.is_empty()).take(6).collect();
    let title = words.join(" ");
    agent_runner::clip(title.trim_end_matches(|c: char| ".,:;-…".contains(c)), 60)
}

/// A URL as a word: its last path segment when that reads as a name ("Kambing"), else its site.
fn url_word(word: &str) -> String {
    let w = word.trim_end_matches(|c: char| ".,;:)".contains(c));
    let Some(rest) = w.strip_prefix("https://").or_else(|| w.strip_prefix("http://")).or_else(|| w.strip_prefix("www.")) else {
        return word.to_string();
    };
    let host = rest.split('/').next().unwrap_or("").trim_start_matches("www.");
    let last = rest.split(['?', '#']).next().unwrap_or("").trim_end_matches('/').rsplit('/').next().unwrap_or("");
    if last != host && !last.is_empty() && last.len() <= 30 && last.chars().all(|c| c.is_alphabetic() || c == '_' || c == '-') {
        last.replace(['_', '-'], " ")
    } else {
        host.to_string()
    }
}

/// How the UI names the model a subagent runs: the loadout with that agent, model and effort ("Opus High"),
/// else the model ("sonnet" -> "Sonnet") or "Default", with the effort.
pub fn model_label(agent: &str, model: Option<&str>, effort: Option<&str>, loadouts: &[loadouts::Loadout]) -> String {
    let same = |l: &&loadouts::Loadout| l.agent == agent && l.model.as_deref() == model;
    let named = loadouts.iter().filter(same).find(|l| l.effort.as_deref() == effort).or_else(|| loadouts.iter().find(same));
    let base = match (named, model) {
        (Some(l), _) => l.name.clone(),
        (None, Some(m)) => pretty_model(m),
        (None, None) => "Default".into(),
    };
    match effort {
        Some(e) if !base.to_lowercase().contains(e) => format!("{base} {}", capitalize(e)),
        _ => base,
    }
}

fn capitalize(word: &str) -> String {
    let mut c = word.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// "claude-opus-4-5-20251101" -> "Opus 4.5", "gpt-5-codex" -> "Gpt 5 Codex".
fn pretty_model(model: &str) -> String {
    let mut out = String::new();
    let mut number = false;
    for part in model.strip_prefix("claude-").unwrap_or(model).split('-') {
        let digits = !part.is_empty() && part.chars().all(|c| c.is_ascii_digit());
        if digits && part.len() >= 8 {
            continue; // a date
        }
        if digits && number {
            out.push('.');
        } else if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&capitalize(part));
        number = digits;
    }
    out
}

/// The tabs chat `chat`'s agent opened (and still has), oldest first.
pub fn tabs_of(chat: i64) -> Vec<tabs::TabId> {
    let mut list: Vec<tabs::TabId> = TAB_OWNERS.lock().unwrap().iter().filter(|(_, o)| o.chat == chat).map(|(t, _)| *t).collect();
    list.sort();
    list
}

/// What a finished subagent shows in its parent's chat (a `subagent` block, contract.luau): its task, how it
/// ended and its result.
pub fn result_block(id: i64, title: &str, agent: &str, status: Status, result: &str) -> Json {
    json!({"kind": "subagent", "data": {"id": id, "title": title, "agent": agent, "status": status.as_str(),
           "result": agent_runner::clip(result.trim(), 6000)}})
}

// --- Agent tabs ---

/// An agent's tab: the chat that opened it, and the top chat of that chat's tree (the sidebar's group: subagents'
/// tabs go under their parent's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Owner {
    pub chat: i64,
    pub group: i64,
    /// Its chat finished its turn.
    pub done: bool,
    /// Unix seconds that turn ended.
    pub done_at: u64,
    /// The user selected it while it was the agent's.
    pub seen: bool,
    /// Put to sleep once its group finished (from then on it sleeps as any tab does).
    pub released: bool,
}

impl Owner {
    pub fn new(chat: i64, group: i64) -> Owner {
        Owner { chat, group, done: false, done_at: 0, seen: false, released: false }
    }
}

/// An agent tab nobody looked at closes this long after its group finished (`KITE_AGENT_TAB_CLOSE_MINUTES`, 30).
fn close_after() -> u64 {
    std::env::var("KITE_AGENT_TAB_CLOSE_MINUTES").ok().and_then(|m| m.parse().ok()).unwrap_or(30) * 60
}

/// `kite.tabs[].agent_chat` / `agent_done` for tab `id`.
pub fn tab_owner(id: tabs::TabId) -> (Option<i64>, bool) {
    match TAB_OWNERS.lock().unwrap().get(&id) {
        Some(o) => (Some(o.chat), o.done),
        None => (None, false),
    }
}

/// `kite.tabs[].agent_group` for tab `id`.
pub fn tab_group(id: tabs::TabId) -> Option<i64> {
    TAB_OWNERS.lock().unwrap().get(&id).map(|o| o.group)
}

/// The tabs of group `group` (a top chat), oldest first.
pub fn group_tabs(group: i64) -> Vec<tabs::TabId> {
    let mut list: Vec<tabs::TabId> = TAB_OWNERS.lock().unwrap().iter().filter(|(_, o)| o.group == group).map(|(t, _)| *t).collect();
    list.sort();
    list
}

/// The top chat of `chat`'s tree.
fn root(chat: i64) -> i64 {
    let mut id = chat;
    while let Some(parent) = store_glue::with(|s| s.chat(id)).and_then(|c| c.parent_id) {
        id = parent;
    }
    id
}

fn publish_tabs() {
    main_thread::run(|| {
        tabs::with(|t| t.publish());
    });
}

/// Agent tab `tab` becomes the user's (`take_tab`, `tabs_handoff`): the agent stops using it.
pub fn take_tab(tab: tabs::TabId) {
    TAB_OWNERS.lock().unwrap().remove(&tab);
    crate::activity::drop_cursor(tab);
    publish_tabs();
}

/// The user selected `tab`: an agent tab they looked at is never closed for them.
pub fn seen(tab: tabs::TabId) {
    if let Some(o) = TAB_OWNERS.lock().unwrap().get_mut(&tab) {
        o.seen = true;
    }
}

/// Tab `tab` closed.
pub fn forget_tab(tab: tabs::TabId) {
    TAB_OWNERS.lock().unwrap().remove(&tab);
}

/// Chat `chat` finished: its tabs stay open, marked done (they are released once their whole group is done).
pub fn chat_done(chat: i64) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut changed = false;
    for (tab, o) in TAB_OWNERS.lock().unwrap().iter_mut() {
        if o.chat == chat {
            // (also a tab a later turn used again: released again after this turn)
            crate::activity::drop_cursor(*tab);
            changed |= !o.done;
            o.done = true;
            o.done_at = now;
            o.released = false;
        }
    }
    if changed {
        publish_tabs();
    }
}

/// What to do with agent tabs now (tabs.rs, every minute): `sleep` the tabs of groups that finished (once), and
/// `close` those nobody looked at long after. `busy`: chats working now; `keep`: tabs never touched (on screen, or
/// taken over by the user).
pub fn release(busy: &[i64], keep: &[tabs::TabId], now: u64) -> (Vec<tabs::TabId>, Vec<tabs::TabId>) {
    let busy: Vec<i64> = busy.iter().map(|&c| root(c)).collect();
    plan(&mut TAB_OWNERS.lock().unwrap(), &busy, keep, now, close_after())
}

/// `release` without the globals. A group is done when no chat of it works (`busy_groups`) and every tab of it
/// is done.
pub fn plan(
    owners: &mut HashMap<tabs::TabId, Owner>,
    busy_groups: &[i64],
    keep: &[tabs::TabId],
    now: u64,
    close_after: u64,
) -> (Vec<tabs::TabId>, Vec<tabs::TabId>) {
    let working: Vec<i64> = owners.values().filter(|o| !o.done).map(|o| o.group).collect();
    let (mut sleep, mut close) = (Vec::new(), Vec::new());
    for (tab, o) in owners.iter_mut() {
        if keep.contains(tab) || !o.done || busy_groups.contains(&o.group) || working.contains(&o.group) {
            continue;
        }
        if !o.seen && now.saturating_sub(o.done_at) >= close_after {
            close.push(*tab);
        } else if !o.released {
            o.released = true;
            sleep.push(*tab);
        }
    }
    sleep.sort();
    close.sort();
    (sleep, close)
}

// --- Subagents ---

struct AppHooks;

impl Hooks for AppHooks {
    fn start(&self, kind: &AgentKind, cfg: SessionConfig) -> anyhow::Result<Box<dyn Session>> {
        kite_agents::start(kind, cfg)
    }

    fn approve(&self, chat: i64, mut action: kite_perm::Action) -> bool {
        action.agent = label(Some(chat), &action.agent);
        approvals::check(Some(chat), action)
    }

    /// Saved as the chat's messages (contract.luau `Message`), so opening the chat shows what it did.
    fn update(&self, chat: i64, update: Update) {
        let save = |role: &str, m: Json| {
            store_glue::with(|s| s.add_message(chat, role, &m));
        };
        let flush = || {
            let text = TEXT.lock().unwrap().remove(&chat).unwrap_or_default();
            if !text.is_empty() {
                save("assistant", json!({"role": "assistant", "text": text}));
            }
        };
        match update {
            Update::Prompt(p) => save("user", json!({"role": "user", "text": p})),
            Update::Event(Event::Text(t)) => {
                TEXT.lock().unwrap().entry(chat).or_default().push_str(t);
                return;
            }
            Update::Event(Event::ToolCall { name, input, .. }) => {
                crate::timeline::record(chat, name, &agent_runner::summary(input));
                flush();
                let detail = serde_json::to_string_pretty(input).unwrap_or_default();
                save("tool", json!({"role": "tool", "text": agent_runner::summary(input), "tool": agent_runner::short_tool(name), "detail": detail}));
            }
            Update::Event(Event::Error(e)) => {
                flush();
                save("error", json!({"role": "error", "text": e}));
            }
            Update::Event(Event::Done { .. }) => flush(),
            Update::Event(_) => return,
            Update::Status(s) => {
                flush();
                if s != Status::Working {
                    chat_done(chat);
                }
                if matches!(s, Status::Done | Status::Error) {
                    let title = store_glue::with(|st| st.chat(chat)).map(|r| r.title).unwrap_or_default();
                    if let Some(info) = ORCHESTRA.info(chat) {
                        let block = result_block(chat, &title, &info.agent, s, &info.result);
                        main_thread::run(move || agent_runner::add_block(info.parent, block));
                    }
                    let head = if s == Status::Done { "Subagent finished" } else { "Subagent failed" };
                    main_thread::run(move || crate::notify::post(head, &title, Some(chat)));
                }
            }
        }
        main_thread::run(move || {
            agent_runner::refresh(chat);
            agent_runner::publish();
        });
    }
}

/// "project:<id>", else "chat:<the top chat of its tree>": where a chat's board posts go.
fn scope(chat: i64) -> anyhow::Result<String> {
    let mut row = store_glue::with(|s| s.chat(chat)).context("no such chat")?;
    if let Some(p) = row.project_id {
        return Ok(format!("project:{p}"));
    }
    while let Some(parent) = row.parent_id {
        row = store_glue::with(|s| s.chat(parent)).context("no such chat")?;
    }
    Ok(format!("chat:{}", row.id))
}

/// Ids `agents_start` accepts: installed agents, then OpenAI-compatible providers.
fn available() -> Vec<String> {
    let mut ids: Vec<String> = INSTALLED.lock().unwrap().iter().map(|i| agent_runner::agent_id(&i.kind)).collect();
    ids.extend(providers::load().into_iter().map(|p| format!("openai:{}", p.name)));
    ids
}

fn start(caller: i64, tasks: &[Json]) -> anyhow::Result<Vec<i64>> {
    if tasks.is_empty() {
        bail!("no tasks");
    }
    ORCHESTRA.check(caller, tasks.len())?;
    let parent = store_glue::with(|s| s.chat(caller)).context("no such chat")?;
    let installed = INSTALLED.lock().unwrap().clone();
    let mut ids = Vec::new();
    for t in tasks {
        let task = t["task"].as_str().filter(|t| !t.trim().is_empty()).context("every task needs `task`")?;
        let agent = t["agent"].as_str().unwrap_or(&parent.agent).to_string();
        let (kind, api_key) = agent_runner::agent_kind(&agent, &installed)?;
        let cwd = match t["cwd"].as_str() {
            Some(dir) => PathBuf::from(dir),
            None => parent.project_id.and_then(projects::folder).unwrap_or_else(|| PathBuf::from(&parent.cwd)),
        };
        let _ = std::fs::create_dir_all(&cwd);
        let title = match t["title"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
            Some(t) => agent_runner::clip(t, 60),
            None => short_title(task),
        };
        // The model it was given, else its parent's when it runs the same agent.
        let (model, effort) = match t["model"].as_str().filter(|m| !m.is_empty()) {
            Some(m) => (Some(m.to_string()), None),
            None if agent == parent.agent => agent_runner::picks(caller),
            None => (None, None),
        };
        let agent_ids: Vec<String> = installed.iter().map(|i| agent_runner::agent_id(&i.kind)).collect();
        let label = model_label(&agent, model.as_deref(), effort.as_deref(), &loadouts::load(&agent_ids));
        let id = store_glue::with(|s| {
            let id = s.create_chat(&title, &agent, &cwd.to_string_lossy())?;
            s.set_chat_parent(id, caller)?;
            s.set_chat_project(id, parent.project_id)?;
            // A temporary chat's subagents are not remembered either (they go with it).
            if parent.temporary {
                s.set_memory_chat_skipped(id, true)?;
            }
            Ok(id)
        })
        .context("cannot save the subagent's chat")?;
        crate::profiles::set_chat(id, &crate::profiles::of_chat(caller));
        agent_runner::set_picks(id, model.clone(), effort.clone());
        let (url, token) = mcp_host::endpoint();
        let cfg = SessionConfig {
            cwd,
            mcp_url: format!("{url}?chat={id}"),
            mcp_token: token,
            model,
            effort,
            api_key,
            resume: None,
            plugin_dir: Some(library::plugin_dir()),
            session_dir: crate::data_dir().join("sessions").join(id.to_string()),
            full_access: approvals::permission_mode() == "full",
            mcp_servers: crate::mcp_servers::load(),
            // Loadout instructions go in the first prompt (the preface), for every agent alike.
            system_prompt: String::new(),
        };
        let mut preface = agent_runner::context(id);
        preface.push_str(agent_runner::PREAMBLE);
        preface.push_str(&crate::assistant::preamble());
        preface.push_str(&crate::memory::preamble());
        preface.push_str(&projects::context(id));
        if kind != AgentKind::ClaudeCode {
            preface.push_str(&library::skills_index());
        }
        preface.push_str(&format!(
            "<kite_subagent>\nYou are subagent {id}, started by the agent of chat {caller} for one task. Work on your own: \
             nobody answers questions. Browse with Kite's tools in tabs you open yourself (`open`); the user watches them. Share findings other agents need with `board_post`. Your last message is your \
             result for chat {caller}: make it complete and self-contained.\n</kite_subagent>\n\n"
        ));
        ORCHESTRA.start(Spec { id, parent: caller, agent, title, model: label, kind, cfg, task: task.to_string(), preface });
        ids.push(id);
    }
    main_thread::run(|| {
        agent_runner::publish_chats();
        agent_runner::publish();
    });
    Ok(ids)
}

/// A subagent of `caller`, or an error.
fn child(caller: i64, args: &Json) -> anyhow::Result<Info> {
    let id = args["id"].as_i64().context("missing `id`")?;
    ORCHESTRA.info(id).filter(|i| i.parent == caller).with_context(|| format!("no subagent {id} of this chat"))
}

fn infos(list: Vec<Info>) -> String {
    serde_json::to_string_pretty(&list.iter().map(Info::to_json).collect::<Vec<_>>()).unwrap()
}

struct AppOrchestra;

impl kite_mcp::agents::Orchestra for AppOrchestra {
    fn call(&self, chat: i64, tool: &str, args: &Json) -> anyhow::Result<String> {
        let text = |key: &str| args[key].as_str().filter(|t| !t.trim().is_empty()).with_context(|| format!("missing `{key}`"));
        Ok(match tool {
            "agents_available" => available().join("\n"),
            "agents_start" => {
                let ids = start(chat, args["tasks"].as_array().map(Vec::as_slice).unwrap_or(&[]))?;
                format!("started subagents {ids:?}; collect results with agents_wait")
            }
            "agents_wait" => {
                let ids: Vec<i64> = args["ids"].as_array().into_iter().flatten().filter_map(Json::as_i64).collect();
                let secs = args["timeout_s"].as_u64().unwrap_or(30).min(600);
                infos(ORCHESTRA.wait(chat, &ids, Duration::from_secs(secs)))
            }
            "agents_list" => infos(ORCHESTRA.list(chat)),
            "agents_result" => infos(vec![child(chat, args)?]),
            "agents_send" => {
                let id = child(chat, args)?.id;
                ORCHESTRA.send(chat, id, text("message")?)?;
                format!("sent to subagent {id}")
            }
            "agents_cancel" => {
                let id = child(chat, args)?.id;
                ORCHESTRA.cancel(id);
                format!("cancelled subagent {id}")
            }
            "board_post" => {
                let scope = scope(chat)?;
                let id = store_glue::with(|s| s.board_post(&scope, chat, args["to"].as_i64(), text("text")?)).context("cannot post")?;
                main_thread::run(projects::publish_board);
                format!("posted #{id}")
            }
            "board_read" => {
                let scope = scope(chat)?;
                let since = args["since"].as_i64().unwrap_or(0);
                let posts = store_glue::with(|s| s.board_read(&scope, chat, since, 100)).context("cannot read the board")?;
                if posts.is_empty() {
                    return Ok("No new posts.".into());
                }
                let lines: Vec<String> = posts
                    .iter()
                    .map(|p| match p.to_chat {
                        Some(to) => format!("#{} chat {} to chat {to}: {}", p.id, p.chat_id, p.text),
                        None => format!("#{} chat {}: {}", p.id, p.chat_id, p.text),
                    })
                    .collect();
                format!("You are chat {chat}.\n{}", lines.join("\n"))
            }
            "project_info" => projects::info(chat),
            "project_note_add" => projects::add_note(chat, text("text")?)?,
            "tabs_handoff" => {
                let tab = args["tab"].as_u64().context("missing `tab`")?;
                if tab_owner(tab).0 != Some(chat) {
                    bail!("tab {tab} is not one of yours");
                }
                take_tab(tab);
                format!("tab {tab} is the user's now")
            }
            _ => bail!("unknown tool {tool}"),
        })
    }

    fn tab_opened(&self, chat: i64, tab: tabs::TabId) {
        let group = root(chat);
        TAB_OWNERS.lock().unwrap().insert(tab, Owner::new(chat, group));
        publish_tabs();
    }

    fn owns(&self, chat: i64, tab: tabs::TabId) -> bool {
        tab_owner(tab).0 == Some(chat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_titles() {
        assert_eq!(short_title("Buka https://id.wikipedia.org/wiki/Kambing dengan tool Kite lalu ringkas isinya."), "Buka Kambing lalu ringkas isinya");
        assert_eq!(short_title("\n  Research n8n pricing plans on https://n8n.io/pricing/ and list every plan with its price"),
                   "Research n8n pricing plans on pricing");
        assert_eq!(short_title("Open https://www.example.com/a/b-1.html with Kite's tools"), "Open example.com");
        assert_eq!(short_title("Check train options Porto to Lisbon\nmore lines"), "Check train options Porto to Lisbon");
        assert_eq!(short_title(""), "");
    }

    #[test]
    fn model_labels() {
        let l = |name: &str, agent: &str, model: Option<&str>, effort: Option<&str>| loadouts::Loadout {
            name: name.into(), agent: agent.into(), model: model.map(String::from), effort: effort.map(String::from), ..Default::default() };
        let list = [l("Opus", "claude-code", Some("opus"), Some("high")), l("Sonnet", "claude-code", Some("sonnet"), Some("medium")),
                    l("Codex", "codex", None, Some("high"))];
        assert_eq!(model_label("claude-code", Some("opus"), Some("high"), &list), "Opus High");
        assert_eq!(model_label("claude-code", Some("sonnet"), Some("low"), &list), "Sonnet Low");
        assert_eq!(model_label("codex", None, Some("high"), &list), "Codex High");
        assert_eq!(model_label("claude-code", Some("claude-opus-5-5"), Some("max"), &[]), "Opus 5.5 Max");
        assert_eq!(model_label("claude-code", Some("claude-opus-4-5-20251101"), None, &list), "Opus 4.5");
        assert_eq!(model_label("claude-code", None, None, &list), "Default");
        assert_eq!(model_label("codex", Some("gpt-5-codex"), Some("max"), &[]), "Gpt 5 Codex Max");
    }

    #[test]
    fn agent_tabs_are_released_once_their_group_is_done() {
        let mut owners = HashMap::new();
        let done = |chat, group, at| Owner { done: true, done_at: at, ..Owner::new(chat, group) };
        owners.insert(1, done(5, 5, 1000)); // the parent's tab
        owners.insert(2, Owner::new(7, 5)); // its subagent still works
        owners.insert(3, done(9, 9, 1000)); // another chat, done
        owners.insert(4, done(9, 9, 1000)); // taken over by the user
        let hour = 3600;
        assert_eq!(plan(&mut owners, &[], &[4], 1010, hour), (vec![3], vec![]), "a group with a working tab waits");
        assert_eq!(plan(&mut owners, &[], &[4], 1020, hour), (vec![], vec![]), "slept once");
        owners.get_mut(&2).unwrap().done = true;
        owners.get_mut(&2).unwrap().done_at = 1100;
        assert_eq!(plan(&mut owners, &[5], &[4], 1200, hour), (vec![], vec![]), "a chat of the group still runs");
        assert_eq!(plan(&mut owners, &[], &[4], 1200, hour), (vec![1, 2], vec![]));
        owners.get_mut(&2).unwrap().seen = true;
        assert_eq!(plan(&mut owners, &[], &[4], 1000 + hour, hour), (vec![], vec![1, 3]), "unseen tabs close after the hour");
        assert_eq!(plan(&mut owners, &[], &[4], 9 * hour, hour), (vec![], vec![1, 3]), "a seen tab and a taken one never close");
        assert!(!owners[&4].released, "the taken-over tab was never touched");
    }

    #[test]
    fn result_block_for_the_parent_chat() {
        let b = result_block(12, "Research n8n pricing", "claude-code", Status::Done, "  n8n has three plans.\n");
        assert_eq!(b["kind"], "subagent");
        assert_eq!(b["data"], json!({"id": 12, "title": "Research n8n pricing", "agent": "claude-code", "status": "done",
                                     "result": "n8n has three plans."}));
        let long = "x".repeat(7000);
        let b = result_block(3, "t", "codex", Status::Error, &long);
        assert_eq!(b["data"]["status"], "error");
        assert_eq!(b["data"]["result"].as_str().unwrap().chars().count(), 6001, "clipped, with an ellipsis");
    }
}
