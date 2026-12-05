//! Tiny MCP client: JSON-RPC over Streamable HTTP with a Bearer token.
use serde_json::{json, Value};

pub struct Mcp {
    agent: ureq::Agent,
    url: String,
    token: String,
    session: Option<String>,
    next_id: u64,
}

impl Mcp {
    pub fn connect(url: &str, token: &str) -> anyhow::Result<Mcp> {
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let mut m = Mcp { agent, url: url.into(), token: token.into(), session: None, next_id: 0 };
        m.request(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "kite-agents", "version": env!("CARGO_PKG_VERSION")}}),
        )?;
        m.post(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
        Ok(m)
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
        let body = self.post(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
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
        let mut req = self
            .agent
            .post(&self.url)
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", "2025-06-18");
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
