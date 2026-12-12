//! Minimal agent loop for OpenAI-compatible providers (OpenRouter, Ollama, LM Studio, ...).
//! `/chat/completions` with streaming and tools. Every tool call is an Event::Permission first
//! and runs only after respond(). At most 50 rounds per prompt.
use crate::mcp::Mcp;
use crate::{action, Event, Session, SessionConfig};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, Sender};

const MAX_ROUNDS: usize = 50;
const MAX_OUTPUT: usize = 50_000;
const BUILTIN: [&str; 7] = ["read_file", "write_file", "edit_file", "delete_file", "list", "grep", "bash"];

enum Cmd {
    Prompt(String),
    /// Permission id, allow, the user's edited input.
    Respond(String, bool, Option<Value>),
    Stop,
}

pub struct OpenAiSession {
    cmds: Sender<Cmd>,
    rx: Receiver<Event>,
}

// An authenticated request, including its conversation body, is authorized for one
// registered endpoint. Keep existing behavior for keyless local providers.
fn chat_http(authenticated: bool) -> ureq::Agent {
    let config = ureq::Agent::config_builder().http_status_as_error(false);
    let config = if authenticated { config.max_redirects(0) } else { config };
    config.build().into()
}

impl OpenAiSession {
    pub fn start(base_url: &str, model: &str, cfg: SessionConfig) -> anyhow::Result<Self> {
        let mut tools = builtin_tools();
        // Kite's server ("": its tools keep their names), then the user's (tools named `<server>__<tool>`).
        let mut mcps = Vec::new();
        if !cfg.mcp_url.is_empty() {
            mcps.push((String::new(), Mcp::connect(&cfg.mcp_url, &cfg.mcp_token)?));
        }
        for server in cfg.mcp_servers.iter().filter(|m| m.name != "kite") {
            match Mcp::connect_server(server, &cfg.cwd) {
                Ok(m) => mcps.push((server.name.clone(), m)),
                Err(e) => eprintln!("kite-agents: mcp server {}: {e:#}", server.name),
            }
        }
        for (server, m) in &mut mcps {
            for t in m.tools()? {
                if server.is_empty() && t["name"] == "approve" {
                    continue; // Claude Code's permission hook, not a browser tool
                }
                let name = match server.as_str() {
                    "" => t["name"].as_str().unwrap_or("").to_string(),
                    s => format!("{s}__{}", t["name"].as_str().unwrap_or("")),
                };
                tools.push(json!({"type": "function", "function": {
                    "name": name, "description": t["description"], "parameters": t["inputSchema"],
                }}));
            }
        }
        let (cmd_tx, cmd_rx) = channel();
        let (tx, rx) = channel();
        let mut lp = Loop {
            url: format!("{}/chat/completions", base_url.trim_end_matches('/')),
            model: cfg.model.clone().unwrap_or_else(|| model.to_string()),
            http: chat_http(cfg.api_key.is_some()),
            messages: vec![json!({"role": "system", "content": system_prompt(&cfg.cwd)})],
            tools,
            mcps,
            cfg,
            cmds: cmd_rx,
            events: tx,
            queued: VecDeque::new(),
        };
        std::thread::spawn(move || lp.run());
        Ok(OpenAiSession { cmds: cmd_tx, rx })
    }
}

impl Session for OpenAiSession {
    fn send(&mut self, prompt: &str) -> anyhow::Result<()> {
        self.cmds.send(Cmd::Prompt(prompt.into())).map_err(|_| anyhow::anyhow!("agent loop ended"))
    }

    fn next_event(&mut self) -> Option<Event> {
        self.rx.recv().ok()
    }

    fn respond(&mut self, permission_id: &str, allow: bool) -> anyhow::Result<()> {
        self.respond_edited(permission_id, allow, None)
    }

    fn respond_edited(&mut self, permission_id: &str, allow: bool, input: Option<Value>) -> anyhow::Result<()> {
        self.cmds.send(Cmd::Respond(permission_id.into(), allow, input)).map_err(|_| anyhow::anyhow!("agent loop ended"))
    }

    fn stop(&mut self) {
        let _ = self.cmds.send(Cmd::Stop);
    }

    fn stopper(&self) -> Box<dyn Fn() + Send> {
        let cmds = self.cmds.clone();
        Box::new(move || {
            let _ = cmds.send(Cmd::Stop);
        })
    }

