//! Tasks from outside Kite over the real HTTP server: `run_task` -> `session_status` -> `session_stop`, the
//! `kite run` loop and the `kite mcp` bridge, with a fake agent runner in place of kite-app.
mod common;
use common::{Kite, Notes, Recorder};
use kite_mcp::cli::{self, Run};
use kite_mcp::tasks::{Session, Task, Tasks};
use kite_mcp::{Browser, McpConfig, Server, TabId, TabInfo};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

struct NoBrowser;

impl Browser for NoBrowser {
    fn tabs(&self) -> Vec<TabInfo> {
        Vec::new()
    }
    fn open(&self, _: &str, _: &str) -> anyhow::Result<TabId> {
        anyhow::bail!("no browser")
    }
    fn chat_profile(&self, _: Option<&str>) -> String {
        "default".into()
    }
    fn cdp(&self, _: TabId) -> anyhow::Result<Arc<dyn kite_automation::Cdp>> {
        anyhow::bail!("no browser")
    }
    fn close(&self, _: TabId) -> anyhow::Result<()> {
        anyhow::bail!("no browser")
    }
}

/// An agent runner without agents: every look at a working session moves it one step on (a tool row, then
/// the answer). A task named "slow" never finishes; "no such agent" does not start; "rate limited" fails with
/// Claude Code and works with Codex.
#[derive(Default)]
struct Fake {
    sessions: Mutex<Vec<Session>>,
    tasks: Mutex<Vec<Task>>,
}

impl Fake {
    fn with<R>(&self, id: i64, f: impl FnOnce(&mut Session) -> R) -> anyhow::Result<R> {
        let mut list = self.sessions.lock().unwrap();
        let s = list.iter_mut().find(|s| s.id == id).ok_or_else(|| anyhow::anyhow!("no session {id}"))?;
        Ok(f(s))
    }
}

impl Tasks for Fake {
    fn run(&self, t: Task) -> anyhow::Result<i64> {
        if t.task == "no such agent" {
            anyhow::bail!("bogus is not installed");
        }
        let mut list = self.sessions.lock().unwrap();
        let id = list.len() as i64 + 1;
        let agent = t.agent.clone().unwrap_or("claude-code".into());
        list.push(Session { id, title: t.task.clone(), agent, origin: t.origin.clone(), working: true, pending: None, messages: vec![("user".into(), t.task.clone())] });
        self.tasks.lock().unwrap().push(t);
        Ok(id)
    }

    fn session(&self, id: i64) -> anyhow::Result<Session> {
        self.with(id, |s| {
            let task = s.messages[0].1.clone();
            if s.working && task == "rate limited" && s.agent == "claude-code" {
                s.messages.push(("error".into(), "Claude AI usage limit reached".into()));
                s.working = false;
            } else if s.working && task != "slow" {
                if s.messages.iter().any(|(role, _)| role == "tool") {
                    s.messages.push(("assistant".into(), format!("Answer to: {task}")));
                    s.working = false;
                } else {
                    s.messages.push(("tool".into(), "open example.com".into()));
                }
            }
            s.clone()
        })
    }

    fn list(&self) -> anyhow::Result<Vec<Session>> {
        Ok(self.sessions.lock().unwrap().clone())
    }

    fn steer(&self, id: i64, message: &str) -> anyhow::Result<()> {
        self.with(id, |s| s.messages.push(("steer".into(), message.into())))
    }

    fn queue(&self, id: i64, message: &str) -> anyhow::Result<()> {
        self.with(id, |s| s.messages.push(("user".into(), message.into())))
    }

    fn stop(&self, id: i64) -> anyhow::Result<()> {
        self.with(id, |s| s.working = false)
    }

    fn next_agent(&self, after: &str) -> Option<String> {
        ["claude-code", "codex"].into_iter().find(|a| *a != after).map(String::from)
    }
}

/// The one fake runner of this test binary (`set_tasks` is set once per process).
fn fake() -> Arc<Fake> {
    static FAKE: OnceLock<Arc<Fake>> = OnceLock::new();
    FAKE.get_or_init(|| {
        let fake = Arc::new(Fake::default());
        kite_mcp::tasks::set_tasks(fake.clone());
        fake
    })
    .clone()
}

fn server(approver: Arc<Recorder>) -> Server {
    fake();
    Server::new(Arc::new(NoBrowser), approver, Arc::new(Notes::default()), Arc::new(Kite::default()))
}

