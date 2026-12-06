//! The `kite` command: Kite's own binary run with a task or a subcommand, before the browser starts. It talks to
//! the running Kite over the local MCP server (`mcp.json`: port and token) as the client "CLI", with the same
//! tools outside agents get (`run_task`, `session_*`, `memory_search`, `kite_history_search`).
use crate::{bridge, config_path, post, McpConfig};
use anyhow::{bail, Context};
use kite_agents::external;
use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const USAGE: &str = "Usage:
  kite \"task\"                       run a task in Kite and print the answer (same as kite run)
  kite run \"task\" [flags]
      --agent claude-code|codex|acp:<name>|openai:<provider>
      --model <model>   --profile <profile>   --title <title>
      --cwd <folder>                 the chat's folder (default: ~/Kite)
      --permission guard|full-access full-access needs Settings > Permissions > Allow CLI to request Full Access
      --timeout 90s|10m|2h           give up waiting (the session keeps running in Kite)
      --json                         events as JSON lines on stdout
  kite session list
  kite session status <id>
  kite session steer <id> \"message\"  into the running turn
  kite session queue <id> \"message\"  as its own turn, after the running one
  kite session stop <id>
  kite memory search \"query\"
  kite history search \"query\"
  kite mcp [--memory]                MCP server on stdio for other agents (--memory: read-only memory and history)
  kite guide                         how agents should use Kite (works without Kite running)
  kite guide --install-skill         put the kite-browser skill into Claude Code's and Codex's skills
  kite <url>                         open a page in Kite

Exit codes: 0 done, 1 failed or timed out, 2 bad usage.";

#[derive(Debug, PartialEq)]
pub enum Cmd {
    /// No command: start the browser (a URL argument opens in it).
    Gui,
    Help,
    Version,
    Mcp { memory: bool },
    /// Print the guide for agents; `install`: install the entry skill instead.
    Guide { install: bool },
    Run(Run),
    /// Call one tool and print its answer (`session ...`, `memory search`, `history search`).
    Tool { name: &'static str, args: Value },
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Run {
    pub task: String,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub profile: Option<String>,
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub full_access: bool,
    pub json: bool,
    pub timeout: Option<Duration>,
}

const RUN_FLAGS: &[&str] = &["--agent", "--model", "--profile", "--cwd", "--title", "--permission", "--timeout", "--json"];

/// The arguments after the program name. Err: what is wrong with them (exit code 2).
pub fn parse(args: &[String]) -> Result<Cmd, String> {
    let Some(first) = args.first() else { return Ok(Cmd::Gui) };
    let rest = &args[1..];
    let words: Vec<&str> = rest.iter().map(String::as_str).collect();
    match first.as_str() {
        "help" | "--help" | "-h" => Ok(Cmd::Help),
        "--version" | "-V" => Ok(Cmd::Version),
        "mcp" => match words[..] {
            [] => Ok(Cmd::Mcp { memory: false }),
            ["--memory"] => Ok(Cmd::Mcp { memory: true }),
            _ => Err("usage: kite mcp [--memory]".into()),
        },
        "guide" => match words[..] {
            [] => Ok(Cmd::Guide { install: false }),
            ["--install-skill"] => Ok(Cmd::Guide { install: true }),
            _ => Err("usage: kite guide [--install-skill]".into()),
        },
        "run" => parse_run(rest),
        "session" => {
            let id = |v: &str| v.parse::<i64>().map_err(|_| format!("`{v}` is not a session id"));
            match words[..] {
                ["list"] => Ok(Cmd::Tool { name: "session_list", args: json!({}) }),
                ["status", v] => Ok(Cmd::Tool { name: "session_status", args: json!({"id": id(v)?}) }),
                ["stop", v] => Ok(Cmd::Tool { name: "session_stop", args: json!({"id": id(v)?}) }),
                ["steer", v, message] => Ok(Cmd::Tool { name: "session_steer", args: json!({"id": id(v)?, "message": message}) }),
                ["queue", v, message] => Ok(Cmd::Tool { name: "session_queue", args: json!({"id": id(v)?, "message": message}) }),
                _ => Err("usage: kite session list | status <id> | steer <id> \"message\" | queue <id> \"message\" | stop <id>".into()),
            }
        }
        "memory" | "history" => match words[..] {
            ["search", query] => Ok(Cmd::Tool { name: if first == "memory" { "memory_search" } else { "kite_history_search" }, args: json!({"query": query}) }),
            _ => Err(format!("usage: kite {first} search \"query\"")),
        },
        f if RUN_FLAGS.contains(&f.split('=').next().unwrap()) => parse_run(args),
        // Other switches are the browser's (CEF).
        f if f.starts_with('-') => Ok(Cmd::Gui),
        // Several words: a task. One word is a URL or a file for the browser (`kite run` takes one-word tasks).
        f if f.split_whitespace().count() > 1 => parse_run(args),
        _ => Ok(Cmd::Gui),
    }
}

fn parse_run(args: &[String]) -> Result<Cmd, String> {
    let mut run = Run::default();
    let mut task = None;
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        i += 1;
        if !arg.starts_with("--") {
            if task.replace(arg.clone()).is_some() {
                return Err("one task, in quotes".into());
            }
            continue;
        }
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) => (f, Some(v.to_string())),
            None => (arg.as_str(), None),
        };
        if flag == "--json" {
            run.json = true;
            continue;
        }
        if !RUN_FLAGS.contains(&flag) {
            return Err(format!("unknown flag {flag}"));
        }
        let value = match inline {
            Some(v) => v,
            None => {
                i += 1;
                args.get(i - 1).cloned().ok_or(format!("{flag} needs a value"))?
            }
        };
        match flag {
            "--agent" => run.agent = Some(value),
            "--model" => run.model = Some(value),
            "--profile" => run.profile = Some(value),
            "--cwd" => run.cwd = Some(value),
            "--title" => run.title = Some(value),
            "--permission" => {
                run.full_access = match value.as_str() {
                    "guard" => false,
                    "full-access" => true,
                    _ => return Err("--permission is guard or full-access".into()),
                }
            }
            _ => run.timeout = Some(parse_duration(&value).ok_or("--timeout is a time like 90s, 10m or 2h")?),
        }
    }
    run.task = task.filter(|t| !t.trim().is_empty()).ok_or("no task given")?;
    Ok(Cmd::Run(run))
}