    fn sender(&self) -> crate::Sender {
        let cmds = self.cmds.clone();
        Box::new(move |prompt| cmds.send(Cmd::Prompt(prompt.into())).map_err(|_| anyhow::anyhow!("agent loop ended")))
    }
}

fn system_prompt(cwd: &Path) -> String {
    format!(
        "You are Kite's agent, working in the project folder {}. Use the tools to read and change files, run commands \
         and drive the browser. Relative paths are relative to the project folder.",
        cwd.display()
    )
}

struct Loop {
    url: String,
    model: String,
    http: ureq::Agent,
    messages: Vec<Value>,
    tools: Vec<Value>,
    mcps: Vec<(String, Mcp)>,
    cfg: SessionConfig,
    cmds: Receiver<Cmd>,
    events: Sender<Event>,
    queued: VecDeque<String>,
}

/// One streamed reply being assembled.
#[derive(Default, Debug)]
pub struct Reply {
    pub text: String,
    model: Option<String>,
    /// (id, name, arguments json text)
    pub calls: Vec<(String, String, String)>,
}

impl Reply {
    /// Feed one SSE chunk; returns the text/thinking events it carries.
    pub fn feed(&mut self, chunk: &Value) -> Vec<Event> {
        let d = &chunk["choices"][0]["delta"];
        let mut out = Vec::new();
        if let Some(m) = chunk["model"].as_str().filter(|m| !m.is_empty() && Some(*m) != self.model.as_deref()) {
            self.model = Some(m.into());
            out.push(Event::Model(m.into()));
        }
        if let Some(t) = d["content"].as_str().filter(|t| !t.is_empty()) {
            self.text.push_str(t);
            out.push(Event::Text(t.into()));
        }
        if let Some(t) = d["reasoning_content"].as_str().or(d["reasoning"].as_str()).filter(|t| !t.is_empty()) {
            out.push(Event::Thinking(t.into()));
        }
        for tc in d["tool_calls"].as_array().into_iter().flatten() {
            let i = tc["index"].as_u64().unwrap_or(self.calls.len() as u64) as usize;
            while self.calls.len() <= i {
                self.calls.push(Default::default());
            }
            let c = &mut self.calls[i];
            if let Some(id) = tc["id"].as_str() {
                c.0 = id.into();
            }
            if let Some(n) = tc["function"]["name"].as_str() {
                c.1.push_str(n);
            }
            if let Some(a) = tc["function"]["arguments"].as_str() {
                c.2.push_str(a);
            }
        }
        out
    }
}

impl Loop {
    fn emit(&self, e: Event) -> bool {
        self.events.send(e).is_ok()
    }

    fn run(&mut self) {
        loop {
            let prompt = match self.queued.pop_front() {
                Some(p) => p,
                None => match self.cmds.recv() {
                    Ok(Cmd::Prompt(p)) => p,
                    Ok(Cmd::Respond(..)) => continue,
                    Ok(Cmd::Stop) | Err(_) => return,
                },
            };
            self.messages.push(json!({"role": "user", "content": prompt}));
            if !self.turn() {
                return;
            }
        }
    }

    /// Returns false when the session was stopped.
    fn turn(&mut self) -> bool {
        for _ in 0..MAX_ROUNDS {
            if !self.take_steers() {
                return false;
            }
            let reply = match self.complete() {
                Ok(r) => r,
                Err(e) => {
                    self.emit(Event::Error(e.to_string()));
                    return self.emit(Event::Done { cost_usd: None });
                }
            };
            let mut msg = json!({"role": "assistant", "content": reply.text});
            if !reply.calls.is_empty() {
                msg["tool_calls"] = reply
                    .calls
                    .iter()
                    .map(|(id, name, args)| json!({"id": id, "type": "function", "function": {"name": name, "arguments": args}}))
                    .collect();
            }
            self.messages.push(msg);
            if reply.calls.is_empty() {
                return self.emit(Event::Done { cost_usd: None });
            }
            for (id, name, args) in reply.calls {
                let input: Value = serde_json::from_str(&args).unwrap_or(json!({}));
                self.emit(Event::ToolCall { id: id.clone(), name: name.clone(), input: input.clone(), parent: None });
                // A user server's tool asks as `mcp__<server>__<tool>` (kite-perm: unknown, remembered per tool).
                let tool = if name.contains("__") { format!("mcp__{name}") } else { name.clone() };
                self.emit(Event::Permission { id: id.clone(), action: action("openai", &tool, input.clone(), &self.cfg) });
                let Some((allow, edited)) = self.wait_respond(&id) else { return false };
                let input = edited.unwrap_or(input);
                let (mut output, is_error) = if allow { self.run_tool(&name, &input) } else { ("denied by user".into(), true) };
                truncate(&mut output);
                self.emit(Event::ToolResult { id: id.clone(), output: output.clone(), is_error });
                self.messages.push(json!({"role": "tool", "tool_call_id": id, "content": output}));
            }
        }
        self.emit(Event::Error(format!("stopped after {MAX_ROUNDS} rounds")));
        self.emit(Event::Done { cost_usd: None })
    }

