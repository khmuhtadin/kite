//! Tasks from outside Kite: an agent on the `kite mcp` bridge (or the `kite` CLI) starts a chat in Kite with
//! `run_task` and follows it with `session_*`. kite-app does the work (its [`Tasks`]); this file defines what
//! callers see, asks the Approver first (kite-perm `tasks`: once per calling client) and turns a chat into a
//! status report. Only chats started this way can be reached: the user's own chats stay private.
use crate::{tools::s, Server};
use anyhow::{bail, Context};
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};

/// What `run_task` starts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Task {
    pub task: String,
    /// Agent id (claude-code, codex, acp:<name>, openai:<provider>). None: the cheapest installed one.
    pub agent: Option<String>,
    pub model: Option<String>,
    /// The Kite profile (cookies and sign-ins) the agent browses in.
    pub profile: Option<String>,
    /// The chat's folder. None: Kite's default folder.
    pub cwd: Option<String>,
    pub title: Option<String>,
    /// Who asked, for the chat's "via ..." label: "CLI", "Claude Code", ...
    pub origin: String,
    /// The CLI's `--permission full-access`; the app refuses it unless the user allowed that in Settings.
    pub full_access: bool,
}

/// A chat started from outside, as kite-app has it.
#[derive(Debug, Clone, Default)]
pub struct Session {
    pub id: i64,
    pub title: String,
    pub agent: String,
    pub origin: String,
    /// A turn runs.
    pub working: bool,
    /// The headline of the approval it waits for in Kite.
    pub pending: Option<String>,
    /// (role, text), oldest first. Roles: user, steer (a user message sent mid-turn), assistant, tool, error.
    pub messages: Vec<(String, String)>,
}

/// Implemented by kite-app. `session`, `steer`, `queue` and `stop` fail for chats not started with `run`.
pub trait Tasks: Send + Sync {
    /// Start the chat and its first turn. Returns the chat id.
    fn run(&self, task: Task) -> anyhow::Result<i64>;
    fn session(&self, id: i64) -> anyhow::Result<Session>;
    /// The chats started from outside, newest first.
    fn list(&self) -> anyhow::Result<Vec<Session>>;
    /// A message into the running turn (no turn running: a new turn).
    fn steer(&self, id: i64, message: &str) -> anyhow::Result<()>;
    /// A message that runs as its own turn after the running one (no turn running: now).
    fn queue(&self, id: i64, message: &str) -> anyhow::Result<()>;
    fn stop(&self, id: i64) -> anyhow::Result<()>;
    /// Another installed, signed-in agent than `after`, for a task that failed with it (session_status's
    /// `next_agent`; `kite "task"` without --agent tries it once).
    fn next_agent(&self, _after: &str) -> Option<String> {
        None
    }
    /// The user lets the CLI ask for Full Access (asked before the user is, so a refused task asks nothing).
    fn full_access_allowed(&self) -> bool {
        true
    }
}

static TASKS: OnceLock<Arc<dyn Tasks>> = OnceLock::new();

/// Set once by the app. Without it these tools fail.
pub fn set_tasks(t: Arc<dyn Tasks>) {
    let _ = TASKS.set(t);
}

pub const NAMES: &[&str] = &["run_task", "session_status", "session_steer", "session_queue", "session_stop", "session_list"];

pub(crate) fn list() -> Vec<Value> {
    let tool = |name: &str, description: &str, props: Value, required: &[&str], read_only: bool| {
        json!({
            "name": name,
            "description": description,
            "inputSchema": {"type": "object", "properties": props, "required": required, "additionalProperties": false},
            "annotations": {"readOnlyHint": read_only},
        })
    };
    let id = json!({"type": "integer", "description": "Session id from run_task."});
    let message = json!({"type": "string"});
    vec![
        tool("run_task", "Hand a whole task to Kite: it starts a new chat run by one of the user's agents, which browses with the user's sign-ins and works in a folder. Returns the session id at once; follow it with session_status. The user sees the chat in Kite (labelled with your name) and answers its approvals there. Write the task self-contained: that agent does not see this conversation.",
            json!({
                "task": {"type": "string", "description": "What to do and what to report back."},
                "agent": {"type": "string", "description": "claude-code, codex, acp:<name> or openai:<provider>. Default: the cheapest installed one (claude-code when installed)."},
                "model": {"type": "string", "description": "Model for that agent. Default: its default."},
                "profile": {"type": "string", "description": "Kite profile id whose sign-ins to browse with. Default: default."},
                "cwd": {"type": "string", "description": "Absolute folder to work in. Default: Kite's folder (~/Kite)."},
                "title": {"type": "string", "description": "The chat's title. Default: the task's first line."}
            }), &["task"], false),
        tool("session_status", "How a session started with run_task is doing: status (working, waiting: an approval waits in Kite, done, error, stopped), the last step, the steps since `since`, the final answer when it is done, and after an error `next_agent`: another agent you could run the task with.",
            json!({"id": id, "since": {"type": "integer", "description": "`next` from your last session_status, to get only new steps."}}), &["id"], true),
        tool("session_steer", "Send a session a correction: it reaches the agent in its running turn (or starts a new turn when none runs).", json!({"id": id, "message": message}), &["id", "message"], false),
        tool("session_queue", "Send a session a follow-up that runs as its own turn after the running one.", json!({"id": id, "message": message}), &["id", "message"], false),
        tool("session_stop", "Stop a session's agent (and its subagents).", json!({"id": id}), &["id"], false),
        tool("session_list", "The sessions you started, newest first, with their status.", json!({}), &[], true),
    ]
}

