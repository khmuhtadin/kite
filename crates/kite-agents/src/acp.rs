//! Agent Client Protocol (gemini --acp, opencode acp, kimi acp, ...): JSON-RPC over stdio.
//! Kite is the client: it serves fs/* and terminal/*, each one after an Event::Permission.
use crate::proc::{self, Proc};
use crate::{action, AgentModel, Event, Session, SessionConfig};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, Read};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A request from the agent waiting for respond(): (json-rpc id, method, params).
type Pending = Arc<Mutex<HashMap<String, (Value, String, Value)>>>;
type Terminals = Arc<Mutex<HashMap<String, Arc<Term>>>>;

struct Term {
    child: Mutex<Child>,
    output: Arc<Mutex<String>>,
}

pub struct AcpSession {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    rx: Receiver<Event>,
    pending: Pending,
    terminals: Terminals,
    session_id: String,
    /// The agent can resume or load a session, so `resume_id` gives the session id.
    can_resume: bool,
    /// Instructions for the first prompt, for agents that take no system prompt (see `SessionConfig.system_prompt`).
    preface: Arc<Mutex<String>>,
    next_id: Arc<AtomicU64>,
    /// session/prompt requests not answered yet.
    in_flight: Arc<AtomicU64>,
    cfg: SessionConfig,
}

