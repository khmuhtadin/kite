//! Capabilities the user turned off in Settings › Capabilities: their tools are left out of `tools/list` and
//! refused by `tools/call`, for every caller. kite-app says which are off (`set_source`, read at each call).
use serde_json::Value;
use std::sync::Mutex;

/// (capability, its tools). A name ending in `*` is a prefix.
pub const CAPABILITIES: &[(&str, &[&str])] = &[
    (
        "browser",
        &[
            "tabs", "open", "navigate", "snapshot", "click", "type", "fill", "select", "press", "upload", "scroll", "hover", "wait",
            "eval", "secure_input", "autofill", "new_password", "sms_codes", "verify_in_tab", "cards", "autofill_card", "text", "screenshot", "back", "forward", "close", "dialog", "tabs_handoff", "boost_save",
        ],
    ),
    ("web", &["request", "network", "web_read"]),
    ("computer", &["computer_*"]),
    ("memory", &["memory_search", "memory_write"]),
    ("subagents", &["agents_*", "board_post", "board_read"]),
];

static SOURCE: Mutex<Option<fn() -> Vec<String>>> = Mutex::new(None);

/// Once, by the app: the capabilities that are off now.
pub fn set_source(off: fn() -> Vec<String>) {
    *SOURCE.lock().unwrap() = Some(off);
}

fn off() -> Vec<String> {
    let source = *SOURCE.lock().unwrap();
    source.map(|f| f()).unwrap_or_default()
}

/// Whether `tool` belongs to a capability in `off`.
pub fn hidden_by(tool: &str, off: &[String]) -> bool {
    CAPABILITIES.iter().filter(|(cap, _)| off.iter().any(|o| o == cap)).flat_map(|(_, tools)| tools.iter()).any(|t| match t.strip_suffix('*') {
        Some(prefix) => tool.starts_with(prefix),
        None => tool == *t,
    })
}

pub fn hidden(tool: &str) -> bool {
    hidden_by(tool, &off())
}

/// `tools` without the ones a capability that is off holds.
pub fn filter(tools: Vec<Value>) -> Vec<Value> {
    filter_by(tools, &off())
}

fn filter_by(tools: Vec<Value>, off: &[String]) -> Vec<Value> {
    tools.into_iter().filter(|t| !hidden_by(t["name"].as_str().unwrap_or(""), off)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn names(tools: &[Value]) -> Vec<&str> {
        tools.iter().map(|t| t["name"].as_str().unwrap()).collect()
    }

    #[test]
    fn off_capabilities_hide_their_tools() {
        let off = vec!["browser".to_string(), "subagents".to_string(), "computer".to_string()];
        assert!(hidden_by("click", &off));
        assert!(hidden_by("agents_start", &off));
        assert!(hidden_by("board_read", &off));
        assert!(hidden_by("computer_click", &off));
        assert!(!hidden_by("request", &off), "web is on");
        assert!(!hidden_by("memory_search", &off));
        assert!(!hidden_by("kite_status", &off), "Kite's own tools stay");
        assert!(!hidden_by("approve", &off));
        assert!(!hidden_by("click", &[]));
    }

    #[test]
    fn the_list_and_the_real_tools() {
        // Every tool named here exists (a renamed tool would silently stay visible).
        let all: Vec<Value> = [crate::tools::list().as_array().unwrap().clone(), crate::net::list(), crate::computer::list()].concat();
        for (_, tools) in CAPABILITIES {
            for t in *tools {
                let found = match t.strip_suffix('*') {
                    Some(prefix) => all.iter().any(|x| x["name"].as_str().unwrap().starts_with(prefix)),
                    None => all.iter().any(|x| x["name"] == *t),
                };
                assert!(found, "{t} is not a tool");
            }
        }
        let off = vec!["web".to_string(), "memory".to_string()];
        let left = filter_by(vec![json!({"name": "web_read"}), json!({"name": "memory_write"}), json!({"name": "open"})], &off);
        assert_eq!(names(&left), vec!["open"]);
    }
}