/// "working" | "waiting" (an approval waits in Kite) | "done" | "error" | "stopped" (ended without an answer).
pub fn status(s: &Session) -> &'static str {
    if s.pending.is_some() {
        "waiting"
    } else if s.working {
        "working"
    } else if s.messages.last().is_some_and(|(role, _)| role == "error") {
        "error"
    } else if answer(s).is_some() {
        "done"
    } else {
        "stopped"
    }
}

/// The agent's last message of the latest turn (what it said after the last user message).
pub fn answer(s: &Session) -> Option<&str> {
    let turn = s.messages.iter().rposition(|(role, _)| role == "user").map_or(0, |i| i + 1);
    s.messages[turn..].iter().rev().find(|(role, text)| role == "assistant" && !text.trim().is_empty()).map(|(_, text)| text.as_str())
}

/// `session_status`: the steps (tool rows) from message `since` on; `next` is the `since` of the next call.
pub fn report(s: &Session, since: usize) -> Value {
    let steps = |from: usize| s.messages.iter().skip(from).filter(|(role, _)| role == "tool").map(|(_, text)| text.as_str());
    let status = status(s);
    let mut v = json!({
        "id": s.id,
        "title": s.title,
        "agent": s.agent,
        "origin": s.origin,
        "status": status,
        "last_step": steps(0).last(),
        "steps": steps(since).collect::<Vec<_>>(),
        "next": s.messages.len(),
    });
    if let Some(p) = &s.pending {
        v["approval"] = json!(p);
    }
    match status {
        "done" => v["answer"] = json!(answer(s)),
        "error" => v["error"] = json!(s.messages.last().map(|(_, text)| text)),
        _ => {}
    }
    v
}