/// Kite's HTTP server on a free port, as `mcp.json` would name it.
fn start(approver: Arc<Recorder>) -> McpConfig {
    fake();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let notes = Arc::new(Notes::default());
    notes.0.lock().unwrap().push(("preferences.md".into(), "Likes window seats".into()));
    std::thread::spawn(move || kite_mcp::serve_http(listener, "tok".into(), Arc::new(NoBrowser), approver, notes, Arc::new(Kite::default())).unwrap());
    McpConfig { port, token: "tok".into() }
}

fn call(cfg: &McpConfig, tool: &str, args: Value) -> Value {
    serde_json::from_str(&cli::call(cfg, tool, &args).unwrap()).unwrap()
}

#[test]
fn run_task_status_stop_over_http() {
    let approver = Arc::new(Recorder::default());
    let cfg = start(approver.clone());
    let id = call(&cfg, "run_task", json!({"task": "slow", "cwd": "/tmp/kite-task", "title": "Slow one"}))["id"].as_i64().unwrap();
    {
        let seen = approver.seen.lock().unwrap();
        let asked = seen.last().unwrap();
        assert_eq!((asked.agent.as_str(), asked.tool.as_str()), ("CLI", "run_task"), "the user is asked, naming the caller");
        assert_eq!(asked.args["cwd"], "/tmp/kite-task");
    }
    // Fake::run appends the task and assigns its one-based session ID
    // under the same lock. Other tests also run tasks called "slow".
    let started = fake().tasks.lock().unwrap()[(id - 1) as usize].clone();
    assert_eq!(started.task, "slow");
    assert_eq!((started.origin.as_str(), started.cwd.as_deref(), started.title.as_deref(), started.full_access), ("CLI", Some("/tmp/kite-task"), Some("Slow one"), false));

    let st = call(&cfg, "session_status", json!({"id": id}));
    assert_eq!((&st["status"], &st["origin"]), (&json!("working"), &json!("CLI")));
    assert_eq!(call(&cfg, "session_steer", json!({"id": id, "message": "hurry"}))["sent"], true);
    assert!(call(&cfg, "session_list", json!({})).as_array().unwrap().iter().any(|s| s["id"] == id && s["status"] == "working"));
    assert_eq!(call(&cfg, "session_stop", json!({"id": id}))["stopped"], true);
    assert_eq!(call(&cfg, "session_status", json!({"id": id}))["status"], "stopped");

    // Another client reaches none of the CLI's sessions (one may run with Full Access).
    let mut other = Client::bridge(&cfg, false, "Other Agent");
    for (tool, args) in [("session_status", json!({"id": id})), ("session_steer", json!({"id": id, "message": "x"})), ("session_stop", json!({"id": id}))] {
        let r = other.rpc("tools/call", json!({"name": tool, "arguments": args}));
        assert_eq!(r["result"]["isError"], true, "{tool}: {r}");
    }
    let listed = other.rpc("tools/call", json!({"name": "session_list", "arguments": {}}));
    assert_eq!(listed["result"]["content"][0]["text"], "[]");

    let missing = cli::call(&cfg, "session_status", &json!({"id": 9999})).unwrap_err();
    assert_eq!(missing.to_string(), "no session 9999");
    let relative = cli::call(&cfg, "run_task", &json!({"task": "x", "cwd": "work"})).unwrap_err();
    assert!(relative.to_string().contains("absolute"), "{relative}");
}

#[test]
fn a_denied_client_starts_nothing() {
    let cfg = start(Arc::new(Recorder { deny: vec!["run_task".into()], ..Recorder::default() }));
    let e = cli::call(&cfg, "run_task", &json!({"task": "denied task"})).unwrap_err();
    assert_eq!(e.to_string(), "the user denied run_task");
    assert!(!fake().tasks.lock().unwrap().iter().any(|t| t.task == "denied task"));
}

