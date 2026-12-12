//! Codex: `codex app-server`, JSON-RPC over stdio (v2 protocol: thread/start, turn/start).
//! Approval requests from the server become Event::Permission; respond() answers them.
use crate::proc::{self, Proc};
use crate::{action, AgentModel, Event, Session, SessionConfig};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin};
use std::sync::mpsc::{channel, Receiver};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Server request waiting for respond(): (json-rpc id, method, params).
type Pending = Arc<Mutex<HashMap<String, (Value, String, Value)>>>;
/// The running turn: (a turn was started, its id once `turn/started` named it).
type Active = Arc<Mutex<(bool, Option<String>)>>;

pub struct CodexSession {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    rx: Receiver<Event>,
    pending: Pending,
    thread_id: String,
    next_id: Arc<AtomicU64>,
    active: Active,
}

impl CodexSession {
    pub fn start(path: &Path, cfg: SessionConfig) -> anyhow::Result<Self> {
        let cmd = vec![path.to_string_lossy().into_owned(), "app-server".into()];
        let mut env = Vec::new();
        if let Some(k) = &cfg.api_key {
            env.push(("OPENAI_API_KEY", k.clone()));
        }
        let Proc { child, stdin, mut stdout, stderr } = proc::spawn(&cmd, &cfg.cwd, &env)?;

        let init = json!({"clientInfo": {"name": "kite", "title": "Kite", "version": env!("CARGO_PKG_VERSION")}});
        proc::write_json(&stdin, &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": init}))?;
        proc::wait_result(&mut stdout, 1).map_err(|e| anyhow::anyhow!("codex: {e} {}", proc::exit_error(&stderr)))?;
        proc::write_json(&stdin, &json!({"jsonrpc": "2.0", "method": "initialized"}))?;
        let (method, mut params) = ("thread/start", thread_params(&cfg));
        let method = match &cfg.resume {
            Some(id) => {
                params["threadId"] = json!(id);
                "thread/resume"
            }
            None => method,
        };
        proc::write_json(&stdin, &json!({"jsonrpc": "2.0", "id": 2, "method": method, "params": params}))?;
        let res = proc::wait_result(&mut stdout, 2).map_err(|e| anyhow::anyhow!("codex {method}: {e}"))?;
        let thread_id = res["thread"]["id"].as_str().unwrap_or("").to_string();

        let (tx, rx) = channel();
        // The model the thread runs (Codex's default when none was asked for).
        if let Some(m) = res["model"].as_str().filter(|m| !m.is_empty()) {
            let _ = tx.send(Event::Model(m.to_string()));
        }
        let pending: Pending = Arc::default();
        let active: Active = Arc::default();
        let (pend, w, act) = (pending.clone(), stdin.clone(), active.clone());
        std::thread::spawn(move || {
            let mut items: HashMap<String, Value> = HashMap::new();
            let mut last_done = true;
            while let Some(v) = proc::read_json(&mut stdout) {
                let mut events = Vec::new();
                match (v.get("method").and_then(Value::as_str), v.get("id")) {
                    (Some(method), Some(id)) => match approval_action(method, &v["params"], &items, &cfg) {
                        Some(a) => {
                            let pid = proc::id_str(id);
                            pend.lock().unwrap().insert(pid.clone(), (id.clone(), method.to_string(), v["params"].clone()));
                            events.push(Event::Permission { id: pid, action: a });
                        }
                        None => {
                            let err = json!({"code": -32601, "message": format!("kite does not handle {method}")});
                            let _ = proc::write_json(&w, &json!({"jsonrpc": "2.0", "id": id, "error": err}));
                        }
                    },
                    (Some(method), None) => {
                        match method {
                            "turn/started" => *act.lock().unwrap() = (true, v["params"]["turn"]["id"].as_str().map(String::from)),
                            "turn/completed" => *act.lock().unwrap() = (false, None),
                            _ => {}
                        }
                        events = parse_notification(method, &v["params"], &mut items)
                    }
                    (None, _) => {
                        if let Some(err) = v.get("error") {
                            *act.lock().unwrap() = (false, None);
                            events.push(Event::Error(err["message"].as_str().unwrap_or("codex error").to_string()));
                            events.push(Event::Done { cost_usd: None });
                        }
                    }
                }
                for e in events {
                    last_done = matches!(e, Event::Done { .. });
                    if tx.send(e).is_err() {
                        return;
                    }
                }
            }
            if !last_done {
                let _ = tx.send(Event::Error(proc::exit_error(&stderr)));
            }
        });
        Ok(CodexSession { child, stdin, rx, pending, thread_id, next_id: Arc::new(AtomicU64::new(10)), active })
    }
}

/// `turn/start`, or `turn/steer` into the running turn.
fn prompt(stdin: &Mutex<ChildStdin>, next_id: &AtomicU64, active: &Mutex<(bool, Option<String>)>, thread: &str, text: &str) -> anyhow::Result<()> {
    let id = next_id.fetch_add(1, Ordering::Relaxed);
    let input = json!([{"type": "text", "text": text, "text_elements": []}]);
    // A turn just started has no id until `turn/started`: wait a little for it.
    let deadline = Instant::now() + Duration::from_secs(3);
    let turn = loop {
        let (started, turn) = active.lock().unwrap().clone();
        if !started || turn.is_some() || Instant::now() > deadline {
            break turn;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let msg = match turn {
        Some(turn) => json!({"jsonrpc": "2.0", "id": id, "method": "turn/steer", "params": {"threadId": thread, "input": input, "expectedTurnId": turn}}),
        None => {
            *active.lock().unwrap() = (true, None);
            json!({"jsonrpc": "2.0", "id": id, "method": "turn/start", "params": {"threadId": thread, "input": input}})
        }
    };
    proc::write_json(stdin, &msg)
}

impl Session for CodexSession {
    fn send(&mut self, text: &str) -> anyhow::Result<()> {
        prompt(&self.stdin, &self.next_id, &self.active, &self.thread_id, text)
    }

    fn sender(&self) -> crate::Sender {
        let (stdin, next_id, active, thread) = (self.stdin.clone(), self.next_id.clone(), self.active.clone(), self.thread_id.clone());
        Box::new(move |text| prompt(&stdin, &next_id, &active, &thread, text))
    }

    fn next_event(&mut self) -> Option<Event> {
        self.rx.recv().ok()
    }

    fn respond(&mut self, permission_id: &str, allow: bool) -> anyhow::Result<()> {
        let (id, method, params) = self
            .pending
            .lock()
            .unwrap()
            .remove(permission_id)
            .ok_or_else(|| anyhow::anyhow!("no pending permission {permission_id}"))?;
        let result = approval_result(&method, &params, allow);
        proc::write_json(&self.stdin, &json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    fn stopper(&self) -> Box<dyn Fn() + Send> {
        let pid = self.child.id();
        Box::new(move || proc::kill_group(pid))
    }

    fn stop(&mut self) {
        proc::kill_group(self.child.id());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn resume_id(&self) -> Option<String> {
        Some(self.thread_id.clone()).filter(|id| !id.is_empty())
    }
}

impl Drop for CodexSession {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The models `codex app-server` offers (`model/list`), default first, each with the efforts it takes.
pub fn models() -> anyhow::Result<Vec<(AgentModel, Vec<String>)>> {
    let cmd = vec!["codex".to_string(), "app-server".into()];
    let home = PathBuf::from(std::env::var("HOME")?);
    let Proc { mut child, stdin, mut stdout, stderr } = proc::spawn(&cmd, &home, &[])?;
    let init = json!({"clientInfo": {"name": "kite", "title": "Kite", "version": env!("CARGO_PKG_VERSION")}});
    let result = (|| {
        proc::write_json(&stdin, &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": init}))?;
        proc::wait_result(&mut stdout, 1).map_err(|e| anyhow::anyhow!("codex: {e} {}", proc::exit_error(&stderr)))?;
        proc::write_json(&stdin, &json!({"jsonrpc": "2.0", "method": "initialized"}))?;
        let mut id = 1;
        model_pages(|cursor| {
            id += 1;
            let params = cursor.map_or_else(|| json!({}), |c| json!({"cursor": c}));
            proc::write_json(&stdin, &json!({"jsonrpc": "2.0", "id": id, "method": "model/list", "params": params}))?;
            proc::wait_result(&mut stdout, id).map_err(|e| anyhow::anyhow!("codex model/list: {e}"))
        })
    })();
    proc::kill_group(child.id());
    let _ = child.kill();
    let _ = child.wait();
    result
}

/// A server can page the list and put the default on a later page.
fn model_pages(mut next: impl FnMut(Option<&str>) -> anyhow::Result<Value>) -> anyhow::Result<Vec<(AgentModel, Vec<String>)>> {
    let mut seen = HashSet::new();
    let mut cursor = None;
    let mut data = Vec::new();
    loop {
        let mut page = next(cursor.as_deref())?;
        let rows = page["data"].as_array_mut().ok_or_else(|| anyhow::anyhow!("codex model/list: missing data"))?;
        data.append(rows);
        let Some(c) = page["nextCursor"].as_str().filter(|c| !c.is_empty()) else { break };
        anyhow::ensure!(seen.insert(c.to_owned()), "codex model/list: repeated cursor");
        cursor = Some(c.to_owned());
    }
    Ok(parse_models(&Value::Array(data)))
}

/// The `model/list` reply: `data[]` with `model`, `displayName`, `isDefault`, `supportedReasoningEfforts`.
fn parse_models(reply: &Value) -> Vec<(AgentModel, Vec<String>)> {
    let mut list: Vec<(bool, AgentModel, Vec<String>)> = reply
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m["model"].as_str().filter(|m| !m.is_empty())?.to_string();
            let name = m["displayName"].as_str().filter(|n| !n.is_empty()).unwrap_or(&id).to_string();
            let efforts = m["supportedReasoningEfforts"].as_array().into_iter().flatten();
            let efforts = efforts.filter_map(|e| e["reasoningEffort"].as_str().map(String::from)).collect();
            Some((!m["isDefault"].as_bool().unwrap_or(false), AgentModel { id, name }, efforts))
        })
        .collect();
    list.sort_by_key(|(not_default, ..)| *not_default);
    let mut ids = HashSet::new();
    list.into_iter().filter(|(_, m, _)| ids.insert(m.id.clone())).map(|(_, m, e)| (m, e)).collect()
}

/// Ask for everything that is not a known-safe read; sandbox writes to the project.
/// Full Access: approvals still go to Kite (which allows them at once, so Kite stays the one
/// place that decides), but Codex's own workspace-write sandbox would still block writes outside
/// the project, so the sandbox is widened to danger-full-access. Read once at thread start: a
/// mode change reaches Codex at its next session.
pub fn thread_params(cfg: &SessionConfig) -> Value {
    let sandbox = if cfg.full_access { "danger-full-access" } else { "workspace-write" };
    let mut p = json!({
        "cwd": cfg.cwd,
        "approvalPolicy": "untrusted",
        "sandbox": sandbox,
        "model": cfg.model,
    });
    if !cfg.mcp_url.is_empty() {
        // Kite's server checks every browser tool through kite-perm itself: Codex must not ask again.
        p["config"] = json!({"mcp_servers": {"kite": {
            "url": cfg.mcp_url,
            "default_tools_approval_mode": "approve",
            // A tool call waits for the user's approval; Codex's default gives up after 60 s and calls again.
            "tool_timeout_sec": 3600,
            "http_headers": {"Authorization": format!("Bearer {}", cfg.mcp_token)},
        }}});
    }
    // One of the model's `supportedReasoningEfforts` (Kite publishes Codex's own values).
    if let Some(e) = &cfg.effort {
        p["config"]["model_reasoning_effort"] = json!(e);
    }
    // The user's servers: Codex asks before their tools (an approval to Kite).
    for m in cfg.mcp_servers.iter().filter(|m| m.name != "kite") {
        let env: serde_json::Map<String, Value> = m.env.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
        p["config"]["mcp_servers"][&m.name] = match m.command.split_first() {
            Some((cmd, args)) => json!({"command": cmd, "args": args, "env": env}),
            None => json!({"url": m.url}),
        };
    }
    p
}

pub fn approval_action(method: &str, params: &Value, items: &HashMap<String, Value>, cfg: &SessionConfig) -> Option<kite_perm::Action> {
    let tool = match method {
        "item/commandExecution/requestApproval" => "commandExecution",
        "item/fileChange/requestApproval" => "fileChange",
        "item/permissions/requestApproval" => "permissions",
        "mcpServer/elicitation/request" => "mcpElicitation",
        _ => return None,
    };
    let mut args = params.clone();
    if tool == "mcpElicitation" {
        // Rules for a user MCP server's tools are per server (`mcp__<server>`).
        return Some(action("codex", &format!("mcp__{}", params["serverName"].as_str().unwrap_or("")), args, cfg));
    }
    if tool == "fileChange" {
        // The request has no paths; they are on the item announced by item/started.
        let item = params["itemId"].as_str().and_then(|i| items.get(i));
        args["changes"] = item.map(|i| i["changes"].clone()).unwrap_or(Value::Null);
    }
    Some(action("codex", tool, args, cfg))
}

pub fn approval_result(method: &str, params: &Value, allow: bool) -> Value {
    match method {
        "item/permissions/requestApproval" if allow => json!({"permissions": params["permissions"], "scope": "turn"}),
        "item/permissions/requestApproval" => json!({"permissions": {}}),
        "mcpServer/elicitation/request" => json!({"action": if allow { "accept" } else { "decline" }}),
        _ => json!({"decision": if allow { "accept" } else { "decline" }}),
    }
}

/// The key in `items` of the agent message the last text came from.
const LAST_MESSAGE: &str = "kite:last agent message";

/// Notifications to events. `items` remembers started items (file changes need them later).
pub fn parse_notification(method: &str, p: &Value, items: &mut HashMap<String, Value>) -> Vec<Event> {
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    match method {
        "model/rerouted" | "thread/started" => {
            let model = if method == "model/rerouted" { &p["toModel"] } else { &p["model"] };
            model.as_str().filter(|m| !m.is_empty()).map(|m| Event::Model(m.into())).into_iter().collect()
        }
        // Two agent messages in a row (no tool call between) are one bubble in Kite: keep them apart.
        "item/agentMessage/delta" => {
            let id = json!(s(&p["itemId"]));
            let before = items.insert(LAST_MESSAGE.into(), id.clone());
            let gap = if before.is_some_and(|b| b != id) { "\n\n" } else { "" };
            vec![Event::Text(format!("{gap}{}", s(&p["delta"])))]
        }
        "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => vec![Event::Thinking(s(&p["delta"]))],
        "item/started" => {
            let it = &p["item"];
            let id = s(&it["id"]);
            items.insert(id.clone(), it.clone());
            if it["type"] != "agentMessage" && it["type"] != "reasoning" {
                items.remove(LAST_MESSAGE);
            }
            let (name, input) = match it["type"].as_str().unwrap_or("") {
                "commandExecution" => ("commandExecution".to_string(), json!({"command": it["command"], "cwd": it["cwd"]})),
                "fileChange" => ("fileChange".to_string(), json!({"changes": it["changes"]})),
                "mcpToolCall" => (format!("mcp__{}__{}", s(&it["server"]), s(&it["tool"])), it["arguments"].clone()),
                "webSearch" => ("webSearch".to_string(), json!({"query": it["query"]})),
                _ => return vec![],
            };
            vec![Event::ToolCall { id, name, input, parent: None }]
        }
        "item/completed" => {
            let it = &p["item"];
            let id = s(&it["id"]);
            items.remove(&id);
            let status = s(&it["status"]);
            let failed = status == "failed" || status == "declined";
            match it["type"].as_str().unwrap_or("") {
                "commandExecution" => {
                    let code = it["exitCode"].as_i64();
                    vec![Event::ToolResult { id, output: s(&it["aggregatedOutput"]), is_error: failed || code.is_some_and(|c| c != 0) }]
                }
                "fileChange" => vec![Event::ToolResult { id, output: status, is_error: failed }],
                "mcpToolCall" => {
                    let output = if it["error"].is_object() {
                        s(&it["error"]["message"])
                    } else {
                        let blocks = it["result"]["content"].as_array().cloned().unwrap_or_default();
                        blocks.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n")
                    };
                    vec![Event::ToolResult { id, output, is_error: failed || it["error"].is_object() }]
                }
                "webSearch" => vec![Event::ToolResult { id, output: it["results"].to_string(), is_error: false }],
                _ => vec![],
            }
        }
        "error" if p["willRetry"] != true => vec![Event::Error(s(&p["error"]["message"]))],
        "turn/completed" => {
            items.remove(LAST_MESSAGE);
            let mut out = Vec::new();
            if p["turn"]["status"] == "failed" {
                out.push(Event::Error(s(&p["turn"]["error"]["message"])));
            }
            out.push(Event::Done { cost_usd: None });
            out
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(line: &str, items: &mut HashMap<String, Value>) -> Vec<Event> {
        let v: Value = serde_json::from_str(line).unwrap();
        parse_notification(v["method"].as_str().unwrap(), &v["params"], items)
    }

    #[test]
    fn agent_messages_in_a_row_are_kept_apart() {
        let mut items = HashMap::new();
        let delta = |item: &str, text: &str| format!(r#"{{"method": "item/agentMessage/delta", "params": {{"itemId": "{item}", "delta": "{text}"}}}}"#);
        let texts = |e: Vec<Event>| e.into_iter().map(|e| if let Event::Text(t) = e { t } else { panic!() }).collect::<String>();
        assert_eq!(texts(n(&delta("m1", "Waiting."), &mut items)), "Waiting.");
        assert_eq!(texts(n(&delta("m1", " Still."), &mut items)), " Still.");
        assert_eq!(texts(n(&delta("m2", "Page two"), &mut items)), "\n\nPage two");
        // After a tool call, or in the next turn, the text starts a message of its own.
        n(r#"{"method": "item/started", "params": {"item": {"type": "mcpToolCall", "id": "c1", "server": "kite", "tool": "wait", "arguments": {}}}}"#, &mut items);
        assert_eq!(texts(n(&delta("m3", "Done"), &mut items)), "Done");
        n(r#"{"method": "turn/completed", "params": {"turn": {"status": "completed"}}}"#, &mut items);
        assert_eq!(texts(n(&delta("m4", "Next"), &mut items)), "Next");
    }

    #[test]
    fn recorded_turn() {
        let mut items = HashMap::new();
        let e = n(r#"{"method": "item/started", "params": {"item": {"type": "commandExecution", "id": "exec-edd8", "command": "/bin/zsh -lc 'echo hi > hello.txt'", "cwd": "/tmp/kite-cx/work", "processId": null, "source": "agent", "status": "inProgress", "commandActions": [{"type": "unknown", "command": "echo hi > hello.txt"}]}, "threadId": "t", "turnId": "u", "startedAtMs": 1}}"#, &mut items);
        assert!(matches!(&e[..], [Event::ToolCall { id, name, .. }] if id == "exec-edd8" && name == "commandExecution"));
        let e = n(r#"{"method": "item/completed", "params": {"item": {"type": "commandExecution", "id": "exec-edd8", "command": "/bin/zsh -lc 'echo hi > hello.txt'", "cwd": "/tmp/kite-cx/work", "status": "completed", "commandActions": [], "aggregatedOutput": "", "exitCode": 0, "durationMs": 0}, "threadId": "t", "turnId": "u", "completedAtMs": 2}}"#, &mut items);
        assert!(matches!(&e[..], [Event::ToolResult { is_error: false, .. }]));
        let e = n(r#"{"method": "item/agentMessage/delta", "params": {"threadId": "t", "turnId": "u", "itemId": "msg_1", "delta": "DONE"}}"#, &mut items);
        assert!(matches!(&e[..], [Event::Text(t)] if t == "DONE"));
        let e = n(r#"{"method": "turn/completed", "params": {"threadId": "t", "turn": {"id": "u", "items": [], "status": "completed", "error": null}}}"#, &mut items);
        assert!(matches!(&e[..], [Event::Done { cost_usd: None }]));
        let e = n(r#"{"method": "turn/completed", "params": {"threadId": "t", "turn": {"id": "u", "items": [], "status": "failed", "error": {"message": "usage limit"}}}}"#, &mut items);
        assert!(matches!(&e[..], [Event::Error(m), Event::Done { .. }] if m == "usage limit"));
    }

    #[test]
    fn approvals() {
        let cfg = SessionConfig { cwd: "/p".into(), ..Default::default() };
        let mut items = HashMap::new();
        n(r#"{"method":"item/started","params":{"item":{"type":"fileChange","id":"call_1","changes":[{"path":"/p/a.txt","kind":{"type":"add"},"diff":"hi"}],"status":"inProgress"}}}"#, &mut items);
        let req: Value = serde_json::from_str(r#"{"method": "item/fileChange/requestApproval", "id": 3, "params": {"threadId": "t", "turnId": "u", "itemId": "call_1", "startedAtMs": 1}}"#).unwrap();
        let a = approval_action("item/fileChange/requestApproval", &req["params"], &items, &cfg).unwrap();
        assert_eq!(a.tool, "fileChange");
        assert_eq!(a.args["changes"][0]["path"], "/p/a.txt");
        assert_eq!(a.project_root.as_deref(), Some(Path::new("/p")));

        let req: Value = serde_json::from_str(r#"{"method": "item/commandExecution/requestApproval", "id": 1, "params": {"kind": "command", "threadId": "t", "turnId": "u", "itemId": "exec-1", "startedAtMs": 1, "command": "/bin/zsh -lc 'echo hi > hello.txt'", "cwd": "/tmp/kite-cx/work"}}"#).unwrap();
        let a = approval_action("item/commandExecution/requestApproval", &req["params"], &items, &cfg).unwrap();
        assert_eq!(a.tool, "commandExecution");
        assert_eq!(a.args["command"], "/bin/zsh -lc 'echo hi > hello.txt'");
        // The command runs in /tmp/kite-cx/work, outside the project /p: its redirect writes outside.
        assert_eq!(kite_perm::classify(&a), kite_perm::Category::ShellDestructive);
        let mut ls = a.clone();
        ls.args["command"] = json!("/bin/zsh -lc 'ls'");
        assert_eq!(kite_perm::classify(&ls), kite_perm::Category::Shell, "cwd outside the project is not a read");
        assert_eq!(kite_perm::describe(&ls).rows.iter().find(|(l, _)| l == "Cwd").map(|(_, v)| v.as_str()), Some("/tmp/kite-cx/work"));
        assert!(approval_action("item/tool/call", &Value::Null, &items, &cfg).is_none());

        assert_eq!(approval_result("item/commandExecution/requestApproval", &Value::Null, true), json!({"decision": "accept"}));
        assert_eq!(approval_result("item/fileChange/requestApproval", &Value::Null, false), json!({"decision": "decline"}));
    }

    #[test]
    fn never_full_access() {
        let p = thread_params(&SessionConfig { cwd: "/p".into(), mcp_url: "http://x/mcp".into(), ..Default::default() });
        assert_eq!(p["sandbox"], "workspace-write");
        assert_eq!(p["approvalPolicy"], "untrusted");
        assert_eq!(p["config"]["mcp_servers"]["kite"]["url"], "http://x/mcp");
        let cfg = SessionConfig {
            cwd: "/p".into(),
            mcp_servers: vec![crate::McpServer { name: "fs".into(), command: vec!["fs-mcp".into(), "-v".into()], ..Default::default() }],
            ..Default::default()
        };
        assert_eq!(thread_params(&cfg)["config"]["mcp_servers"]["fs"], json!({"command": "fs-mcp", "args": ["-v"], "env": {}}));
    }

    #[test]
    fn steer_goes_into_the_running_turn() {
        let path = std::env::temp_dir().join(format!("kite-codex-steer-{}", std::process::id()));
        let mut child = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(format!("cat > {}", path.display()))
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = Mutex::new(child.stdin.take().unwrap());
        let (ids, active) = (AtomicU64::new(1), Mutex::new((false, None)));
        prompt(&stdin, &ids, &active, "t", "first").unwrap();
        assert_eq!(*active.lock().unwrap(), (true, None));
        *active.lock().unwrap() = (true, Some("u1".to_string()));
        prompt(&stdin, &ids, &active, "t", "go left").unwrap();
        drop(stdin);
        child.wait().unwrap();
        let lines: Vec<Value> = std::fs::read_to_string(&path).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        let _ = std::fs::remove_file(&path);
        assert_eq!(lines[0]["method"], "turn/start");
        assert_eq!(lines[1]["method"], "turn/steer");
        assert_eq!(lines[1]["params"]["expectedTurnId"], "u1");
        assert_eq!(lines[1]["params"]["input"][0]["text"], "go left");
    }

    #[test]
    fn full_access_widens_only_the_sandbox() {
        let p = thread_params(&SessionConfig { cwd: "/p".into(), full_access: true, ..Default::default() });
        assert_eq!(p["sandbox"], "danger-full-access");
        assert_eq!(p["approvalPolicy"], "untrusted", "approvals still go to Kite");
    }

    #[test]
    fn effort_goes_into_the_thread_config() {
        let p = thread_params(&SessionConfig { cwd: "/p".into(), ..Default::default() });
        assert!(p["config"]["model_reasoning_effort"].is_null());
        let p = thread_params(&SessionConfig { cwd: "/p".into(), effort: Some("low".into()), ..Default::default() });
        assert_eq!(p["config"]["model_reasoning_effort"], "low");
        let p = thread_params(&SessionConfig { cwd: "/p".into(), effort: Some("ultra".into()), ..Default::default() });
        assert_eq!(p["config"]["model_reasoning_effort"], "ultra");
    }

    #[test]
    fn model_pages_follow_cursors_and_reject_loops() {
        let list = model_pages(|cursor| Ok(match cursor {
            None => json!({"data": [{"model":"old"}], "nextCursor":"more"}),
            Some("more") => json!({"data": [{"model":"new","isDefault":true}, {"model":"old"}]}),
            _ => panic!("bad cursor"),
        })).unwrap();
        assert_eq!(list.iter().map(|(m, _)| m.id.as_str()).collect::<Vec<_>>(), ["new", "old"]);
        assert!(model_pages(|_| Ok(json!({"data":[], "nextCursor":"again"}))).is_err());
    }

    #[test]
    fn reroute_reports_the_effective_model() {
        let events = parse_notification("model/rerouted", &json!({"fromModel":"a","toModel":"b"}), &mut HashMap::new());
        assert!(matches!(&events[..], [Event::Model(m)] if m == "b"));
    }

    #[test]
    fn model_list_keeps_names_and_efforts_default_first() {
        // Trimmed from codex 0.174 `model/list`.
        let reply = json!({"data": [
            {"model": "gpt-6.2-astra", "displayName": "GPT-6.2-Astra", "isDefault": false,
             "supportedReasoningEfforts": [{"reasoningEffort": "low"}, {"reasoningEffort": "ultra"}]},
            {"model": "gpt-6.2-sol", "displayName": "GPT-6.2-Sol", "isDefault": true,
             "supportedReasoningEfforts": [{"reasoningEffort": "low"}, {"reasoningEffort": "xhigh"}, {"reasoningEffort": "max"}]},
        ], "nextCursor": null});
        let list = parse_models(&reply["data"]);
        assert_eq!(list[0], (AgentModel { id: "gpt-6.2-sol".into(), name: "GPT-6.2-Sol".into() }, vec!["low".into(), "xhigh".into(), "max".into()]));
        assert_eq!(list[1].0.name, "GPT-6.2-Astra");
        assert_eq!(list[1].1, ["low", "ultra"]);
    }
}