/// One of [`NAMES`], else None.
pub(crate) fn call(server: &Server, name: &str, args: &Value, chat: Option<&str>) -> Option<anyhow::Result<Value>> {
    if !NAMES.contains(&name) {
        return None;
    }
    let run = || -> anyhow::Result<Value> {
        if chat.is_some() {
            bail!("{name} is for agents outside Kite; in a Kite chat use agents_start");
        }
        let tasks = TASKS.get().context("tasks are not available here")?;
        let client = server.agent();
        let full_access = match args["permission"].as_str() {
            None | Some("guard") => false,
            Some("full-access") if client == "CLI" => true,
            Some(_) => bail!("only the kite CLI can ask for `permission`: guard or full-access"),
        };
        let str_arg = |key: &str| args[key].as_str().map(str::trim).filter(|v| !v.is_empty()).map(String::from);
        if full_access && !tasks.full_access_allowed() {
            bail!("Full Access from the CLI is off. Turn on \"Allow CLI to request Full Access\" in Kite's Settings > Permissions, or leave out --permission full-access.");
        }
        // Checked before the user is asked: the card's folder is the one the task gets.
        if name == "run_task" && str_arg("cwd").is_some_and(|d| !d.starts_with('/')) {
            bail!("`cwd` must be an absolute path");
        }
        server.check(name, args.clone(), chat)?;
        let id = || args["id"].as_i64().context("missing integer argument `id`");
        // A client reaches only the sessions it started (another's may run with Full Access).
        if name != "run_task" && name != "session_list" {
            let id = id()?;
            if tasks.session(id)?.origin != client {
                bail!("no session {id}");
            }
        }
        let out = match name {
            "run_task" => {
                let task = str_arg("task").context("missing string argument `task`")?;
                let t = Task { task, agent: str_arg("agent"), model: str_arg("model"), profile: str_arg("profile"), cwd: str_arg("cwd"), title: str_arg("title"), origin: client, full_access };
                let id = tasks.run(t)?;
                json!({"id": id, "status": "working"})
            }
            "session_status" => {
                let s = tasks.session(id()?)?;
                let mut v = report(&s, args["since"].as_u64().unwrap_or(0) as usize);
                // Another agent only for a task that failed before it did anything (a rate limit, a sign-in):
                // running it again after steps could repeat what they did.
                if v["status"] == "error" && !s.messages.iter().any(|(role, _)| role == "tool") {
                    v["next_agent"] = json!(tasks.next_agent(&s.agent));
                }
                v
            }
            "session_steer" => {
                tasks.steer(id()?, s(args, "message")?)?;
                json!({"id": id()?, "sent": true})
            }
            "session_queue" => {
                tasks.queue(id()?, s(args, "message")?)?;
                json!({"id": id()?, "queued": true})
            }
            "session_stop" => {
                tasks.stop(id()?)?;
                json!({"id": id()?, "stopped": true})
            }
            _ => Value::Array(tasks.list()?.iter().filter(|s| s.origin == client).map(|s| json!({"id": s.id, "title": s.title, "agent": s.agent, "origin": s.origin, "status": status(s)})).collect()),
        };
        Ok(crate::tools::text(serde_json::to_string_pretty(&out)?))
    };
    Some(run())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(working: bool, pending: Option<&str>, messages: &[(&str, &str)]) -> Session {
        Session {
            id: 4,
            title: "Find flights".into(),
            agent: "claude-code".into(),
            origin: "CLI".into(),
            working,
            pending: pending.map(String::from),
            messages: messages.iter().map(|(r, t)| (r.to_string(), t.to_string())).collect(),
        }
    }

    #[test]
    fn status_of_a_session() {
        let cases: &[(bool, Option<&str>, &[(&str, &str)], &str)] = &[
            (true, None, &[("user", "go")], "working"),
            (true, Some("Run a command"), &[("user", "go"), ("tool", "ls")], "waiting"),
            // An approval of a browser tool can wait while the turn is marked over.
            (false, Some("Send"), &[("user", "go")], "waiting"),
            (false, None, &[("user", "go"), ("tool", "ls"), ("assistant", "Found 3.")], "done"),
            (false, None, &[("user", "go"), ("assistant", "partly"), ("error", "the agent crashed")], "error"),
            (false, None, &[("user", "go"), ("tool", "ls")], "stopped"),
            // The answer of an earlier turn is not this turn's.
            (false, None, &[("user", "go"), ("assistant", "Done."), ("user", "more"), ("tool", "ls")], "stopped"),
            // A steer does not start a new turn.
            (false, None, &[("user", "go"), ("steer", "only direct ones"), ("assistant", "Found 2.")], "done"),
            (false, None, &[], "stopped"),
        ];
        for (working, pending, messages, want) in cases {
            assert_eq!(status(&session(*working, *pending, messages)), *want, "{messages:?}");
        }
    }

    #[test]
    fn report_has_steps_since_and_the_answer_when_done() {
        let s = session(false, None, &[("user", "go"), ("tool", "open kayak.com"), ("assistant", "Looking."), ("tool", "click Search"), ("assistant", "Cheapest: 420 EUR.")]);
        let r = report(&s, 0);
        assert_eq!(r["status"], "done");
        assert_eq!(r["steps"], json!(["open kayak.com", "click Search"]));
        assert_eq!((&r["last_step"], &r["next"]), (&json!("click Search"), &json!(5)));
        assert_eq!(r["answer"], "Cheapest: 420 EUR.");
        assert_eq!(report(&s, 2)["steps"], json!(["click Search"]));
        assert_eq!(report(&s, 5)["steps"], json!([]));

        let working = report(&session(true, Some("Pay"), &[("user", "go"), ("assistant", "Paying now.")]), 0);
        assert_eq!((&working["status"], &working["approval"]), (&json!("waiting"), &json!("Pay")));
        assert!(working.get("answer").is_none(), "no answer before the turn ends");

        let failed = report(&session(false, None, &[("user", "go"), ("error", "codex is not installed")]), 0);
        assert_eq!((&failed["status"], &failed["error"]), (&json!("error"), &json!("codex is not installed")));
    }
}
