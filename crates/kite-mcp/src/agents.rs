//! Tools for agents working together inside Kite: subagents (`agents_*`), the shared board (`board_*`),
//! the chat's project (`project_*`) and giving a tab to the user (`tabs_handoff`). kite-app does the work
//! (its [`Orchestra`]); this file defines what agents see and checks each call with the Approver first.
use crate::{Server, TabId};
use anyhow::Context;
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};

/// Implemented by kite-app. `chat` is the calling agent's chat (`?chat=<id>`).
pub trait Orchestra: Send + Sync {
    /// Run one of [`NAMES`]. Returns the text for the agent.
    fn call(&self, chat: i64, tool: &str, args: &Value) -> anyhow::Result<String>;
    /// The agent of `chat` opened `tab` (it becomes that chat's tab).
    fn tab_opened(&self, chat: i64, tab: TabId);
    /// Whether `tab` belongs to `chat` (`tabs` with `mine: true`).
    fn owns(&self, chat: i64, tab: TabId) -> bool;
}

static ORCHESTRA: OnceLock<Arc<dyn Orchestra>> = OnceLock::new();

/// Set once by the app before agents connect. Without it these tools fail.
pub fn set_orchestra(o: Arc<dyn Orchestra>) {
    let _ = ORCHESTRA.set(o);
}

pub const NAMES: &[&str] = &[
    "agents_available",
    "agents_start",
    "agents_wait",
    "agents_list",
    "agents_result",
    "agents_send",
    "agents_cancel",
    "board_post",
    "board_read",
    "project_info",
    "project_note_add",
    "tabs_handoff",
];

fn tool(name: &str, description: &str, props: Value, required: &[&str], read_only: bool) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {"type": "object", "properties": props, "required": required, "additionalProperties": false},
        "annotations": {"readOnlyHint": read_only},
    })
}

pub(crate) fn list() -> Vec<Value> {
    let id = json!({"type": "integer", "description": "Subagent id from agents_start."});
    vec![
        tool("agents_available", "The agents installed in Kite that agents_start can run (ids like claude-code, codex, acp:<name>, openai:<provider>).", json!({}), &[], true),
        tool("agents_start", "Start subagents that work in parallel, each in its own Kite chat, on a self-contained task. Give each task everything it needs: the subagent does not see this conversation. Give each a short distinct `title` (2-6 words) the user sees in Kite's subagent list. Returns their ids at once; collect results with agents_wait. At most 6 working at a time per chat; subagents can start subagents of their own only one level deeper.",
            json!({"tasks": {"type": "array", "items": {"type": "object", "properties": {
                "task": {"type": "string", "description": "What to do and what to report back."},
                "title": {"type": "string", "description": "2-6 words naming this subagent's part, distinct from the others (\"n8n pricing plans\"). Default: the start of the task."},
                "agent": {"type": "string", "description": "Agent id from agents_available. Default: the same agent as you."},
                "cwd": {"type": "string", "description": "Folder to work in. Default: the project folder (or yours)."},
                "model": {"type": "string", "description": "Model for that agent. Default: its default."}
            }, "required": ["task"], "additionalProperties": false}}}), &["tasks"], false),
        tool("agents_wait", "Wait until one of your subagents finishes (or the timeout). Returns every one waited on with its status (working, done, error, cancelled) and the result of the finished ones. Call again for the rest.",
            json!({"ids": {"type": "array", "items": {"type": "integer"}, "description": "Default: all your subagents."},
                   "timeout_s": {"type": "integer", "description": "Seconds, default 30, at most 600. Keep it under your own tool timeout; call again to keep waiting."}}), &[], true),
        tool("agents_list", "Your subagents with their status and task.", json!({}), &[], true),
        tool("agents_result", "A subagent's status and its latest result (the text of its last finished turn).", json!({"id": id}), &["id"], true),
        tool("agents_send", "Send a subagent a follow-up or a correction. It runs after the subagent's current turn (at once when it is done), in the same conversation.",
            json!({"id": id, "message": {"type": "string"}}), &["id", "message"], false),
        tool("agents_cancel", "Stop a subagent (and the subagents it started).", json!({"id": id}), &["id"], false),
        tool("board_post", "Post a finding to the board every agent of this project (or this chat tree) reads: your parent, siblings and subagents. Short and self-contained. `to`: a chat id, to post only for that agent.",
            json!({"text": {"type": "string"}, "to": {"type": "integer", "description": "Chat id of one agent (default: everyone)."}}), &["text"], false),
        tool("board_read", "Read the board: posts of the agents of this project or chat tree, oldest first. Pass `since` (the last post id you saw) to get only new ones.",
            json!({"since": {"type": "integer", "description": "Only posts after this id."}}), &[], true),
        tool("project_info", "The project this chat belongs to: name, folder, instructions and recent notes. Empty when the chat is in no project.", json!({}), &[], true),
        tool("project_note_add", "Save a lasting note to this chat's project (a decision, where something lives, a fact later chats in the project need). One short self-contained note.",
            json!({"text": {"type": "string"}}), &["text"], false),
        tool("tabs_handoff", "Give one of your tabs to the user: it stays open as one of the user's tabs, no longer yours. Use for pages the user should look at or continue (a sign-in, a form to review, a result).",
            json!({"tab": {"type": "integer", "description": "Tab id."}}), &["tab"], false),
    ]
}

fn orchestra() -> anyhow::Result<&'static Arc<dyn Orchestra>> {
    ORCHESTRA.get().context("agent tools are not available here")
}

fn chat_id(chat: Option<&str>) -> anyhow::Result<i64> {
    chat.and_then(|c| c.parse().ok()).context("only agents in a Kite chat can use this tool")
}

/// One of [`NAMES`], else None.
pub(crate) fn call(server: &Server, name: &str, args: &Value, chat: Option<&str>) -> Option<anyhow::Result<Value>> {
    if !NAMES.contains(&name) {
        return None;
    }
    let run = || -> anyhow::Result<Value> {
        let id = chat_id(chat)?;
        let o = orchestra()?;
        let handoff = if name == "tabs_handoff" {
            let tab = args["tab"].as_u64().context("tabs_handoff needs a tab")?;
            anyhow::ensure!(mine(chat, tab), "can only hand off a tab this chat opened");
            Some((server.tab(args, chat)?, server.lease(tab)?))
        } else {
            None
        };
        server.check(name, args.clone(), chat)?;
        if let Some((target, _)) = &handoff {
            server.recheck(target, chat)?;
        }
        Ok(json!([{"type": "text", "text": o.call(id, name, args)?}]))
    };
    Some(run())
}

/// After `open`: the tab is the calling chat's.
pub(crate) fn opened(chat: Option<&str>, tab: TabId) {
    if let (Ok(id), Some(o)) = (chat_id(chat), ORCHESTRA.get()) {
        o.tab_opened(id, tab);
    }
}

/// For `tabs` with `mine: true`.
pub(crate) fn mine(chat: Option<&str>, tab: TabId) -> bool {
    match (chat_id(chat), ORCHESTRA.get()) {
        (Ok(id), Some(o)) => o.owns(id, tab),
        _ => false,
    }
}
