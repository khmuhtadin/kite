//! Editable approval cards: which values the user may change before allowing (the command, the file
//! content, the text to type), "Move to Bin instead" for a plain `rm`, and applying the answer.
//! Rows are editable only where Kite can hand the edit back: Claude (`updatedInput` of its
//! permission prompt), Kite's browser tools (any agent), the OpenAI loop, and ACP file writes.
use kite_agents::bin;
use kite_perm::Action;
use serde_json::{json, Value as Json};
use std::path::PathBuf;

/// (row label, args key) the user may edit for this action.
fn fields(a: &Action) -> Vec<(&'static str, &'static str)> {
    let tool = a.tool.strip_prefix("mcp__kite__").unwrap_or(&a.tool);
    let list: &[(&str, &str)] = match tool {
        "Bash" | "bash" => &[("Command", "command")],
        "Write" | "write_file" => &[("Content", "content")],
        "Edit" | "edit_file" => &[("New text", "new_string")],
        "type" | "fill" => &[("Text", "text")],
        _ => &[],
    };
    list.iter().copied().filter(|(_, key)| a.args[*key].is_string()).collect()
}

/// For an agent's own permission events (not the MCP approver): edits reach the tool only where
/// Kite runs it.
pub fn event_supports_edits(a: &Action) -> bool {
    a.agent == "openai" || (a.agent.starts_with("acp:") && a.tool == "write_file")
}

/// The command and folder of a plain `rm` that can go to the Bin instead.
fn rm_command(a: &Action) -> Option<String> {
    let tool = a.tool.as_str();
    let cmd = a.args["command"].as_str().filter(|_| tool == "Bash" || tool == "bash")?;
    bin::rm_paths(cmd).map(|_| cmd.to_string())
}

fn cwd(a: &Action) -> PathBuf {
    a.args["cwd"]
        .as_str()
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| a.project_root.clone())
        .unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()))
}

/// Mark rows editable (`key`, the name used in `answer_approval`'s `edits`) and offer the Bin.
pub fn extend(card: &mut Json, a: &Action, editable: bool) {
    if !editable {
        return;
    }
    for (label, key) in fields(a) {
        let value = a.args[key].as_str().unwrap_or("").to_string();
        let rows = card["rows"].as_array_mut().unwrap();
        match rows.iter_mut().find(|r| r["label"] == label && r["value"] == value.as_str()) {
            Some(r) => r["key"] = json!(key),
            None => rows.push(json!({"label": label, "value": value, "key": key})),
        }
    }
    if rm_command(a).is_some() {
        card["bin"] = json!(true);
    }
}

/// The args to run with: the user's edits on editable keys, or the `rm` rewritten to move to the Bin.
/// None when the move to the Bin cannot be done (the command is then not run at all).
pub fn apply(a: &Action, editable: bool, edits: &Json, to_bin: bool) -> Option<Json> {
    let mut args = a.args.clone();
    if !editable {
        return Some(args);
    }
    for (_, key) in fields(a) {
        if let Some(v) = edits[key].as_str() {
            args[key] = json!(v);
        }
    }
    if to_bin {
        let cmd = args["command"].as_str().unwrap_or("").to_string();
        let Some(mv) = rm_command(a).and_then(|_| bin::bin_command(&bin::root(), &cmd, &cwd(a))) else {
            eprintln!("kite: could not move {cmd:?} to the Bin; not running it");
            return None;
        };
        args["command"] = json!(mv);
    }
    Some(args)
}
