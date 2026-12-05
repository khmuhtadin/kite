//! The AI off switch (`ai.json`). Off: no agent process starts, the MCP server is off (and refuses
//! every tool while it still runs), automations wait, the panel stays hidden.
use crate::{agent_runner, automations, mcp_host};
use serde_json::json;
use std::sync::atomic::{AtomicU8, Ordering};

/// 0: not read yet, 1: off, 2: on.
static STATE: AtomicU8 = AtomicU8::new(0);

fn path() -> std::path::PathBuf {
    crate::data_dir().join("ai.json")
}

pub fn enabled() -> bool {
    if STATE.load(Ordering::Relaxed) == 0 {
        let v: serde_json::Value = std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({}));
        let on = v["enabled"].as_bool().unwrap_or(true);
        STATE.store(if on { 2 } else { 1 }, Ordering::Relaxed);
    }
    STATE.load(Ordering::Relaxed) == 2
}

/// `set_ai_enabled` (main thread).
pub fn set(on: bool) {
    if let Err(e) = std::fs::write(path(), json!({"enabled": on}).to_string()) {
        eprintln!("kite: ai.json: {e}");
    }
    STATE.store(if on { 2 } else { 1 }, Ordering::Relaxed);
    if on {
        let port = mcp_host::start();
        agent_runner::set_shared("kite.mcp", json!({"port": port, "running": true}));
    } else {
        agent_runner::stop_agent();
        automations::stop_all();
        mcp_host::stop();
        agent_runner::set_shared("kite.mcp", json!({"port": 0, "running": false}));
    }
    publish();
    agent_runner::publish();
}

pub fn publish() {
    agent_runner::set_shared("kite.ai_enabled", json!(enabled()));
}