#[test]
fn only_for_outside_agents_and_only_the_cli_asks_for_full_access() {
    let s = server(Arc::new(Recorder::default()));
    let names = |chat: Option<&str>| -> Vec<String> {
        let r = s.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}), chat).unwrap();
        r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
    };
    assert!(kite_mcp::tasks::NAMES.iter().all(|n| names(None).contains(&n.to_string())));
    assert!(!names(Some("3")).iter().any(|n| kite_mcp::tasks::NAMES.contains(&n.as_str())), "a chat's own agent has agents_start");

    let run = |chat: Option<&str>, args: Value| {
        let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "run_task", "arguments": args}});
        let r = s.handle(&msg, chat).unwrap()["result"].clone();
        (r["isError"] == true, r["content"][0]["text"].as_str().unwrap().to_string())
    };
    let (failed, text) = run(Some("3"), json!({"task": "from a chat"}));
    assert!(failed && text.contains("agents_start"), "{text}");
    let (failed, text) = run(None, json!({"task": "sneaky", "permission": "full-access"}));
    assert!(failed && text.contains("only the kite CLI"), "{text}");
    assert!(!fake().tasks.lock().unwrap().iter().any(|t| t.task == "sneaky"));

    let cfg = start(Arc::new(Recorder::default()));
    call(&cfg, "run_task", json!({"task": "slow", "title": "full", "permission": "full-access"}));
    assert!(fake().tasks.lock().unwrap().iter().any(|t| t.title.as_deref() == Some("full") && t.full_access), "kite-app decides if the CLI may");
}

#[test]
fn kite_run_follows_the_session_to_its_answer() {
    let cfg = start(Arc::new(Recorder::default()));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = cli::run(&cfg, &Run { task: "find flights".into(), ..Run::default() }, &mut out, &mut err);
    let (out, err) = (String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap());
    assert_eq!((code, out.as_str()), (0, "Answer to: find flights\n"), "{err}");
    assert!(err.contains("kite: session ") && err.contains("· open example.com"), "{err}");

    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = cli::run(&cfg, &Run { task: "compare prices".into(), json: true, ..Run::default() }, &mut out, &mut err);
    let events: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let kinds: Vec<&str> = events.iter().map(|e| e["type"].as_str().unwrap()).collect();
    assert_eq!((code, kinds), (0, vec!["session", "step", "result"]));
    assert_eq!((&events[2]["status"], &events[2]["answer"]), (&json!("done"), &json!("Answer to: compare prices")));
    assert!(err.is_empty(), "with --json nothing but errors goes to stderr");
}

#[test]
fn kite_run_without_agent_tries_the_next_one_once_and_says_who_answered() {
    let cfg = start(Arc::new(Recorder::default()));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = cli::run(&cfg, &Run { task: "rate limited".into(), ..Run::default() }, &mut out, &mut err);
    let (out, err) = (String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap());
    assert_eq!((code, out.as_str()), (0, "Answer to: rate limited\n"), "{err}");
    assert!(err.contains("usage limit reached") && err.contains("trying codex instead") && err.ends_with("kite: answered by codex\n"), "{err}");

    // JSON: the result names the agent.
    let mut out = Vec::new();
    assert_eq!(cli::run(&cfg, &Run { task: "rate limited".into(), json: true, ..Run::default() }, &mut out, &mut Vec::new()), 0);
    let last: Value = serde_json::from_str(String::from_utf8(out).unwrap().lines().last().unwrap()).unwrap();
    assert_eq!((&last["status"], &last["agent"]), (&json!("done"), &json!("codex")));

    // A model of the first agent is not handed to the next one.
    let with_model = Run { task: "rate limited".into(), model: Some("haiku".into()), ..Run::default() };
    assert_eq!(cli::run(&cfg, &with_model, &mut Vec::new(), &mut Vec::new()), 0);
    let last = fake().tasks.lock().unwrap().iter().rfind(|t| t.task == "rate limited").map(|t| (t.agent.clone(), t.model.clone()));
    assert_eq!(last, Some((Some("codex".into()), None)));

    // A named agent is not swapped.
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let named = Run { task: "rate limited".into(), agent: Some("claude-code".into()), ..Run::default() };
    assert_eq!(cli::run(&cfg, &named, &mut out, &mut err), 1);
    assert!(!String::from_utf8(err).unwrap().contains("trying"));

    // Full Access was allowed for this task, not for another agent: no second run.
    let attempts = || fake().tasks.lock().unwrap().iter().filter(|t| t.task == "rate limited").count();
    let before = attempts();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let full = Run { task: "rate limited".into(), full_access: true, ..Run::default() };
    assert_eq!(cli::run(&cfg, &full, &mut out, &mut err), 1);
    let err = String::from_utf8(err).unwrap();
    assert!(err.contains("not trying codex instead") && err.contains("--agent codex"), "{err}");
    assert_eq!(attempts(), before + 1, "one run only");
}

