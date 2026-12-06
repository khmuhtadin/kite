//! The agent features beyond chatting (contract.luau "Agent UX"): page summary, automations, user MCP
//! servers, skills, memory and the AI switch. Actions arrive through agent_runner::invoke.
use crate::{ai, automations, awareness, mcp_servers, memory, page_summary, skills};
use serde_json::Value as Json;
use zgx_script::ScriptHost;

pub const ACTIONS: &[&str] = &[
    "summarize_page",
    "ask_about_page",
    "create_automation",
    "update_automation",
    "pause_automation",
    "run_automation_now",
    "delete_automation",
    "confirm_automation",
    "save_mcp_server",
    "remove_mcp_server",
    "set_skill_enabled",
    "skills_refresh",
    "skills_reveal",
    "memory_open",
    "memory_save",
    "memory_delete",
    "memory_revert",
    "memory_forget_all",
    "set_memory_enabled",
    "set_memory_retention",
    "set_chat_memory",
    "set_ai_enabled",
];

pub fn install(host: &ScriptHost) {
    for name in ACTIONS.iter().chain(awareness::ACTIONS) {
        host.action(*name, move |arg| crate::agent_runner::invoke(name, &arg));
    }
    skills::install();
    skills::publish();
    mcp_servers::publish();
    automations::install();
    memory::install();
    awareness::install();
    ai::publish();
}

pub fn invoke(name: &str, arg: &Json) {
    let s = |k: &str| arg[k].as_str().unwrap_or("");
    match name {
        "summarize_page" => page_summary::summarize(),
        "ask_about_page" => page_summary::ask(arg.as_str().unwrap_or("")),
        "create_automation" | "update_automation" => automations::save(arg),
        "pause_automation" => {
            if let Some(id) = arg["id"].as_u64() {
                automations::pause(id, arg["paused"].as_bool().unwrap_or(true));
            }
        }
        "run_automation_now" => arg.as_u64().map(automations::run_now).unwrap_or_default(),
        "delete_automation" => arg.as_u64().map(automations::delete).unwrap_or_default(),
        "confirm_automation" => arg.as_u64().map(automations::confirm).unwrap_or_default(),
        "save_mcp_server" => mcp_servers::save(arg),
        "remove_mcp_server" => mcp_servers::remove(arg.as_str().unwrap_or("")),
        "set_skill_enabled" => skills::set_enabled(s("name"), arg["enabled"].as_bool().unwrap_or(true)),
        "skills_refresh" => skills::publish(),
        "skills_reveal" => skills::reveal(),
        "set_ai_enabled" => ai::set(arg.as_bool().unwrap_or(true)),
        _ if memory::invoke(name, arg) => {}
        _ if awareness::invoke(name, arg) => {}
        _ => eprintln!("kite: unknown action {name}"),
    }
}
