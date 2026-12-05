//! Steering and take-over helpers. Steering itself is kite-agents' `Sessions::steer`: a message sent while
//! a chat's agent works goes into its running turn through the process's `Sender`.
use serde_json::Value as Json;

/// The tab an agent's browser tool call acts on (`tab` in its input).
pub fn agent_tab(input: &Json) -> Option<u64> {
    input["tab"].as_u64()
}

/// The tab `open` made ("opened tab 12 ...").
pub fn opened_tab(output: &str) -> Option<u64> {
    output.strip_prefix("opened tab ")?.split_whitespace().next()?.parse().ok()
}

/// The message that hands the browser back after `take_over`.
pub fn hand_back_prompt(note: &str) -> String {
    let note = note.trim();
    if note.is_empty() {
        "I took over the browser for a moment and I'm handing it back. Pages may have changed: check the tab before you continue.".into()
    } else {
        format!("I took over the browser and did: {note}\nPages may have changed: check the tab, then continue.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(opened_tab("opened tab 12\nurl: x"), Some(12));
        assert_eq!(opened_tab("clicked"), None);
        assert_eq!(agent_tab(&serde_json::json!({"tab": 4, "ref": "e1"})), Some(4));
        assert!(hand_back_prompt("filled the form").contains("did: filled the form"));
        assert!(hand_back_prompt(" ").contains("handing it back"));
    }
}
