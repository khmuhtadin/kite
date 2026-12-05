//! The agent features beyond chatting (contract.luau "Agent UX"): page summary, automations, user MCP
//! servers, skills, memory and the AI switch. Actions arrive through agent_runner::invoke.
use crate::{ai, automations, mcp_servers, memory_ui, page_summary, skills};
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
    "memory_list",
    "memory_add",
    "memory_edit",
    "memory_delete",
    "set_ai_enabled",
];

pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| crate::agent_runner::invoke(name, &arg));
    }
    skills::install();
    skills::publish();
    mcp_servers::publish();
    automations::install();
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
        "memory_list" => memory_ui::list(Some(arg.as_str().unwrap_or(""))),
        "memory_add" => memory_ui::add(s("text"), s("tags")),
        "memory_edit" => {
            if let Some(id) = arg["id"].as_i64() {
                memory_ui::edit(id, s("text"), s("tags"));
            }
        }
        "memory_delete" => arg.as_i64().map(memory_ui::delete).unwrap_or_default(),
        "set_ai_enabled" => ai::set(arg.as_bool().unwrap_or(true)),
        _ => eprintln!("kite: unknown action {name}"),
    }
}