    /// Prompts sent while the turn runs join it before the next round. False when stopped.
    fn take_steers(&mut self) -> bool {
        loop {
            match self.cmds.try_recv() {
                Ok(Cmd::Prompt(p)) => self.queued.push_back(p),
                Ok(Cmd::Respond(..)) => {}
                Ok(Cmd::Stop) => return false,
                Err(_) => break,
            }
        }
        for p in self.queued.drain(..) {
            self.messages.push(json!({"role": "user", "content": p}));
        }
        true
    }

    /// None when stopped. Prompts sent meanwhile join the turn (`take_steers`).
    fn wait_respond(&mut self, id: &str) -> Option<(bool, Option<Value>)> {
        loop {
            match self.cmds.recv() {
                Ok(Cmd::Respond(i, allow, input)) if i == id => return Some((allow, input)),
                Ok(Cmd::Respond(..)) => {}
                Ok(Cmd::Prompt(p)) => self.queued.push_back(p),
                Ok(Cmd::Stop) | Err(_) => return None,
            }
        }
    }

    fn complete(&mut self) -> anyhow::Result<Reply> {
        let body = json!({"model": self.model, "messages": self.messages, "tools": self.tools, "stream": true});
        let mut req = self.http.post(&self.url);
        if let Some(k) = &self.cfg.api_key {
            let mut value = ureq::http::HeaderValue::from_str(&format!("Bearer {k}")).map_err(|_| anyhow::anyhow!("invalid provider credential"))?;
            value.set_sensitive(true);
            req = req.header("Authorization", value);
        }
        let resp = req.send_json(&body)?;
        let status = resp.status();
        let mut body = resp.into_body();
        if !status.is_success() {
            if self.cfg.api_key.is_some() {
                // A provider can reflect its Authorization header in an error body.
                anyhow::bail!("provider returned {status}");
            }
            anyhow::bail!("{} {status}: {}", self.url, body.read_to_string()?);
        }
        let mut reply = Reply::default();
        for line in BufReader::new(body.into_reader()).lines() {
            let line = line?;
            let Some(data) = line.strip_prefix("data:").map(str::trim) else { continue };
            if data == "[DONE]" {
                break;
            }
            let chunk: Value = serde_json::from_str(data)?;
            if let Some(e) = chunk.get("error") {
                if self.cfg.api_key.is_some() {
                    anyhow::bail!("provider stream error");
                }
                anyhow::bail!("{}", e["message"].as_str().unwrap_or("provider error"));
            }
            for e in reply.feed(&chunk) {
                self.emit(e);
            }
        }
        Ok(reply)
    }

    fn run_tool(&mut self, name: &str, input: &Value) -> (String, bool) {
        let r = if BUILTIN.contains(&name) {
            builtin(&self.cfg.cwd, name, input)
        } else {
            let (server, tool) = name.split_once("__").unwrap_or(("", name));
            match self.mcps.iter_mut().find(|(s, _)| s == server) {
                Some((_, m)) => return m.call_tool(tool, input).unwrap_or_else(|e| (e.to_string(), true)),
                None => Err(format!("unknown tool {name}")),
            }
        };
        match r {
            Ok(s) => (s, false),
            Err(e) => (e, true),
        }
    }
}

fn truncate(s: &mut String) {
    if s.len() > MAX_OUTPUT {
        let mut cut = MAX_OUTPUT;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
        s.push_str("\n[truncated]");
    }
}

