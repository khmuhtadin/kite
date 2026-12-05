//! Kite MCP server over stdio with a headless Chrome as the browser and an
//! allow-all approver that logs to stderr. For trying the tools with real agents:
//!   claude -p --mcp-config '{"mcpServers":{"kite":{"command":"<path to this example binary>"}}}' ...
#[path = "../tests/common/mod.rs"]
mod common;
use std::sync::Arc;

struct LogApprover;

impl kite_mcp::Approver for LogApprover {
    fn approve(&self, _chat: Option<&str>, a: kite_perm::Action) -> bool {
        eprintln!("approve {} {} {}", a.agent, a.tool, a.args);
        true
    }
}

fn main() -> anyhow::Result<()> {
    let browser = Arc::new(common::ChromeBrowser::launch().ok_or_else(|| anyhow::anyhow!("chrome-headless-shell not found"))?);
    let result = kite_mcp::serve_stdio(browser.clone(), Arc::new(LogApprover), Arc::new(common::Notes::default()), Arc::new(common::Kite::default()));
    browser.chrome.kill(); // stdin closed: the agent is done
    result
}