impl AcpSession {
    pub fn start(name: &str, command: &[String], cfg: SessionConfig) -> anyhow::Result<Self> {
        let Proc { mut child, stdin, mut stdout, stderr } = proc::spawn(command, &cfg.cwd, &[])?;
        let opened = open(name, command, &stdin, &mut stdout, &stderr, &cfg).and_then(|o| configure(name, &stdin, &mut stdout, &o, &cfg).map(|_| o));
        let opened = match opened {
            Ok(o) => o,
            Err(e) => {
                proc::kill_group(child.id());
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        };
        let (session_id, can_resume) = (opened.session_id, opened.can_resume);
        let preface = Arc::new(Mutex::new(if opened.system_prompt { String::new() } else { cfg.system_prompt.clone() }));

        let (tx, rx) = channel();
        // The model it runs: the one Kite set, else its default (first in its offer).
        let used = cfg.model.clone().or_else(|| read_offer(&opened.reply).models.first().map(|m| m.id.clone()));
        if let Some(m) = used {
            let _ = tx.send(Event::Model(m));
        }
        let pending: Pending = Arc::default();
        let terminals: Terminals = Arc::default();
        let in_flight = Arc::new(AtomicU64::new(0));
        let (pend, terms, w, agent, cfg2, flying) = (pending.clone(), terminals.clone(), stdin.clone(), name.to_string(), cfg.clone(), in_flight.clone());
        std::thread::spawn(move || {
            let mut last_done = true;
            while let Some(v) = proc::read_json(&mut stdout) {
                let mut events = Vec::new();
                match (v.get("method").and_then(Value::as_str), v.get("id")) {
                    (Some(method), Some(id)) => match request_action(&agent, method, &v["params"], &cfg2) {
                        Some(a) => {
                            let pid = proc::id_str(id);
                            pend.lock().unwrap().insert(pid.clone(), (id.clone(), method.to_string(), v["params"].clone()));
                            events.push(Event::Permission { id: pid, action: a });
                        }
                        None => terminal_request(&w, &terms, id.clone(), method, &v["params"]),
                    },
                    (Some("session/update"), None) => events = parse_update(&v["params"]["update"]),
                    (Some(_), None) => {}
                    // The only requests Kite sends after startup are session/prompt.
                    (None, _) => {
                        if flying.load(Ordering::Relaxed) > 0 {
                            flying.fetch_sub(1, Ordering::Relaxed);
                        }
                        if let Some(err) = v.get("error") {
                            events.push(Event::Error(err["message"].as_str().unwrap_or("agent error").to_string()));
                        }
                        events.push(Event::Done { cost_usd: None });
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
        Ok(AcpSession { child, stdin, rx, pending, terminals, session_id, can_resume, preface, next_id: Arc::new(AtomicU64::new(10)), in_flight, cfg })
    }
}

/// What `open` learned: the session, the agent's reply to session/new (or resume/load) and what it supports.
struct Opened {
    session_id: String,
    reply: Value,
    can_resume: bool,
    can_close: bool,
    /// The agent takes `_meta.antigravity.systemPrompt.append` (Antigravity).
    system_prompt: bool,
}

/// initialize, then session/new, or session/resume (session/load) when `cfg.resume` is set and the agent can.
fn open(name: &str, command: &[String], stdin: &Mutex<ChildStdin>, stdout: &mut impl BufRead, stderr: &Mutex<String>, cfg: &SessionConfig) -> anyhow::Result<Opened> {
    let init = json!({
        "protocolVersion": 1,
        "clientCapabilities": {"fs": {"readTextFile": true, "writeTextFile": true}, "terminal": true},
        "clientInfo": {"name": "kite", "version": env!("CARGO_PKG_VERSION")},
    });
    proc::write_json(stdin, &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": init}))?;
    let init = proc::wait_result(stdout, 1).map_err(|e| anyhow::anyhow!("{name} initialize: {e} {}", proc::exit_error(stderr)))?;
    let caps = &init["agentCapabilities"];
    let system_prompt = caps["_meta"]["antigravity"]["systemPrompt"]["append"] == true;
    let (resume, load) = (caps["sessionCapabilities"]["resume"].is_object(), caps["loadSession"] == true);
    let mut params = new_session_params(cfg);
    if system_prompt && !cfg.system_prompt.is_empty() {
        params["_meta"] = json!({"antigravity": {"systemPrompt": {"append": cfg.system_prompt}}});
    }
    let method = match &cfg.resume {
        Some(id) if resume || load => {
            params["sessionId"] = json!(id);
            if resume { "session/resume" } else { "session/load" }
        }
        _ => "session/new",
    };
    proc::write_json(stdin, &json!({"jsonrpc": "2.0", "id": 2, "method": method, "params": params}))?;
    let reply = proc::wait_result(stdout, 2).map_err(|e| {
        // Antigravity answers this (-32000) when nobody signed in; its own CLI signs in.
        if e.to_string().contains("Authentication required") {
            let bin = command.first().and_then(|c| c.rsplit('/').next()).unwrap_or(name);
            anyhow::anyhow!("{name}: Authentication required. Run `{bin}` in Terminal once and sign in.")
        } else {
            anyhow::anyhow!("{name} {method}: {e}")
        }
    })?;
    let session_id = match method {
        "session/new" => reply["sessionId"].as_str().unwrap_or("").to_string(),
        _ => cfg.resume.clone().unwrap_or_default(),
    };
    let can_close = caps["sessionCapabilities"]["close"].is_object();
    Ok(Opened { session_id, reply, can_resume: resume || load, can_close, system_prompt })
}

/// Apply `cfg.model`, `cfg.effort` and the `default` mode to the opened session (a resumed one starts on the
/// agent's default model again). A value the agent rejects fails the start with its message. The model goes
/// first: Antigravity's model ids carry a thought level of their own.
fn configure(name: &str, stdin: &Mutex<ChildStdin>, stdout: &mut impl BufRead, o: &Opened, cfg: &SessionConfig) -> anyhow::Result<()> {
    let mut id = 3;
    let mut call = |method: &str, params: Value| -> anyhow::Result<()> {
        proc::write_json(stdin, &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        proc::wait_result(stdout, id)?;
        id += 1;
        Ok(())
    };
    let sid = &o.session_id;
    if let Some(m) = &cfg.model {
        let r = if o.reply["models"]["availableModels"].is_array() {
            call("session/set_model", json!({"sessionId": sid, "modelId": m}))
        } else if let Some(opt) = config_option(&o.reply, "model") {
            call("session/set_config_option", json!({"sessionId": sid, "configId": opt["id"], "value": m}))
        } else {
            Err(anyhow::anyhow!("the agent offers no model choice"))
        };
        r.map_err(|e| anyhow::anyhow!("{name} model {m}: {e}"))?;
    }
    // Agents without a thought level ignore the effort.
    if let (Some(e), Some(opt)) = (&cfg.effort, config_option(&o.reply, "thought_level")) {
        call("session/set_config_option", json!({"sessionId": sid, "configId": opt["id"], "value": e})).map_err(|err| anyhow::anyhow!("{name} effort {e}: {err}"))?;
    }
    // Every edit and command must come to Kite's approver, also in Full Access (Kite answers allow there).
    let modes = &o.reply["modes"];
    let has_default = modes["availableModes"].as_array().into_iter().flatten().any(|m| m["id"] == "default");
    if has_default && modes["currentModeId"] != "default" {
        call("session/set_mode", json!({"sessionId": sid, "modeId": "default"})).map_err(|e| anyhow::anyhow!("{name} mode default: {e}"))?;
    }
    Ok(())
}

/// The `configOptions` entry of this category (`model`, `thought_level`, `mode`).
fn config_option<'a>(reply: &'a Value, category: &str) -> Option<&'a Value> {
    reply["configOptions"].as_array()?.iter().find(|o| o["category"] == category)
}

/// A select option's choices; grouped options (`[{group, name, options: [...]}]`) are flattened.
fn option_values(opt: &Value) -> Vec<&Value> {
    let mut out = Vec::new();
    for o in opt["options"].as_array().into_iter().flatten() {
        match o["options"].as_array() {
            Some(group) => out.extend(group),
            None => out.push(o),
        }
    }
    out
}

/// What an ACP agent offers at `session/new` (its models, efforts and modes).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AcpOffer {
    /// The agent's models, its current (default) one first.
    pub models: Vec<AgentModel>,
    /// Its `thought_level` values, in its order; empty: no effort choice.
    pub efforts: Vec<String>,
    /// Its session modes (ids).
    pub modes: Vec<String>,
}

/// Start agent `name` (`command`) in `$HOME`, read what `session/new` offers, close the session, stop the agent.
/// Gives up after 20 s.
pub fn offer(name: &str, command: &[String]) -> anyhow::Result<AcpOffer> {
    let cfg = SessionConfig { cwd: std::env::var("HOME")?.into(), ..Default::default() };
    let Proc { mut child, stdin, mut stdout, stderr } = proc::spawn(command, &cfg.cwd, &[])?;
    let (tx, rx) = channel();
    let (agent, command) = (name.to_string(), command.to_vec());
    std::thread::spawn(move || {
        let r = open(&agent, &command, &stdin, &mut stdout, &stderr, &cfg).map(|o| {
            // Agents keep sessions on disk; this one is not wanted again.
            if o.can_close {
                let close = json!({"jsonrpc": "2.0", "id": 3, "method": "session/close", "params": {"sessionId": o.session_id}});
                if proc::write_json(&stdin, &close).is_ok() {
                    let _ = proc::wait_result(&mut stdout, 3);
                }
            }
            read_offer(&o.reply)
        });
        let _ = tx.send(r);
    });
    let r = rx.recv_timeout(Duration::from_secs(20)).unwrap_or_else(|_| Err(anyhow::anyhow!("{name} did not answer in 20 s")));
    proc::kill_group(child.id());
    let _ = child.kill();
    let _ = child.wait();
    r
}

/// What a session/new reply offers. Models from `models.availableModels`, else the `model` config option, the
/// current one first; efforts from the `thought_level` option; modes from `modes`, else the `mode` option.
pub fn read_offer(reply: &Value) -> AcpOffer {
    let model = |id: &Value, name: &Value| -> Option<AgentModel> {
        let id = id.as_str()?.to_string();
        Some(AgentModel { name: name.as_str().unwrap_or(&id).to_string(), id })
    };
    let (mut models, current) = match (reply["models"]["availableModels"].as_array(), config_option(reply, "model")) {
        (Some(list), _) => (list.iter().filter_map(|m| model(&m["modelId"], &m["name"])).collect(), &reply["models"]["currentModelId"]),
        (None, Some(opt)) => (option_values(opt).into_iter().filter_map(|v| model(&v["value"], &v["name"])).collect(), &opt["currentValue"]),
        (None, None) => (Vec::new(), &Value::Null),
    };
    if let Some(i) = models.iter().position(|m| current.as_str() == Some(m.id.as_str())) {
        let m = models.remove(i);
        models.insert(0, m);
    }
    let values = |category: &str| -> Vec<String> {
        let opt = config_option(reply, category);
        opt.map(option_values).unwrap_or_default().into_iter().filter_map(|v| v["value"].as_str().map(String::from)).collect()
    };
    let mut modes: Vec<String> = reply["modes"]["availableModes"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str().map(String::from)).collect();
    if modes.is_empty() {
        modes = values("mode");
    }
    AcpOffer { models, efforts: values("thought_level"), modes }
}

/// session/prompt. A prompt still running is cancelled first (it ends with its own Done): ACP has no steering.
/// `preface` (instructions not given as a system prompt) goes before the first prompt only.
fn prompt(stdin: &Mutex<ChildStdin>, next_id: &AtomicU64, in_flight: &AtomicU64, preface: &Mutex<String>, session: &str, text: &str) -> anyhow::Result<()> {
    if in_flight.load(Ordering::Relaxed) > 0 {
        proc::write_json(stdin, &json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session}}))?;
    }
    in_flight.fetch_add(1, Ordering::Relaxed);
    let id = next_id.fetch_add(1, Ordering::Relaxed);
    let text = format!("{}{text}", std::mem::take(&mut *preface.lock().unwrap()));
    let params = json!({"sessionId": session, "prompt": [{"type": "text", "text": text}]});
    proc::write_json(stdin, &json!({"jsonrpc": "2.0", "id": id, "method": "session/prompt", "params": params}))
}

impl Session for AcpSession {
    fn send(&mut self, text: &str) -> anyhow::Result<()> {
        prompt(&self.stdin, &self.next_id, &self.in_flight, &self.preface, &self.session_id, text)
    }

    fn sender(&self) -> crate::Sender {
        let (stdin, next_id, in_flight, preface, session) = (self.stdin.clone(), self.next_id.clone(), self.in_flight.clone(), self.preface.clone(), self.session_id.clone());
        Box::new(move |text| prompt(&stdin, &next_id, &in_flight, &preface, &session, text))
    }

    fn resume_id(&self) -> Option<String> {
        Some(self.session_id.clone()).filter(|id| self.can_resume && !id.is_empty())
    }

    fn next_event(&mut self) -> Option<Event> {
        self.rx.recv().ok()
    }

    fn respond(&mut self, permission_id: &str, allow: bool) -> anyhow::Result<()> {
        self.respond_edited(permission_id, allow, None)
    }

    /// Only fs/write_text_file takes edits: its `content`.
    fn respond_edited(&mut self, permission_id: &str, allow: bool, input: Option<Value>) -> anyhow::Result<()> {
        let (id, method, mut p) = self
            .pending
            .lock()
            .unwrap()
            .remove(permission_id)
            .ok_or_else(|| anyhow::anyhow!("no pending permission {permission_id}"))?;
        if let (Some(content), "fs/write_text_file") = (input.as_ref().map(|i| i["content"].clone()), method.as_str()) {
            if content.is_string() {
                p["content"] = content;
            }
        }
        let reply = if method == "session/request_permission" {
            Ok(json!({"outcome": pick_option(&p["options"], allow)}))
        } else if !allow {
            Err("denied by user".to_string())
        } else {
            match method.as_str() {
                "fs/read_text_file" => read_text(&p).map(|content| json!({"content": content})),
                "fs/write_text_file" => std::fs::write(str_of(&p["path"]), str_of(&p["content"])).map(|_| json!({})).map_err(|e| e.to_string()),
                _ => create_terminal(&self.terminals, &p, &self.cfg).map(|tid| json!({"terminalId": tid})),
            }
        };
        reply_to(&self.stdin, id, reply)
    }

    fn stopper(&self) -> Box<dyn Fn() + Send> {
        let pid = self.child.id();
        Box::new(move || proc::kill_group(pid))
    }

    fn stop(&mut self) {
        for t in self.terminals.lock().unwrap().drain() {
            let _ = t.1.child.lock().unwrap().kill();
        }
        proc::kill_group(self.child.id());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for AcpSession {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn new_session_params(cfg: &SessionConfig) -> Value {
    let mut servers = vec![];
    if !cfg.mcp_url.is_empty() {
        servers.push(json!({
            "type": "http",
            "name": "kite",
            "url": cfg.mcp_url,
            "headers": [{"name": "Authorization", "value": format!("Bearer {}", cfg.mcp_token)}],
        }));
    }
    for m in cfg.mcp_servers.iter().filter(|m| m.name != "kite") {
        let env: Vec<Value> = m.env.iter().map(|(k, v)| json!({"name": k, "value": v})).collect();
        servers.push(match m.command.split_first() {
            Some((cmd, args)) => json!({"name": m.name, "command": cmd, "args": args, "env": env}),
            None => json!({"type": "http", "name": m.name, "url": m.url, "headers": []}),
        });
    }
    json!({"cwd": cfg.cwd, "mcpServers": servers})
}

/// Agent requests that need approval. ACP permission requests use the tool call `kind`
/// (read/edit/execute/...); fs and terminal requests use Kite's own tool names.
pub fn request_action(agent: &str, method: &str, p: &Value, cfg: &SessionConfig) -> Option<kite_perm::Action> {
    let (tool, args) = match method {
        "session/request_permission" => (p["toolCall"]["kind"].as_str().unwrap_or("other").to_string(), p["toolCall"].clone()),
        "fs/read_text_file" => ("read_file".into(), json!({"path": p["path"]})),
        "fs/write_text_file" => ("write_file".into(), json!({"path": p["path"], "content": p["content"]})),
        "terminal/create" => ("bash".into(), json!({"command": command_line(p), "cwd": p["cwd"], "env": p["env"]})),
        _ => return None,
    };
    // `acp:` tells kite-perm the args' `kind` comes from an ACP agent.
    Some(action(&format!("acp:{agent}"), &tool, args, cfg))
}

/// allow -> an allow_once option, deny -> a reject_once option (the *_always kinds if that is all there is).
pub fn pick_option(options: &Value, allow: bool) -> Value {
    let kinds: [&str; 2] = if allow { ["allow_once", "allow_always"] } else { ["reject_once", "reject_always"] };
    let opts = options.as_array().cloned().unwrap_or_default();
    match kinds.iter().find_map(|k| opts.iter().find(|o| o["kind"] == *k)) {
        Some(o) => json!({"outcome": "selected", "optionId": o["optionId"]}),
        None => json!({"outcome": "cancelled"}),
    }
}

pub fn parse_update(u: &Value) -> Vec<Event> {
    let text = |v: &Value| v["content"]["text"].as_str().unwrap_or("").to_string();
    match u["sessionUpdate"].as_str().unwrap_or("") {
        "agent_message_chunk" => vec![Event::Text(text(u))],
        "agent_thought_chunk" => vec![Event::Thinking(text(u))],
        "tool_call" => vec![Event::ToolCall { id: str_of(&u["toolCallId"]), name: str_of(&u["title"]), input: u["rawInput"].clone(), parent: None }],
        "tool_call_update" => {
            let status = u["status"].as_str().unwrap_or("");
            if status != "completed" && status != "failed" {
                return vec![];
            }
            let mut output: Vec<String> = u["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| match c["type"].as_str() {
                    Some("content") => c["content"]["text"].as_str().map(String::from),
                    Some("diff") => Some(format!("edited {}", str_of(&c["path"]))),
                    Some("terminal") => Some(format!("terminal {}", str_of(&c["terminalId"]))),
                    _ => None,
                })
                .collect();
            if output.is_empty() {
                if let Some(s) = u["rawOutput"].as_str() {
                    output.push(s.to_string());
                } else if !u["rawOutput"].is_null() {
                    output.push(u["rawOutput"].to_string());
                }
            }
            vec![Event::ToolResult { id: str_of(&u["toolCallId"]), output: output.join("\n"), is_error: status == "failed" }]
        }
        _ => vec![],
    }
}

fn str_of(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn reply_to(w: &Mutex<ChildStdin>, id: Value, r: Result<Value, String>) -> anyhow::Result<()> {
    let msg = match r {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": e}}),
    };
    proc::write_json(w, &msg)
}

/// `line` is 1-based, `limit` is a line count.
fn read_text(p: &Value) -> Result<String, String> {
    let s = std::fs::read_to_string(str_of(&p["path"])).map_err(|e| e.to_string())?;
    if p["line"].is_null() && p["limit"].is_null() {
        return Ok(s);
    }
    let skip = p["line"].as_u64().unwrap_or(1).saturating_sub(1) as usize;
    let take = p["limit"].as_u64().map(|n| n as usize).unwrap_or(usize::MAX);
    Ok(s.lines().skip(skip).take(take).collect::<Vec<_>>().join("\n"))
}

fn command_line(p: &Value) -> String {
    let mut parts = vec![str_of(&p["command"])];
    parts.extend(p["args"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)));
    parts.join(" ")
}

fn create_terminal(terms: &Terminals, p: &Value, cfg: &SessionConfig) -> Result<String, String> {
    let args: Vec<&str> = p["args"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    // No args: the command is a shell line.
    let mut c = if args.is_empty() {
        let mut c = Command::new("/bin/sh");
        c.arg("-c").arg(str_of(&p["command"]));
        c
    } else {
        let mut c = Command::new(str_of(&p["command"]));
        c.args(args);
        c
    };
    c.current_dir(p["cwd"].as_str().map(Into::into).unwrap_or_else(|| cfg.cwd.clone()));
    for e in p["env"].as_array().into_iter().flatten() {
        c.env(str_of(&e["name"]), str_of(&e["value"]));
    }
    proc::only_std_fds(&mut c);
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let output = Arc::new(Mutex::new(String::new()));
    let limit = p["outputByteLimit"].as_u64().unwrap_or(1 << 20) as usize;
    let pipes: [Box<dyn Read + Send>; 2] = [Box::new(child.stdout.take().unwrap()), Box::new(child.stderr.take().unwrap())];
    for mut pipe in pipes {
        let out = output.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut o = out.lock().unwrap();
                o.push_str(&String::from_utf8_lossy(&buf[..n]));
                if o.len() > limit {
                    let mut cut = o.len() - limit;
                    while !o.is_char_boundary(cut) {
                        cut += 1;
                    }
                    o.drain(..cut);
                }
            }
        });
    }
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let tid = format!("term-{}", N.fetch_add(1, Ordering::Relaxed));
    terms.lock().unwrap().insert(tid.clone(), Arc::new(Term { child: Mutex::new(child), output }));
    Ok(tid)
}

fn exit_status(t: &Term) -> Option<Value> {
    use std::os::unix::process::ExitStatusExt;
    let st = t.child.lock().unwrap().try_wait().ok()??;
    Some(json!({"exitCode": st.code(), "signal": st.signal().map(|s| s.to_string())}))
}

/// terminal/* requests other than create (create needs approval first).
fn terminal_request(w: &Arc<Mutex<ChildStdin>>, terms: &Terminals, id: Value, method: &str, p: &Value) {
    let term = terms.lock().unwrap().get(p["terminalId"].as_str().unwrap_or("")).cloned();
    let r = match (method, term) {
        ("terminal/output", Some(t)) => {
            let output = t.output.lock().unwrap().clone();
            Ok(json!({"output": output, "truncated": false, "exitStatus": exit_status(&t)}))
        }
        ("terminal/wait_for_exit", Some(t)) => {
            let w = w.clone();
            std::thread::spawn(move || loop {
                if let Some(st) = exit_status(&t) {
                    let _ = reply_to(&w, id, Ok(st));
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            });
            return;
        }
        ("terminal/kill", Some(t)) => {
            let _ = t.child.lock().unwrap().kill();
            Ok(json!({}))
        }
        ("terminal/release", Some(t)) => {
            let _ = t.child.lock().unwrap().kill();
            terms.lock().unwrap().remove(p["terminalId"].as_str().unwrap_or(""));
            Ok(json!({}))
        }
        (m, None) if m.starts_with("terminal/") => Err("unknown terminal".to_string()),
        (m, _) => {
            let msg = json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("kite does not handle {m}")}});
            let _ = proc::write_json(w, &msg);
            return;
        }
    };
    let _ = reply_to(w, id, r);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upd(s: &str) -> Vec<Event> {
        parse_update(&serde_json::from_str(s).unwrap())
    }

