//! Claude Code: `claude -p` with stream-json in and out.
//! Approvals go to kite-mcp's `approve` tool (`--permission-prompt-tool mcp__kite__approve`),
//! so this driver never emits Event::Permission.
use crate::proc::{self, Proc};
use crate::{Event, Session, SessionConfig};
use serde_json::{json, Value};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};

pub struct ClaudeSession {
    child: Child,
    /// The --mcp-config file (holds the MCP token); deleted on stop.
    mcp_file: Option<PathBuf>,
    stdin: Arc<Mutex<ChildStdin>>,
    rx: Receiver<Event>,
    session_id: Arc<Mutex<Option<String>>>,
}

/// Where the --mcp-config JSON is written (never argv: it holds the token).
pub fn mcp_file(cfg: &SessionConfig) -> PathBuf {
    cfg.session_dir.join("claude-mcp.json")
}

pub fn mcp_config(cfg: &SessionConfig) -> Value {
    let mut servers = json!({"kite": {
        "type": "http",
        "url": cfg.mcp_url,
        "headers": {"Authorization": format!("Bearer {}", cfg.mcp_token)},
    }});
    for m in &cfg.mcp_servers {
        if m.name == "kite" {
            continue;
        }
        let env: serde_json::Map<String, Value> = m.env.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
        servers[&m.name] = match m.command.split_first() {
            Some((cmd, args)) => json!({"type": "stdio", "command": cmd, "args": args, "env": env}),
            None => json!({"type": "http", "url": m.url}),
        };
    }
    json!({"mcpServers": servers})
}

/// Claude Code's models, the default first: (`--model` id, name). Claude Code has no command that lists them.
pub const MODELS: &[(&str, &str)] = &[
    ("claude-fable-5-2", "Fable 5.2"),
    ("claude-opus-5-5", "Opus 5.5"),
    ("claude-sonnet-5-5", "Sonnet 5.5"),
    ("claude-haiku-5-5", "Haiku 5.5"),
];

/// Claude Code's own subagent tool (`Task` before it was renamed `Agent`).
pub const NATIVE_SUBAGENT_TOOLS: [&str; 2] = ["Agent", "Task"];

pub fn args(cfg: &SessionConfig) -> Vec<String> {
    let mut a: Vec<String> = [
        "-p",
        // Always: overrides a defaultMode (bypassPermissions, acceptEdits, ...) from the user's settings.
        "--permission-mode",
        "default",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--add-dir",
    ]
    .map(String::from)
    .to_vec();
    a.push(cfg.cwd.to_string_lossy().into_owned());
    if !cfg.mcp_url.is_empty() {
        a.extend(["--mcp-config".into(), mcp_file(cfg).to_string_lossy().into_owned()]);
        a.extend(["--permission-prompt-tool".into(), "mcp__kite__approve".into()]);
        // Kite's MCP server already checks every browser tool through kite-perm; don't ask twice.
        a.extend(["--allowedTools".into(), "mcp__kite__*".into()]);
        // Parallel work goes through Kite's subagents (`agents_start`): each is a chat with its own tabs the
        // user sees. Claude Code's own subagent tool runs out of sight. Its question tool has no one to answer it
        // here: Kite's `ask_user` puts the question in the panel.
        a.extend(["--disallowedTools".into(), format!("{},AskUserQuestion", NATIVE_SUBAGENT_TOOLS.join(","))]);
    }
    if let Some(m) = &cfg.model {
        a.extend(["--model".into(), m.clone()]);
    }
    if let Some(e) = &cfg.effort {
        a.extend(["--effort".into(), e.clone()]);
    }
    if let Some(id) = &cfg.resume {
        a.extend(["--resume".into(), id.clone()]);
    }
    if let Some(dir) = &cfg.plugin_dir {
        a.extend(["--plugin-dir".into(), dir.to_string_lossy().into_owned()]);
    }
    a
}