/// "90" or "90s", "10m", "2h".
fn parse_duration(text: &str) -> Option<Duration> {
    let (number, unit) = match text.char_indices().last()? {
        (i, 's') => (&text[..i], 1),
        (i, 'm') => (&text[..i], 60),
        (i, 'h') => (&text[..i], 3600),
        _ => (text, 1),
    };
    Some(Duration::from_secs(number.parse::<u64>().ok()?.checked_mul(unit)?))
}

/// What a finished `kite run` exits with, from the session's last status.
pub fn exit_code(status: &str) -> i32 {
    if status == "done" {
        0
    } else {
        1
    }
}

/// Run the command in `args` (after the program name). None: no command, start the browser.
pub fn main(args: &[String]) -> Option<i32> {
    let cmd = match parse(args) {
        Ok(cmd) => cmd,
        Err(e) => {
            eprintln!("kite: {e}\n\n{USAGE}");
            return Some(2);
        }
    };
    let done = match cmd {
        Cmd::Gui => return None,
        Cmd::Help => {
            println!("{USAGE}");
            Ok(0)
        }
        Cmd::Version => {
            println!("kite {}", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        Cmd::Mcp { memory } => bridge(&config_path(), memory).map(|()| 0),
        Cmd::Guide { install: false } => {
            print!("{}", guide(&external::skill_paths(&home())));
            Ok(0)
        }
        Cmd::Guide { install: true } => external::install_skill(&home()).map(|dirs| {
            for dir in dirs {
                println!("installed {}", dir.display());
            }
            0
        }),
        Cmd::Run(r) => connect(true).map(|cfg| run(&cfg, &r, &mut std::io::stdout(), &mut std::io::stderr())),
        Cmd::Tool { name, args } => connect(false).and_then(|cfg| call(&cfg, name, &args)).map(|text| {
            println!("{text}");
            0
        }),
    };
    Some(done.unwrap_or_else(|e| {
        eprintln!("kite: {e:#}");
        1
    }))
}

pub const GUIDE: &str = include_str!("../../kite-app/skills/external/kite-browser/GUIDE.md");

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

/// [`GUIDE`], after a note when an installed kite-browser skill (of `skills`) is older than the one in this binary.
pub fn guide(skills: &[PathBuf]) -> String {
    let old = external::outdated_skills(skills);
    if old.is_empty() {
        return GUIDE.to_string();
    }
    let list: Vec<String> = old.iter().map(|p| p.display().to_string()).collect();
    format!("Note: a newer kite-browser skill is available ({} is older). Refresh it with `kite guide --install-skill` (or Kite › Settings › MCP servers › Use Kite with ... › Connect).\n\n{GUIDE}", list.join(", "))
}

/// The running Kite's server. `launch`: start Kite when it is not running and wait for it.
fn connect(launch: bool) -> anyhow::Result<McpConfig> {
    if let Some(cfg) = running() {
        return Ok(cfg);
    }
    if !launch {
        bail!("Kite is not running");
    }
    let app = bundle().context("Kite is not running")?;
    eprintln!("kite: starting Kite");
    // -g: in the background, the terminal keeps the keyboard.
    std::process::Command::new("open").arg("-g").arg(app).status().context("cannot start Kite")?;
    for _ in 0..120 {
        std::thread::sleep(Duration::from_millis(250));
        if let Some(cfg) = running() {
            return Ok(cfg);
        }
    }
    bail!("Kite did not start its MCP server (is Kite AI off in Settings?)")
}

/// `mcp.json`, when its server answers (a Kite that crashed leaves the file behind).
fn running() -> Option<McpConfig> {
    let cfg: McpConfig = serde_json::from_str(&std::fs::read_to_string(config_path()).ok()?).ok()?;
    post(&cfg, "", r#"{"jsonrpc":"2.0","id":0,"method":"ping"}"#).ok()?;
    Some(cfg)
}

/// The `Kite.app` this binary is in (through the `kite` symlink too). None: not in a bundle.
pub fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(PathBuf::from)
}

/// Call a tool of the running Kite as the client "CLI". Returns its text; a tool error is an Err.
pub fn call(cfg: &McpConfig, tool: &str, args: &Value) -> anyhow::Result<String> {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": args}});
    let resp: Value = serde_json::from_str(&post(cfg, "?client=CLI", &body.to_string())?).context("Kite's answer is not JSON")?;
    if let Some(e) = resp["error"]["message"].as_str() {
        bail!("{e}");
    }
    let text = resp["result"]["content"][0]["text"].as_str().unwrap_or("");
    if resp["result"]["isError"] == true {
        bail!("{}", text.strip_prefix("error: ").unwrap_or(text));
    }
    Ok(text.to_string())
}

/// `kite run`: start the task, follow it until its turn ends, print the answer. Returns the exit code.
/// Progress goes to `err`, the answer to `out`; with `--json` every event is a JSON line on `out`.
/// Without `--agent` and Full Access, a task whose agent failed (a rate limit) runs once more with `session_status`'s `next_agent`.
pub fn run(cfg: &McpConfig, r: &Run, out: &mut impl Write, err: &mut impl Write) -> i32 {
    let mut first = follow(cfg, r, out, err);
    let next = match (&first, &r.agent) {
        (Ok((_, Some(next))), None) => Some(next.clone()),
        _ => None,
    };
    // The user allowed Full Access for this task and its agent, not for another one: say how to run it instead.
    if let (Some(next), true) = (&next, r.full_access) {
        let _ = writeln!(err, "kite: not trying {next} instead: the task asked for Full Access (run it again with --agent {next})");
        return 1;
    }
    if let Some(next) = next {
        if !r.json {
            let _ = writeln!(err, "kite: trying {next} instead");
        }
        // --model names a model of the first agent: the next one runs with its own default.
        let again = Run { agent: Some(next.clone()), model: None, ..r.clone() };
        first = follow(cfg, &again, out, err);
        if let (Ok((0, _)), false) = (&first, r.json) {
            let _ = writeln!(err, "kite: answered by {next}");
        }
    }
    match first {
        Ok((code, _)) => code,
        Err(e) => {
            let _ = writeln!(err, "kite: {e:#}");
            1
        }
    }
}

/// The exit code, and the agent to try next when the task failed with an error.
fn follow(cfg: &McpConfig, r: &Run, out: &mut impl Write, err: &mut impl Write) -> anyhow::Result<(i32, Option<String>)> {
    let mut args = json!({"task": r.task});
    for (key, value) in [("agent", &r.agent), ("model", &r.model), ("profile", &r.profile), ("title", &r.title)] {
        if let Some(v) = value {
            args[key] = json!(v);
        }
    }
    if let Some(dir) = &r.cwd {
        args["cwd"] = json!(std::path::absolute(dir)?);
    }
    if r.full_access {
        args["permission"] = json!("full-access");
    }
    // The first task of a client waits for the user's yes in Kite: say so when the answer takes long.
    let started = Arc::new(AtomicBool::new(false));
    let waiting = started.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        if !waiting.load(Ordering::Relaxed) {
            eprintln!("kite: waiting for Kite (it may be asking you to allow the CLI)");
        }
    });
    let session = call(cfg, "run_task", &args);
    started.store(true, Ordering::Relaxed);
    let id = serde_json::from_str::<Value>(&session?)?["id"].as_i64().context("run_task gave no session id")?;
    if r.json {
        writeln!(out, "{}", json!({"type": "session", "id": id}))?;
    } else {
        writeln!(err, "kite: session {id}")?;
    }
    let deadline = r.timeout.map(|t| Instant::now() + t);
    let (mut since, mut approval) = (0, Value::Null);
    loop {
        let st: Value = serde_json::from_str(&call(cfg, "session_status", &json!({"id": id, "since": since}))?)?;
        since = st["next"].as_u64().unwrap_or(since);
        for step in st["steps"].as_array().into_iter().flatten() {
            if r.json {
                writeln!(out, "{}", json!({"type": "step", "text": step}))?;
            } else {
                writeln!(err, "· {}", step.as_str().unwrap_or(""))?;
            }
        }
        if st["approval"] != approval {
            approval = st["approval"].clone();
            match approval.as_str() {
                Some(text) if r.json => writeln!(out, "{}", json!({"type": "approval", "text": text}))?,
                Some(text) => writeln!(err, "kite: waiting for your approval in Kite: {text}")?,
                None => {}
            }
        }
        let status = st["status"].as_str().unwrap_or("error");
        if status != "working" && status != "waiting" {
            if r.json {
                let result = json!({"type": "result", "id": id, "status": status, "agent": st["agent"], "answer": st["answer"], "error": st["error"]});
                writeln!(out, "{result}")?;
            } else if status == "done" {
                writeln!(out, "{}", st["answer"].as_str().unwrap_or(""))?;
            } else {
                writeln!(err, "kite: session {id} {status}{}", st["error"].as_str().map(|e| format!(": {e}")).unwrap_or_default())?;
            }
            return Ok((exit_code(status), st["next_agent"].as_str().map(String::from)));
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            if r.json {
                writeln!(out, "{}", json!({"type": "result", "id": id, "status": "timeout"}))?;
            } else {
                writeln!(err, "kite: timed out; session {id} still runs in Kite (kite session stop {id})")?;
            }
            return Ok((exit_code("timeout"), None));
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Result<Cmd, String> {
        parse(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
    }

    fn task(text: &str) -> Run {
        Run { task: text.into(), ..Run::default() }
    }

    #[test]
    fn a_task_a_url_or_nothing() {
        assert_eq!(parsed(&[]), Ok(Cmd::Gui));
        assert_eq!(parsed(&["https://example.com"]), Ok(Cmd::Gui));
        assert_eq!(parsed(&["example.com"]), Ok(Cmd::Gui));
        assert_eq!(parsed(&["--remote-debugging-port=9222"]), Ok(Cmd::Gui), "the browser's own switches");
        assert_eq!(parsed(&["find the cheapest flight to Oslo"]), Ok(Cmd::Run(task("find the cheapest flight to Oslo"))));
        assert_eq!(parsed(&["summarize https://example.com"]), Ok(Cmd::Run(task("summarize https://example.com"))));
        assert_eq!(parsed(&["run", "summarize"]), Ok(Cmd::Run(task("summarize"))), "one-word tasks need `run`");
        assert_eq!(parsed(&["--help"]), Ok(Cmd::Help));
        assert_eq!(parsed(&["--version"]), Ok(Cmd::Version));
    }

    #[test]
    fn run_flags() {
        let want = Run {
            task: "book a table".into(),
            agent: Some("codex".into()),
            model: Some("gpt-5".into()),
            profile: Some("work".into()),
            cwd: Some("/tmp/x".into()),
            title: Some("Dinner".into()),
            full_access: true,
            json: true,
            timeout: Some(Duration::from_secs(600)),
        };
        let args = ["--agent", "codex", "--model=gpt-5", "--profile", "work", "--cwd", "/tmp/x", "--title", "Dinner", "--permission", "full-access", "--json", "--timeout", "10m", "book a table"];
        assert_eq!(parsed(&args), Ok(Cmd::Run(want)), "flags first, without `run`");
        assert_eq!(parsed(&["run", "book a table", "--permission", "guard"]), Ok(Cmd::Run(task("book a table"))));
    }

    #[test]
    fn bad_usage() {
        for args in [
            &["run"][..],
            &["run", ""],
            &["run", "a", "b"],
            &["run", "a", "--agent"],
            &["run", "a", "--bogus", "1"],
            &["run", "a", "--permission", "yolo"],
            &["run", "a", "--timeout", "soon"],
            &["--json"],
            &["session"],
            &["session", "status"],
            &["session", "status", "abc"],
            &["session", "steer", "3"],
            &["memory", "search"],
            &["history", "list"],
            &["mcp", "--bogus"],
        ] {
            assert!(parsed(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn subcommands_are_tool_calls() {
        let tool = |name, args| Ok(Cmd::Tool { name, args });
        assert_eq!(parsed(&["session", "list"]), tool("session_list", json!({})));
        assert_eq!(parsed(&["session", "status", "12"]), tool("session_status", json!({"id": 12})));
        assert_eq!(parsed(&["session", "steer", "12", "only direct flights"]), tool("session_steer", json!({"id": 12, "message": "only direct flights"})));
        assert_eq!(parsed(&["session", "queue", "12", "then book it"]), tool("session_queue", json!({"id": 12, "message": "then book it"})));
        assert_eq!(parsed(&["session", "stop", "12"]), tool("session_stop", json!({"id": 12})));
        assert_eq!(parsed(&["memory", "search", "seat"]), tool("memory_search", json!({"query": "seat"})));
        assert_eq!(parsed(&["history", "search", "rust docs"]), tool("kite_history_search", json!({"query": "rust docs"})));
        assert_eq!(parsed(&["mcp"]), Ok(Cmd::Mcp { memory: false }));
        assert_eq!(parsed(&["mcp", "--memory"]), Ok(Cmd::Mcp { memory: true }));
    }

    #[test]
    fn guide() {
        assert_eq!(parsed(&["guide"]), Ok(Cmd::Guide { install: false }));
        assert_eq!(parsed(&["guide", "--install-skill"]), Ok(Cmd::Guide { install: true }));
        assert!(parsed(&["guide", "--bogus"]).is_err());
        assert!(GUIDE.contains("kite run") && GUIDE.contains("kite mcp") && GUIDE.contains("--profile"));
        let home = std::env::temp_dir().join(format!("kite-guide-{}", std::process::id()));
        let skill = home.join(".agents/skills/kite-browser/SKILL.md");
        let skills = [skill.clone()];
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(super::guide(&skills), GUIDE, "nothing installed: no note");
        std::fs::create_dir_all(skill.parent().unwrap()).unwrap();
        std::fs::write(&skill, "---\nname: kite-browser\n---\n").unwrap();
        let text = super::guide(&skills);
        assert!(text.starts_with("Note: a newer kite-browser skill") && text.contains("--install-skill") && text.ends_with(GUIDE), "{text}");
        std::fs::write(&skill, external::SKILL_MD).unwrap();
        assert_eq!(super::guide(&skills), GUIDE, "up to date");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn durations() {
        let secs = |t| parse_duration(t).map(|d| d.as_secs());
        assert_eq!((secs("90"), secs("90s"), secs("10m"), secs("2h")), (Some(90), Some(90), Some(600), Some(7200)));
        assert_eq!((secs(""), secs("m"), secs("1.5h"), secs("-3s")), (None, None, None, None));
    }

    #[test]
    fn exit_codes() {
        assert_eq!(exit_code("done"), 0);
        for status in ["error", "stopped", "timeout"] {
            assert_eq!(exit_code(status), 1, "{status}");
        }
        assert_eq!(main(&["run".to_string()]), Some(2), "bad usage");
        assert_eq!(main(&["guide".to_string(), "x".to_string()]), Some(2), "bad usage");
        assert_eq!(main(&[]), None, "no command: the browser starts");
    }
}