pub fn builtin_tools() -> Vec<Value> {
    let f = |name: &str, desc: &str, props: Value, req: &[&str]| {
        json!({"type": "function", "function": {"name": name, "description": desc,
            "parameters": {"type": "object", "properties": props, "required": req}}})
    };
    let s = json!({"type": "string"});
    vec![
        f("read_file", "Read a text file.", json!({"path": s}), &["path"]),
        f("write_file", "Create or overwrite a text file.", json!({"path": s, "content": s}), &["path", "content"]),
        f(
            "edit_file",
            "Replace old_string with new_string in a file. old_string must appear exactly once.",
            json!({"path": s, "old_string": s, "new_string": s}),
            &["path", "old_string", "new_string"],
        ),
        f("delete_file", "Delete a file or folder (it goes to Kite's Bin for 30 days).", json!({"path": s}), &["path"]),
        f("list", "List a directory (default: project folder).", json!({"path": s}), &[]),
        f("grep", "Search files for a regex (grep -rnE).", json!({"pattern": s, "path": s}), &["pattern"]),
        f("bash", "Run a shell command in the project folder.", json!({"command": s}), &["command"]),
    ]
}

fn resolve(cwd: &Path, p: &Value) -> PathBuf {
    cwd.join(p.as_str().unwrap_or("."))
}

