//! Tiny MCP client: JSON-RPC over Streamable HTTP (Bearer token) or a stdio command.
use crate::proc::{self, Proc};
use serde_json::{json, Value};
use std::path::Path;

pub struct Mcp {
    agent: ureq::Agent,
    url: String,
    token: String,
    session: Option<String>,
    next_id: u64,
    /// A stdio server (the user's): its process instead of `url`.
    stdio: Option<Proc>,
}

impl Drop for Mcp {
    fn drop(&mut self) {
        if let Some(p) = &mut self.stdio {
            proc::kill_group(p.child.id());
            let _ = p.child.kill();
            let _ = p.child.wait();
        }
    }
}

impl Mcp {
    pub fn connect(url: &str, token: &str) -> anyhow::Result<Mcp> {
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let mut m = Mcp { agent, url: url.into(), token: token.into(), session: None, next_id: 0, stdio: None };
        m.initialize()?;
        Ok(m)
    }

    /// A user's server: `command` (stdio, through the login shell like the agents) or `url`.
    pub fn connect_server(s: &crate::McpServer, cwd: &Path) -> anyhow::Result<Mcp> {
        if s.command.is_empty() {
            return Mcp::connect(&s.url, "");
        }
        let env: Vec<(&str, String)> = s.env.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        let p = proc::spawn(&s.command, cwd, &env)?;
        let agent: ureq::Agent = ureq::Agent::config_builder().build().into();
        let mut m = Mcp { agent, url: String::new(), token: String::new(), session: None, next_id: 0, stdio: Some(p) };
        m.initialize()?;
        Ok(m)
    }

    fn initialize(&mut self) -> anyhow::Result<()> {
        let m = self;
        m.request(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "kite-agents", "version": env!("CARGO_PKG_VERSION")}}),
        )?;
        m.post(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
        Ok(())
    }

    /// Tool definitions as returned by tools/list.
    pub fn tools(&mut self) -> anyhow::Result<Vec<Value>> {
        Ok(self.request("tools/list", json!({}))?["tools"].as_array().cloned().unwrap_or_default())
    }

    /// Returns (text output, is_error).
    pub fn call_tool(&mut self, name: &str, args: &Value) -> anyhow::Result<(String, bool)> {
        let r = self.request("tools/call", json!({"name": name, "arguments": args}))?;
        let text = r["content"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|b| match b["text"].as_str() {
                Some(t) => t.to_string(),
                None => format!("[{}]", b["type"].as_str().unwrap_or("content")),
            })
            .collect::<Vec<_>>()
            .join("\n");
        Ok((text, r["isError"].as_bool().unwrap_or(false)))
    }

    fn request(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        self.next_id += 1;
        let id = self.next_id;
        let req = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if let Some(p) = &mut self.stdio {
            proc::write_json(&p.stdin, &req)?;
            loop {
                let msg = proc::read_json(&mut p.stdout).ok_or_else(|| anyhow::anyhow!("mcp {method}: server exited"))?;
                if msg["id"] == id && msg.get("method").is_none() {
                    if let Some(e) = msg.get("error") {
                        anyhow::bail!("mcp {method}: {}", e["message"].as_str().unwrap_or("error"));
                    }
                    return Ok(msg["result"].clone());
                }
            }
        }
        let body = self.post(&req)?;
        // Plain JSON, or an SSE stream whose data lines carry the response.
        let msg = std::iter::once(body.as_str())
            .chain(body.lines().filter_map(|l| l.strip_prefix("data:")))
            .filter_map(|s| serde_json::from_str::<Value>(s.trim()).ok())
            .find(|v| v["id"] == id)
            .ok_or_else(|| anyhow::anyhow!("mcp {method}: no response"))?;
        if let Some(e) = msg.get("error") {
            anyhow::bail!("mcp {method}: {}", e["message"].as_str().unwrap_or("error"));
        }
        Ok(msg["result"].clone())
    }

    fn post(&mut self, msg: &Value) -> anyhow::Result<String> {
        if let Some(p) = &self.stdio {
            proc::write_json(&p.stdin, msg)?;
            return Ok(String::new());
        }
        let mut req = self
            .agent
            .post(&self.url)
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", "2025-06-18")
            // Tool calls answer as an event stream with no length: the reply ends when the connection does.
            .header("Connection", "close");
        if !self.token.is_empty() {
            req = req.header("Authorization", &format!("Bearer {}", self.token));
        }
        if let Some(s) = &self.session {
            req = req.header("Mcp-Session-Id", s);
        }
        let mut resp = req.send_json(msg)?;
        if let Some(s) = resp.headers().get("mcp-session-id") {
            self.session = Some(s.to_str()?.to_string());
        }
        let status = resp.status();
        let body = resp.body_mut().read_to_string()?;
        if !status.is_success() {
            anyhow::bail!("mcp http {status}: {body}");
        }
        Ok(body)
    }
}