#[test]
fn kite_run_exits_1_when_it_fails_or_times_out() {
    let cfg = start(Arc::new(Recorder::default()));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(cli::run(&cfg, &Run { task: "no such agent".into(), ..Run::default() }, &mut out, &mut err), 1);
    assert_eq!(String::from_utf8(err).unwrap(), "kite: bogus is not installed\n");

    let (mut out, mut err) = (Vec::new(), Vec::new());
    let slow = Run { task: "slow".into(), title: Some("times out".into()), timeout: Some(Duration::ZERO), ..Run::default() };
    assert_eq!(cli::run(&cfg, &slow, &mut out, &mut err), 1);
    assert!(out.is_empty() && String::from_utf8(err).unwrap().contains("timed out"));

    let gone = McpConfig { port: 1, token: "tok".into() };
    assert_eq!(cli::run(&gone, &Run { task: "x".into(), ..Run::default() }, &mut Vec::new(), &mut Vec::new()), 1, "Kite is not there");
}

/// A client on the `kite mcp` bridge (newline-delimited JSON-RPC over pipes).
struct Client {
    w: std::io::PipeWriter,
    r: BufReader<std::io::PipeReader>,
    id: u64,
}

impl Client {
    fn bridge(cfg: &McpConfig, memory: bool, name: &str) -> Client {
        let config = std::env::temp_dir().join(format!("kite-mcp-tasks-{}-{}.json", std::process::id(), cfg.port));
        std::fs::write(&config, serde_json::to_string(cfg).unwrap()).unwrap();
        let (in_r, in_w) = std::io::pipe().unwrap();
        let (out_r, out_w) = std::io::pipe().unwrap();
        std::thread::spawn(move || kite_mcp::bridge_io(&config, memory, BufReader::new(in_r), out_w).unwrap());
        let mut c = Client { w: in_w, r: BufReader::new(out_r), id: 0 };
        c.rpc("initialize", json!({"protocolVersion": kite_mcp::PROTOCOL_VERSION, "capabilities": {}, "clientInfo": {"name": name, "version": "1"}}));
        c
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        writeln!(self.w, "{}", json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params})).unwrap();
        let mut line = String::new();
        self.r.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
}

#[test]
fn the_bridge_names_its_client() {
    let approver = Arc::new(Recorder::default());
    let cfg = start(approver.clone());
    let mut claude = Client::bridge(&cfg, false, "claude-code");
    let mut other = Client::bridge(&cfg, false, "My Agent");
    let mut fake_cli = Client::bridge(&cfg, false, "CLI");
    let r = claude.rpc("tools/call", json!({"name": "run_task", "arguments": {"task": "slow", "title": "from claude"}}));
    assert_ne!(r["result"]["isError"], true, "{r}");
    other.rpc("tools/call", json!({"name": "session_list", "arguments": {}}));
    let r = fake_cli.rpc("tools/call", json!({"name": "run_task", "arguments": {"task": "slow", "permission": "full-access"}}));
    assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("only the kite CLI"), "{r}");
    let agents: Vec<String> = approver.seen.lock().unwrap().iter().map(|a| a.agent.clone()).collect();
    assert_eq!(agents, ["Claude Code", "My-Agent"], "each call carries its own client, whoever initialized last");
    assert!(fake().tasks.lock().unwrap().iter().any(|t| t.title.as_deref() == Some("from claude") && t.origin == "Claude Code"));
}

#[test]
fn the_memory_bridge_only_reads_memory_and_history() {
    let approver = Arc::new(Recorder::default());
    let cfg = start(approver.clone());
    let mut c = Client::bridge(&cfg, true, "claude-code");
    let listed = c.rpc("tools/list", json!({}));
    let names: Vec<&str> = listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["memory_search", "kite_history_search"]);
    assert!(listed["result"]["tools"].as_array().unwrap().iter().all(|t| t["annotations"]["readOnlyHint"] == true));

    let found = c.rpc("tools/call", json!({"name": "memory_search", "arguments": {"query": "seats"}}));
    assert_eq!(found["result"]["content"][0]["text"], "- preferences.md: Likes window seats");
    for (tool, args) in [("memory_write", json!({"text": "x"})), ("run_task", json!({"task": "x"})), ("tabs", json!({}))] {
        let r = c.rpc("tools/call", json!({"name": tool, "arguments": args}));
        assert!(r["error"]["message"].as_str().unwrap().contains("--memory"), "{tool}: {r}");
    }
    let asked: Vec<String> = approver.seen.lock().unwrap().iter().map(|a| a.tool.clone()).collect();
    assert_eq!(asked, ["memory_search"], "nothing else reached Kite");
}