/// Kite's own file and shell tools, rooted at the project folder.
pub fn builtin(cwd: &Path, name: &str, a: &Value) -> Result<String, String> {
    let e = |e: std::io::Error| e.to_string();
    match name {
        "read_file" => std::fs::read_to_string(resolve(cwd, &a["path"])).map_err(e),
        "write_file" => {
            let p = resolve(cwd, &a["path"]);
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir).map_err(e)?;
            }
            std::fs::write(&p, a["content"].as_str().unwrap_or("")).map_err(e)?;
            Ok(format!("wrote {}", p.display()))
        }
        "edit_file" => {
            let p = resolve(cwd, &a["path"]);
            let s = std::fs::read_to_string(&p).map_err(e)?;
            let old = a["old_string"].as_str().unwrap_or("");
            match s.matches(old).count() {
                1 => {}
                0 => return Err("old_string not found".into()),
                n => return Err(format!("old_string appears {n} times")),
            }
            std::fs::write(&p, s.replacen(old, a["new_string"].as_str().unwrap_or(""), 1)).map_err(e)?;
            Ok(format!("edited {}", p.display()))
        }
        "delete_file" => {
            let dest = crate::bin::move_to_bin(&crate::bin::root(), &resolve(cwd, &a["path"])).map_err(|e| e.to_string())?;
            Ok(format!("moved to Kite's Bin: {}", dest.display()))
        }
        "list" => {
            let mut names: Vec<String> = std::fs::read_dir(resolve(cwd, &a["path"]))
                .map_err(e)?
                .flatten()
                .map(|d| {
                    let n = d.file_name().to_string_lossy().into_owned();
                    if d.path().is_dir() {
                        n + "/"
                    } else {
                        n
                    }
                })
                .collect();
            names.sort();
            Ok(names.join("\n"))
        }
        "grep" => {
            let out = Command::new("grep")
                .args(["-rnE", "--", a["pattern"].as_str().unwrap_or("")])
                .arg(resolve(cwd, &a["path"]))
                .current_dir(cwd)
                .output()
                .map_err(e)?;
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        }
        "bash" => {
            let mut c = Command::new("/bin/sh");
            c.arg("-c").arg(a["command"].as_str().unwrap_or("")).current_dir(cwd);
            let out = crate::proc::only_std_fds(&mut c).output().map_err(e)?;
            let mut s = String::from_utf8_lossy(&out.stdout).into_owned();
            s.push_str(&String::from_utf8_lossy(&out.stderr));
            if !out.status.success() {
                return Err(format!("{s}\nexit {}", out.status.code().unwrap_or(-1)));
            }
            Ok(s)
        }
        _ => Err(format!("unknown tool {name}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authenticated_chat_never_follows_redirects() {
        assert_eq!(chat_http(true).config().max_redirects(), 0);
        assert_eq!(chat_http(false).config().max_redirects(), ureq::Agent::new_with_defaults().config().max_redirects());
    }

    #[test]
    fn authenticated_chat_cannot_redirect_or_echo_the_key_in_errors() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        for (status, body, expected) in [
            ("307 Temporary Redirect", "Bearer fixture-token", "307"),
            ("401 Unauthorized", "Bearer fixture-token", "401"),
            ("200 OK", "data: {\"error\":{\"message\":\"Bearer fixture-token\"}}\n\n", "stream error"),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                drop(listener); // a followed redirect would fail instead of returning the original status
                let mut req = BufReader::new(&stream);
                let headers: Vec<_> = req.by_ref().lines().map(Result::unwrap).take_while(|s| !s.is_empty()).collect();
                assert!(headers.iter().any(|s| s.eq_ignore_ascii_case("Authorization: Bearer fixture-token")));
                let len = headers.iter().find_map(|s| s.to_ascii_lowercase().strip_prefix("content-length: ")?.parse::<usize>().ok()).unwrap();
                req.read_exact(&mut vec![0; len]).unwrap();
                write!(stream, "HTTP/1.1 {status}\r\nLocation: /other\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            });
            let cfg = SessionConfig { api_key: Some("fixture-token".into()), ..Default::default() };
            let mut session = OpenAiSession::start(&base, "fixture", cfg).unwrap();
            session.send("test").unwrap();
            assert!(matches!(session.next_event(), Some(Event::Error(e)) if e.contains(expected) && !e.contains("fixture-token")));
            assert!(matches!(session.next_event(), Some(Event::Done { .. })));
            server.join().unwrap();
        }
    }

    #[test]
    fn sse_reports_the_served_model_once() {
        let mut reply = Reply::default();
        let chunk = json!({"model":"served-id","choices":[]});
        assert!(matches!(&reply.feed(&chunk)[..], [Event::Model(m)] if m == "served-id"));
        assert!(reply.feed(&chunk).is_empty());
    }

    #[test]
    fn sse_chunks() {
        let mut r = Reply::default();
        let chunks = [
            r#"{"id":"c1","object":"chat.completion.chunk","choices":[{"index":0,"delta":{"role":"assistant","content":"","reasoning_content":"plan"}}]}"#,
            r#"{"choices":[{"index":0,"delta":{"content":"Hel"}}]}"#,
            r#"{"choices":[{"index":0,"delta":{"content":"lo"}}]}"#,
            r#"{"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_a","type":"function","function":{"name":"read_file","arguments":""}}]}}]}"#,
            r#"{"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"path\":"}}]}}]}"#,
            r#"{"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.txt\"}"}}]}}]}"#,
            r#"{"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
        ];
        let mut events = Vec::new();
        for c in chunks {
            events.extend(r.feed(&serde_json::from_str(c).unwrap()));
        }
        assert!(matches!(&events[0], Event::Thinking(t) if t == "plan"));
        assert_eq!(events.len(), 3);
        assert_eq!(r.text, "Hello");
        assert_eq!(r.calls, vec![("call_a".to_string(), "read_file".to_string(), r#"{"path":"a.txt"}"#.to_string())]);
    }

    #[test]
    fn steer_joins_the_turn() {
        let (cmd_tx, cmd_rx) = channel();
        let (tx, _rx) = channel();
        let mut lp = Loop {
            url: String::new(),
            model: String::new(),
            http: ureq::Agent::config_builder().build().into(),
            messages: vec![json!({"role": "user", "content": "first"})],
            tools: Vec::new(),
            mcps: Vec::new(),
            cfg: SessionConfig::default(),
            cmds: cmd_rx,
            events: tx,
            queued: VecDeque::new(),
        };
        let session = OpenAiSession { cmds: cmd_tx, rx: channel().1 };
        (session.sender())("go left").unwrap();
        assert!(lp.take_steers());
        assert_eq!(lp.messages[1], json!({"role": "user", "content": "go left"}));
        (session.stopper())();
        assert!(!lp.take_steers());
    }

    #[test]
    fn builtin_tools_work() {
        let dir = std::env::temp_dir().join(format!("kite-builtin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        builtin(&dir, "write_file", &json!({"path": "sub/a.txt", "content": "one two"})).unwrap();
        assert_eq!(builtin(&dir, "read_file", &json!({"path": "sub/a.txt"})).unwrap(), "one two");
        builtin(&dir, "edit_file", &json!({"path": "sub/a.txt", "old_string": "two", "new_string": "three"})).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("sub/a.txt")).unwrap(), "one three");
        assert!(builtin(&dir, "edit_file", &json!({"path": "sub/a.txt", "old_string": "zzz", "new_string": ""})).is_err());
        assert_eq!(builtin(&dir, "list", &json!({})).unwrap(), "sub/");
        assert!(builtin(&dir, "grep", &json!({"pattern": "thr+ee"})).unwrap().contains("a.txt:1:one three"));
        assert_eq!(builtin(&dir, "bash", &json!({"command": "cat sub/a.txt"})).unwrap(), "one three");
        assert!(builtin(&dir, "bash", &json!({"command": "exit 3"})).unwrap_err().contains("exit 3"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