    #[test]
    fn updates() {
        let e = upd(r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"OK"}}"#);
        assert!(matches!(&e[..], [Event::Text(t)] if t == "OK"));
        let e = upd(r#"{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"think"}}"#);
        assert!(matches!(&e[..], [Event::Thinking(t)] if t == "think"));
        let e = upd(r#"{"sessionUpdate":"tool_call","toolCallId":"call_1","title":"Write hello.txt","kind":"edit","status":"pending","rawInput":{"path":"hello.txt"}}"#);
        assert!(matches!(&e[..], [Event::ToolCall { id, name, input, .. }] if id == "call_1" && name == "Write hello.txt" && input["path"] == "hello.txt"));
        assert!(upd(r#"{"sessionUpdate":"tool_call_update","toolCallId":"call_1","status":"in_progress"}"#).is_empty());
        let e = upd(r#"{"sessionUpdate":"tool_call_update","toolCallId":"call_1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"done"}}]}"#);
        assert!(matches!(&e[..], [Event::ToolResult { output, is_error: false, .. }] if output == "done"));
        let e = upd(r#"{"sessionUpdate":"tool_call_update","toolCallId":"call_1","status":"failed","rawOutput":{"error":"nope"}}"#);
        assert!(matches!(&e[..], [Event::ToolResult { is_error: true, .. }]));
        assert!(upd(r#"{"sessionUpdate":"plan","entries":[]}"#).is_empty());
    }

    #[test]
    fn permission_requests() {
        let cfg = SessionConfig { cwd: "/p".into(), ..Default::default() };
        let p: Value = serde_json::from_str(r#"{"sessionId":"s","toolCall":{"toolCallId":"c1","title":"rm -rf x","kind":"execute","rawInput":{"command":"rm -rf x"}},"options":[{"optionId":"a1","name":"Allow","kind":"allow_once"},{"optionId":"a2","name":"Always","kind":"allow_always"},{"optionId":"r1","name":"Reject","kind":"reject_once"}]}"#).unwrap();
        let a = request_action("gemini", "session/request_permission", &p, &cfg).unwrap();
        assert_eq!((a.agent.as_str(), a.tool.as_str()), ("acp:gemini", "execute"));
        assert_eq!(pick_option(&p["options"], true), json!({"outcome": "selected", "optionId": "a1"}));
        assert_eq!(pick_option(&p["options"], false), json!({"outcome": "selected", "optionId": "r1"}));
        assert_eq!(pick_option(&json!([]), true), json!({"outcome": "cancelled"}));

        let a = request_action("x", "fs/write_text_file", &json!({"sessionId":"s","path":"/p/a.txt","content":"hi"}), &cfg).unwrap();
        assert_eq!(a.tool, "write_file");
        let a = request_action("x", "terminal/create", &json!({"sessionId":"s","command":"ls","args":["-la"]}), &cfg).unwrap();
        assert_eq!(a.args["command"], "ls -la");
        let p = json!({"sessionId":"s","command":"ls","cwd":"/","env":[{"name":"A","value":"1"}]});
        let a = request_action("x", "terminal/create", &p, &cfg).unwrap();
        assert_eq!((a.args["cwd"].as_str(), a.args["env"][0]["name"].as_str()), (Some("/"), Some("A")));
        assert_eq!(kite_perm::classify(&a), kite_perm::Category::Shell, "cwd outside the project asks");
        assert!(request_action("x", "terminal/output", &json!({}), &cfg).is_none());
    }

    #[test]
    fn terminal_runs() {
        let terms: Terminals = Arc::default();
        let cfg = SessionConfig { cwd: std::env::temp_dir(), ..Default::default() };
        let tid = create_terminal(&terms, &json!({"command": "echo", "args": ["hello"]}), &cfg).unwrap();
        let t = terms.lock().unwrap()[&tid].clone();
        let st = loop {
            if let Some(st) = exit_status(&t) {
                break st;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(st["exitCode"], 0);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(t.output.lock().unwrap().trim(), "hello");
    }

    #[test]
    fn mcp_server_param() {
        let p = new_session_params(&SessionConfig { cwd: "/p".into(), mcp_url: "http://127.0.0.1:9/mcp".into(), mcp_token: "tok".into(), ..Default::default() });
        assert_eq!(p["mcpServers"][0]["headers"][0]["value"], "Bearer tok");
        assert_eq!(p["cwd"], "/p");
        let cfg = SessionConfig {
            mcp_servers: vec![crate::McpServer { name: "fs".into(), command: vec!["fs-mcp".into()], env: vec![("A".into(), "1".into())], ..Default::default() }],
            ..Default::default()
        };
        assert_eq!(new_session_params(&cfg)["mcpServers"][0], json!({"name": "fs", "command": "fs-mcp", "args": [], "env": [{"name": "A", "value": "1"}]}));
    }

    /// Antigravity 1.5.25 (`agy acp`), recorded 2026-12-12.
    const AGY_INIT: &str = r#"{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"promptCapabilities":{"image":true,"audio":false,"embeddedContext":true},"sessionCapabilities":{"resume":{},"close":{},"load":{},"list":{},"additionalDirectories":{},"fork":{}},"auth":{"logout":{}},"_meta":{"antigravity":{"tier":true,"systemPrompt":{"append":true},"autoReview":true}}},"agentInfo":{"name":"Antigravity ACP Server","version":"1.5.25"},"authMethods":[{"id":"oauth-personal","name":"Log in with Google"}]}"#;
    const AGY_NEW: &str = r#"{"sessionId":"9d25fb94","models":{"availableModels":[{"modelId":"gemini-4-hydrogen-high","name":"Gemini 4 Hydrogen (High)"},{"modelId":"gemini-4-hydrogen-xhigh","name":"Gemini 4 Hydrogen (XHigh)"},{"modelId":"gemini-4-hydrogen-medium","name":"Gemini 4 Hydrogen (Medium)"},{"modelId":"gemini-4-hydrogen-low","name":"Gemini 4 Hydrogen (Low)"}],"currentModelId":"gemini-4-hydrogen-high"},"modes":{"currentModeId":"default","availableModes":[{"id":"default","name":"Default"},{"id":"accept-edits","name":"Accept edits"},{"id":"auto","name":"Auto"},{"id":"plan","name":"Plan"}]},"configOptions":[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"gemini-4-hydrogen","options":[{"value":"gemini-4-hydrogen","name":"Gemini 4 Hydrogen"}]},{"id":"thought_level","name":"Thinking Level","category":"thought_level","type":"select","currentValue":"high","options":[{"value":"low","name":"Low"},{"value":"medium","name":"Medium"},{"value":"high","name":"High"},{"value":"xhigh","name":"Extra"}]},{"id":"mode","name":"Mode","category":"mode","type":"select","currentValue":"default","options":[{"value":"default","name":"Default"},{"value":"accept-edits","name":"Accept edits"},{"value":"auto","name":"Auto"},{"value":"plan","name":"Plan"}]}],"_meta":{"antigravity":{"tier":{"name":"Antigravity Starter Quota","id":"free-tier","upgradeUri":"https://antigravity.google/g1-upgrade"}}}}"#;

    fn ids(o: &AcpOffer) -> Vec<&str> {
        o.models.iter().map(|m| m.id.as_str()).collect()
    }

    #[test]
    fn offers() {
        let o = read_offer(&serde_json::from_str(AGY_NEW).unwrap());
        assert_eq!(ids(&o), ["gemini-4-hydrogen-high", "gemini-4-hydrogen-xhigh", "gemini-4-hydrogen-medium", "gemini-4-hydrogen-low"]);
        assert_eq!(o.models[3].name, "Gemini 4 Hydrogen (Low)");
        assert_eq!(o.efforts, ["low", "medium", "high", "xhigh"]);
        assert_eq!(o.modes, ["default", "accept-edits", "auto", "plan"]);

        // Gemini CLI style: only `models`, the current one not first.
        let o = read_offer(&json!({"sessionId": "s", "models": {"availableModels": [{"modelId": "gemini-flash", "name": "Flash"}, {"modelId": "gemini-pro"}], "currentModelId": "gemini-pro"}}));
        assert_eq!(ids(&o), ["gemini-pro", "gemini-flash"]);
        assert_eq!(o.models[0].name, "gemini-pro", "no name: the id");
        assert!(o.efforts.is_empty() && o.modes.is_empty());

        // Only `configOptions`, with grouped model options.
        let o = read_offer(&json!({"sessionId": "s", "configOptions": [
            {"id": "m", "category": "model", "type": "select", "currentValue": "b", "options": [{"group": "g", "name": "G", "options": [{"value": "a", "name": "A"}, {"value": "b", "name": "B"}]}]},
            {"id": "mode", "category": "mode", "type": "select", "currentValue": "build", "options": [{"value": "build", "name": "Build"}, {"value": "plan", "name": "Plan"}]},
        ]}));
        assert_eq!(ids(&o), ["b", "a"]);
        assert_eq!(o.modes, ["build", "plan"]);

        assert_eq!(read_offer(&json!({"sessionId": "s"})), AcpOffer::default());
    }

    /// Runs open + configure against canned agent replies; returns the result and the requests Kite sent.
    fn handshake(replies: &[Value], cfg: &SessionConfig) -> (anyhow::Result<Opened>, Vec<Value>) {
        static N: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!("kite-acp-open-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let mut child = Command::new("/bin/sh").arg("-c").arg(format!("cat > {}", path.display())).stdin(Stdio::piped()).spawn().unwrap();
        let stdin = Mutex::new(child.stdin.take().unwrap());
        // A reply {"error": "msg"} becomes a JSON-RPC error.
        let line = |i: usize, r: &Value| match r["error"].as_str() {
            Some(msg) => json!({"jsonrpc": "2.0", "id": i + 1, "error": {"code": -32000, "message": msg}}),
            None => json!({"jsonrpc": "2.0", "id": i + 1, "result": r}),
        };
        let lines: String = replies.iter().enumerate().map(|(i, r)| format!("{}\n", line(i, r))).collect();
        let mut stdout = std::io::Cursor::new(lines);
        let command = ["/Users/x/.local/bin/agy".to_string(), "acp".to_string()];
        let r = open("agy", &command, &stdin, &mut stdout, &Mutex::default(), cfg).and_then(|o| configure("agy", &stdin, &mut stdout, &o, cfg).map(|_| o));
        drop(stdin);
        child.wait().unwrap();
        let sent = std::fs::read_to_string(&path).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        let _ = std::fs::remove_file(&path);
        (r, sent)
    }

    #[test]
    fn opens_with_model_effort_and_instructions() {
        let (init, new): (Value, Value) = (serde_json::from_str(AGY_INIT).unwrap(), serde_json::from_str(AGY_NEW).unwrap());
        let cfg = SessionConfig { cwd: "/p".into(), model: Some("gemini-4-hydrogen-low".into()), effort: Some("xhigh".into()), system_prompt: "Be brief.".into(), ..Default::default() };
        let (r, sent) = handshake(&[init.clone(), new.clone(), json!({}), json!({})], &cfg);
        let o = r.unwrap();
        assert_eq!((o.session_id.as_str(), o.can_resume, o.system_prompt), ("9d25fb94", true, true));
        let methods: Vec<&str> = sent.iter().map(|v| v["method"].as_str().unwrap()).collect();
        assert_eq!(methods, ["initialize", "session/new", "session/set_model", "session/set_config_option"]);
        assert_eq!(sent[1]["params"]["_meta"]["antigravity"]["systemPrompt"]["append"], "Be brief.");
        assert_eq!(sent[2]["params"], json!({"sessionId": "9d25fb94", "modelId": "gemini-4-hydrogen-low"}));
        assert_eq!(sent[3]["params"], json!({"sessionId": "9d25fb94", "configId": "thought_level", "value": "xhigh"}));

        // A model the agent rejects fails the start with its message.
        let cfg = SessionConfig { model: Some("bogus".into()), ..Default::default() };
        let (r, _) = handshake(&[init.clone(), new.clone(), json!({"error": "Unknown model ID: bogus"})], &cfg);
        assert_eq!(r.err().unwrap().to_string(), "agy model bogus: Unknown model ID: bogus");

        // Only a `model` config option: set through it.
        let new = json!({"sessionId": "s", "configOptions": [{"id": "model", "category": "model", "options": [{"value": "a"}]}], "modes": {"currentModeId": "auto", "availableModes": [{"id": "default"}, {"id": "auto"}]}});
        let cfg = SessionConfig { model: Some("a".into()), effort: Some("high".into()), ..Default::default() };
        let (r, sent) = handshake(&[json!({"agentCapabilities": {}}), new, json!({}), json!({})], &cfg);
        let o = r.unwrap();
        assert!(!o.can_resume && !o.system_prompt);
        let methods: Vec<&str> = sent.iter().map(|v| v["method"].as_str().unwrap()).collect();
        assert_eq!(methods, ["initialize", "session/new", "session/set_config_option", "session/set_mode"], "no thought level: effort ignored; mode back to default");
        assert_eq!(sent[2]["params"]["value"], "a");
        assert_eq!(sent[3]["params"]["modeId"], "default");
    }

    #[test]
    fn opens_resumed_or_signed_out() {
        let init: Value = serde_json::from_str(AGY_INIT).unwrap();
        let cfg = SessionConfig { resume: Some("old".into()), ..Default::default() };
        let (r, sent) = handshake(&[init.clone(), serde_json::from_str(AGY_NEW).unwrap()], &cfg);
        assert_eq!(r.unwrap().session_id, "old");
        assert_eq!((sent[1]["method"].as_str(), sent[1]["params"]["sessionId"].as_str()), (Some("session/resume"), Some("old")));

        let (_, sent) = handshake(&[json!({"agentCapabilities": {"loadSession": true}}), json!({})], &cfg);
        assert_eq!(sent[1]["method"], "session/load");
        let (_, sent) = handshake(&[json!({"agentCapabilities": {}}), json!({"sessionId": "new"})], &cfg);
        assert_eq!(sent[1]["method"], "session/new", "an agent that cannot resume starts a new session");

        let (r, _) = handshake(&[init, json!({"error": "Authentication required"})], &SessionConfig::default());
        assert_eq!(r.err().unwrap().to_string(), "agy: Authentication required. Run `agy` in Terminal once and sign in.");
    }

    #[test]
    fn steer_cancels_then_prompts() {
        let path = std::env::temp_dir().join(format!("kite-acp-steer-{}", std::process::id()));
        let mut child = Command::new("/bin/sh").arg("-c").arg(format!("cat > {}", path.display())).stdin(Stdio::piped()).spawn().unwrap();
        let stdin = Mutex::new(child.stdin.take().unwrap());
        let (ids, flying, preface) = (AtomicU64::new(1), AtomicU64::new(0), Mutex::new("Be brief. ".to_string()));
        prompt(&stdin, &ids, &flying, &preface, "s", "first").unwrap();
        prompt(&stdin, &ids, &flying, &preface, "s", "go left").unwrap();
        drop(stdin);
        child.wait().unwrap();
        let sent: Vec<Value> = std::fs::read_to_string(&path).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        let _ = std::fs::remove_file(&path);
        let methods: Vec<&str> = sent.iter().map(|v| v["method"].as_str().unwrap()).collect();
        assert_eq!(methods, ["session/prompt", "session/cancel", "session/prompt"]);
        assert_eq!(sent[0]["params"]["prompt"][0]["text"], "Be brief. first", "instructions go before the first prompt");
        assert_eq!(sent[2]["params"]["prompt"][0]["text"], "go left");
        assert_eq!(flying.load(Ordering::Relaxed), 2);
    }
}
