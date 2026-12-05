//! The user's own MCP servers (Settings): `mcp_servers.json` (0600: env may hold keys), given to every
//! agent next to Kite's server (kite-agents `SessionConfig::mcp_servers`). Their tools are unknown to
//! kite-perm: each asks, and an answer can be remembered per tool.
use crate::agent_runner;
use kite_agents::McpServer;
use serde_json::{json, Value as Json};
use std::{io::Write, os::unix::fs::OpenOptionsExt};

fn path() -> std::path::PathBuf {
    crate::data_dir().join("mcp_servers.json")
}

pub fn load() -> Vec<McpServer> {
    std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn store(list: &[McpServer]) {
    let _ = std::fs::remove_file(path());
    let file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path());
    if let Err(e) = file.and_then(|mut f| f.write_all(serde_json::to_string_pretty(list).unwrap().as_bytes())) {
        eprintln!("kite: mcp_servers.json: {e}");
    }
}

/// Names become tool prefixes (`<name>__<tool>`): letters, digits, `-` and `_` only.
fn valid_name(name: &str) -> bool {
    !name.is_empty() && name != "kite" && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// `save_mcp_server` arg: { name, command: string (split on spaces) | {string}, url, env: {KEY: value} }.
pub fn save(arg: &Json) {
    let name = arg["name"].as_str().unwrap_or("").to_string();
    if !valid_name(&name) {
        agent_runner::notice(json!({"text": "MCP server names use letters, digits, - and _ (not \"kite\")", "kind": "error"}));
        return;
    }
    let command: Vec<String> = match &arg["command"] {
        Json::String(s) => s.split_whitespace().map(String::from).collect(),
        Json::Array(a) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        _ => Vec::new(),
    };
    let url = arg["url"].as_str().unwrap_or("").trim().to_string();
    if command.is_empty() == url.is_empty() {
        agent_runner::notice(json!({"text": "Give the MCP server a command or a URL", "kind": "error"}));
        return;
    }
    let env = arg["env"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect();
    let mut list = load();
    list.retain(|m| m.name != name);
    list.push(McpServer { name, command, url, env });
    store(&list);
    publish();
}

pub fn remove(name: &str) {
    let mut list = load();
    list.retain(|m| m.name != name);
    store(&list);
    publish();
}

/// `kite.mcp_servers`: env values stay out of the UI (only their names).
pub fn publish() {
    let list: Vec<Json> = load()
        .iter()
        .map(|m| {
            let env: Vec<&str> = m.env.iter().map(|(k, _)| k.as_str()).collect();
            json!({"name": m.name, "command": m.command.join(" "), "url": m.url, "env_keys": env})
        })
        .collect();
    agent_runner::set_shared("kite.mcp_servers", Json::Array(list));
}

#[cfg(test)]
mod tests {
    #[test]
    fn names() {
        assert!(super::valid_name("my-notes_2"));
        assert!(!super::valid_name("kite") && !super::valid_name("a b") && !super::valid_name(""));
    }
}