impl ClaudeSession {
    pub fn start(path: &Path, cfg: SessionConfig) -> anyhow::Result<Self> {
        let mcp_file = if cfg.mcp_url.is_empty() {
            None
        } else {
            let file = mcp_file(&cfg);
            std::fs::create_dir_all(&cfg.session_dir)?;
            let _ = std::fs::remove_file(&file);
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&file)?;
            f.write_all(mcp_config(&cfg).to_string().as_bytes())?;
            Some(file)
        };
        let mut cmd = vec![path.to_string_lossy().into_owned()];
        cmd.extend(args(&cfg));
        let mut env = Vec::new();
        if let Some(k) = &cfg.api_key {
            env.push(("ANTHROPIC_API_KEY", k.clone()));
        }
        let Proc { child, stdin, mut stdout, stderr } = proc::spawn(&cmd, &cfg.cwd, &env)?;
        let (tx, rx) = channel();
        let session_id = Arc::new(Mutex::new(cfg.resume.clone()));
        let id = session_id.clone();
        std::thread::spawn(move || {
            let mut last_done = true;
            while let Some(v) = proc::read_json(&mut stdout) {
                if let Some(s) = v["session_id"].as_str() {
                    *id.lock().unwrap() = Some(s.to_string());
                }
                for e in parse_line(&v) {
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
        Ok(ClaudeSession { child, mcp_file, stdin, rx, session_id })
    }
}

impl Session for ClaudeSession {
    fn send(&mut self, prompt: &str) -> anyhow::Result<()> {
        proc::write_json(&self.stdin, &user_message(prompt))
    }

    /// Mid-turn, Claude Code takes the message into the running turn or runs it right after.
    fn sender(&self) -> crate::Sender {
        let stdin = self.stdin.clone();
        Box::new(move |prompt| proc::write_json(&stdin, &user_message(prompt)))
    }

    fn next_event(&mut self) -> Option<Event> {
        self.rx.recv().ok()
    }

    fn respond(&mut self, _permission_id: &str, _allow: bool) -> anyhow::Result<()> {
        anyhow::bail!("Claude Code approvals go through the kite MCP approve tool")
    }

    fn stopper(&self) -> Box<dyn Fn() + Send> {
        let pid = self.child.id();
        Box::new(move || proc::kill_group(pid))
    }

    fn stop(&mut self) {
        proc::kill_group(self.child.id());
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(f) = self.mcp_file.take() {
            let _ = std::fs::remove_file(f);
        }
    }

    fn resume_id(&self) -> Option<String> {
        self.session_id.lock().unwrap().clone()
    }
}

impl Drop for ClaudeSession {
    fn drop(&mut self) {
        self.stop();
    }
}

fn user_message(prompt: &str) -> Value {
    json!({"type": "user", "message": {"role": "user", "content": prompt}})
}

/// One stream-json line to events. Text and thinking come from the partial deltas;
/// complete `assistant` messages only contribute tool calls.
pub fn parse_line(v: &Value) -> Vec<Event> {
    let mut out = Vec::new();
    // Set on what Claude Code's own subagent (`Agent` / `Task`) does: its tool calls go under that call.
    let parent = v["parent_tool_use_id"].as_str().map(String::from);
    // A top-level assistant message can report a different model than the one at init.
    if parent.is_none() {
        let model = match v["type"].as_str() {
            Some("system") if v["subtype"] == "init" => &v["model"],
            Some("assistant") => &v["message"]["model"],
            Some("stream_event") if v["event"]["type"] == "message_start" => &v["event"]["message"]["model"],
            _ => &Value::Null,
        };
        if let Some(id) = model.as_str().filter(|m| !m.is_empty()) {
            out.push(Event::Model(id.into()));
        }
    }
    match v["type"].as_str().unwrap_or("") {
        // A subagent's text is its own; its result comes back as the tool's result.
        "stream_event" if parent.is_some() => {}
        "stream_event" => {
            let d = &v["event"]["delta"];
            match d["type"].as_str().unwrap_or("") {
                "text_delta" => out.push(Event::Text(str_of(&d["text"]))),
                "thinking_delta" => out.push(Event::Thinking(str_of(&d["thinking"]))),
                _ => {}
            }
        }
        "assistant" => {
            for b in v["message"]["content"].as_array().into_iter().flatten() {
                if b["type"] == "tool_use" {
                    out.push(Event::ToolCall {
                        id: str_of(&b["id"]),
                        name: str_of(&b["name"]),
                        input: b["input"].clone(),
                        parent: parent.clone(),
                    });
                }
            }
        }
        "user" => {
            for b in v["message"]["content"].as_array().into_iter().flatten() {
                if b["type"] == "tool_result" {
                    out.push(Event::ToolResult {
                        id: str_of(&b["tool_use_id"]),
                        output: content_text(&b["content"]),
                        is_error: b["is_error"].as_bool().unwrap_or(false),
                    });
                }
            }
        }
        "result" => {
            if v["is_error"].as_bool().unwrap_or(false) {
                let msg = match v["result"].as_str() {
                    Some(r) => r.to_string(),
                    None => format!("{} {}", str_of(&v["subtype"]), v["errors"]),
                };
                out.push(Event::Error(msg));
            }
            out.push(Event::Done { cost_usd: v["total_cost_usd"].as_f64() });
        }
        _ => {}
    }
    out
}

fn str_of(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

/// tool_result content is a string or a list of blocks.
fn content_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Vec<Event> {
        parse_line(&serde_json::from_str(s).unwrap())
    }

    #[test]
    fn text_delta() {
        let e = parse(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"OK"}},"session_id":"c07b","parent_tool_use_id":null}"#);
        assert!(matches!(&e[..], [Event::Text(t)] if t == "OK"));
    }

    #[test]
    fn thinking_delta() {
        let e = parse(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hmm"}}}"#);
        assert!(matches!(&e[..], [Event::Thinking(t)] if t == "hmm"));
    }

    #[test]
    fn assistant_text_is_not_repeated() {
        let e = parse(r#"{"type":"assistant","message":{"model":"claude-haiku-5-5","id":"msg_1","type":"message","role":"assistant","content":[{"type":"text","text":"OK"}]},"parent_tool_use_id":null}"#);
        assert!(matches!(&e[..], [Event::Model(m)] if m == "claude-haiku-5-5"));
    }

    #[test]
    fn only_main_agent_updates_the_model() {
        let e = parse(r#"{"type":"stream_event","event":{"type":"message_start","message":{"model":"claude-fable-5-2"}}}"#);
        assert!(matches!(&e[..], [Event::Model(m)] if m == "claude-fable-5-2"));
        let child = parse(r#"{"type":"assistant","message":{"model":"claude-haiku-5-5"},"parent_tool_use_id":"child"}"#);
        assert!(child.is_empty());
    }

    #[test]
    fn tool_use_and_result() {
        let e = parse(r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_01","name":"Write","input":{"file_path":"/tmp/a.txt","content":"hi"}}]}}"#);
        match &e[..] {
            [Event::ToolCall { id, name, input, parent }] => {
                assert!(parent.is_none());
                assert_eq!(id, "toolu_01");
                assert_eq!(name, "Write");
                assert_eq!(input["file_path"], "/tmp/a.txt");
            }
            _ => panic!("{e:?}"),
        }
        let e = parse(r#"{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_01","type":"tool_result","content":"File created successfully"}]}}"#);
        assert!(matches!(&e[..], [Event::ToolResult { id, output, is_error: false }] if id == "toolu_01" && output == "File created successfully"));
        let e = parse(r#"{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_02","type":"tool_result","content":[{"type":"text","text":"denied"}],"is_error":true}]}}"#);
        assert!(matches!(&e[..], [Event::ToolResult { output, is_error: true, .. }] if output == "denied"));
    }

    #[test]
    fn native_subagent_calls_name_their_parent() {
        let e = parse(r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_02","name":"WebSearch","input":{"query":"n8n"}}]},"parent_tool_use_id":"toolu_01"}"#);
        assert!(matches!(&e[..], [Event::ToolCall { name, parent: Some(p), .. }] if name == "WebSearch" && p == "toolu_01"));
        let e = parse(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"inner"}},"parent_tool_use_id":"toolu_01"}"#);
        assert!(e.is_empty(), "a subagent's own text stays out of the reply");
    }

    #[test]
    fn result_success_and_error() {
        let e = parse(r#"{"type":"result","subtype":"success","is_error":false,"result":"OK","total_cost_usd":0.00266263,"num_turns":1}"#);
        assert!(matches!(&e[..], [Event::Done { cost_usd: Some(c) }] if (*c - 0.00266263).abs() < 1e-9));
        let e = parse(r#"{"type":"result","subtype":"error_max_budget_usd","is_error":true,"total_cost_usd":0.2,"errors":["budget"]}"#);
        assert!(matches!(&e[..], [Event::Error(_), Event::Done { .. }]));
    }

    #[test]
    fn noise_is_ignored() {
        assert!(parse(r#"{"type":"system","subtype":"init","cwd":"/tmp","tools":["Bash"]}"#).is_empty());
        assert!(parse(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#).is_empty());
    }

    #[test]
    fn args_never_bypass() {
        let cfg = SessionConfig {
            cwd: "/p".into(),
            mcp_url: "http://127.0.0.1:1/mcp".into(),
            mcp_token: "secret-token".into(),
            session_dir: "/s/1".into(),
            ..Default::default()
        };
        let a = args(&cfg).join(" ");
        assert!(a.contains("--permission-mode default"), "{a}");
        assert!(a.contains("--permission-prompt-tool mcp__kite__approve"));
        assert!(a.contains("--mcp-config /s/1/claude-mcp.json"), "{a}");
        assert!(!a.contains("secret-token"), "the token stays out of argv");
        assert_eq!(mcp_config(&cfg)["mcpServers"]["kite"]["headers"]["Authorization"], "Bearer secret-token");
        assert!(a.contains("--add-dir /p"));
        assert!(!a.contains("bypass") && !a.contains("dangerously"));
        assert!(!a.contains("--resume"));
        assert!(a.contains("--disallowedTools Agent,Task"), "parallel work goes through Kite's subagents: {a}");
        let mut cfg = cfg;
        cfg.mcp_servers = vec![
            crate::McpServer { name: "fs".into(), command: vec!["npx".into(), "fs-mcp".into()], env: vec![("K".into(), "v".into())], ..Default::default() },
            crate::McpServer { name: "web".into(), url: "https://x/mcp".into(), ..Default::default() },
        ];
        let m = mcp_config(&cfg);
        assert_eq!(m["mcpServers"]["fs"], json!({"type": "stdio", "command": "npx", "args": ["fs-mcp"], "env": {"K": "v"}}));
        assert_eq!(m["mcpServers"]["web"]["url"], "https://x/mcp");
        assert_eq!(m["mcpServers"]["kite"]["url"], "http://127.0.0.1:1/mcp");
        let cfg = SessionConfig { cwd: "/p".into(), model: Some("haiku".into()), resume: Some("abc".into()), plugin_dir: Some("/k".into()), ..Default::default() };
        let a = args(&cfg).join(" ");
        assert!(a.contains("--permission-mode default"), "{a}");
        assert!(a.contains("--model haiku") && a.contains("--resume abc") && a.contains("--plugin-dir /k"), "{a}");
        assert!(!a.contains("--effort"));
    }

    #[test]
    fn init_names_the_model() {
        let e = parse(r#"{"type":"system","subtype":"init","cwd":"/tmp","model":"claude-haiku-5-5","session_id":"c07b"}"#);
        assert!(matches!(&e[..], [Event::Model(m)] if m == "claude-haiku-5-5"));
    }

    #[test]
    fn effort_is_passed() {
        let cfg = SessionConfig { cwd: "/p".into(), effort: Some("max".into()), ..Default::default() };
        assert!(args(&cfg).join(" ").contains("--effort max"));
    }
}
