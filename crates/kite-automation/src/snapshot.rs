//! Accessibility.getFullAXTree -> compact indented text with refs.
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

pub const MAX_SNAPSHOT: usize = 40_000;

/// Roles that only wrap other content. Their children are printed in their place.
const TRANSPARENT: &[&str] = &[
    "generic", "none", "presentation", "paragraph", "InlineTextBox", "LineBreak", "LayoutTable",
    "LayoutTableRow", "LayoutTableCell", "Div", "Pre", "Section", "Abbr", "Ruby", "Mark",
    "emphasis", "strong", "subscript", "superscript", "code", "time", "DescriptionListDetail",
    "DescriptionListTerm", "group", "Unknown", "LabelText", "MenuListPopup",
];

/// What a password field's value shows as: never its text, never its length.
pub const PASSWORD_MASK: &str = "••••";

/// Render the AX tree. Refs are `e<backendDOMNodeId>`, so they stay valid
/// for as long as the DOM node lives, across snapshots. `passwords`: the backend ids of password inputs; their
/// value shows as `password: ••••` (so does any value Chrome already masks with bullets).
pub fn render(nodes: &[Value], passwords: &HashSet<i64>) -> String {
    let by_id: HashMap<&str, &Value> = nodes.iter().filter_map(|n| Some((n["nodeId"].as_str()?, n))).collect();
    let mut out = String::new();
    if let Some(root) = nodes.first() {
        walk(root, &by_id, passwords, 0, 0, "", &mut out);
    }
    if out.len() > MAX_SNAPSHOT {
        let mut cut = MAX_SNAPSHOT;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
        out.push_str("\n... (snapshot truncated; use text or scroll)\n");
    }
    out
}

pub(super) fn field_candidate(n: &Value) -> bool {
    let value = &n["value"]["value"];
    matches!(n["role"]["value"].as_str(), Some("textbox" | "searchbox" | "combobox" | "spinbutton"))
        || value.is_number() || value.as_str().is_some_and(|s| !s.is_empty())
}

fn walk(n: &Value, by_id: &HashMap<&str, &Value>, passwords: &HashSet<i64>, depth: usize, nesting: usize, parent_name: &str, out: &mut String) {
    if out.len() > MAX_SNAPSHOT {
        return;
    }
    if nesting >= 256 {
        out.push_str("... (snapshot nesting truncated)\n");
        return;
    }
    let role = n["role"]["value"].as_str().unwrap_or("");
    let name = n["name"]["value"].as_str().unwrap_or("").trim();
    let ignored = n["ignored"].as_bool().unwrap_or(false);

    let children = || {
        n["childIds"].as_array().into_iter().flatten().filter_map(|id| by_id.get(id.as_str()?).copied())
    };

    let private = n["backendDOMNodeId"].as_i64().map_or_else(|| field_candidate(n), |id| passwords.contains(&id));
    if private && (ignored || role == "StaticText" || role.is_empty() || TRANSPARENT.contains(&role)) {
        return; // Don't flatten a private field into its textual children.
    }
    if role == "StaticText" {
        if !name.is_empty() && name != parent_name && !parent_name.contains(name) {
            let _ = writeln!(out, "{}text \"{}\"", "  ".repeat(depth), clip(name, 200));
        }
        return;
    }
    if ignored || (TRANSPARENT.contains(&role) && name.is_empty()) || role.is_empty() {
        for c in children() {
            walk(c, by_id, passwords, depth, nesting + 1, parent_name, out);
        }
        return;
    }

    let role = if role == "RootWebArea" { "page" } else { role };
    let indent = "  ".repeat(depth);
    let _ = write!(out, "{indent}{role}");
    let value = match &n["value"]["value"] {
        Value::String(s) => s.clone(),
        Value::Number(x) => x.to_string(),
        _ => String::new(),
    };
    let password = private || (!value.is_empty() && value.chars().all(|c| c == '•'));
    if !name.is_empty() && !(password && !value.is_empty() && name.contains(&value)) {
        let _ = write!(out, " \"{}\"", clip(name, 200));
    }
    if password {
        let _ = write!(out, " password: {}", if value.is_empty() { "(empty)" } else { PASSWORD_MASK });
    } else if !value.is_empty() && value != name {
        let _ = write!(out, " value=\"{}\"", clip(&value, 200));
    }
    for p in n["properties"].as_array().into_iter().flatten() {
        let pname = p["name"].as_str().unwrap_or("");
        let pv = &p["value"]["value"];
        let tag = match (pname, pv) {
            ("checked" | "pressed", Value::String(s)) if s == "true" => Some(pname.to_string()),
            ("checked" | "pressed", Value::String(s)) if s == "mixed" => Some(format!("{pname}=mixed")),
            ("selected" | "disabled" | "required" | "focused" | "readonly" | "modal", Value::Bool(true)) => Some(pname.to_string()),
            ("expanded", Value::Bool(b)) => Some(if *b { "expanded" } else { "collapsed" }.to_string()),
            ("level", v) if v.is_number() => Some(format!("level={v}")),
            _ => None,
        };
        if let Some(t) = tag {
            let _ = write!(out, " [{t}]");
        }
    }
    if let Some(id) = n["backendDOMNodeId"].as_i64() {
        let _ = write!(out, " [ref=e{id}]");
    }
    out.push('\n');
    // A password field's inner text is its (masked) value: left out.
    if password {
        return;
    }
    for c in children() {
        walk(c, by_id, passwords, depth + 1, nesting + 1, &format!("{name} {value}"), out);
    }
}

pub fn clip(s: &str, max: usize) -> String {
    let s = s.replace('\n', " ");
    if s.chars().count() <= max {
        return s;
    }
    let mut t: String = s.chars().take(max).collect();
    t.push('…');
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn deeply_nested_snapshots_are_bounded() {
        let nodes: Vec<_> = (0..5000).map(|i| json!({
            "nodeId": i.to_string(), "role": {"value": "generic"}, "childIds": [(i + 1).to_string()]
        })).collect();
        let text = render(&nodes, &HashSet::new());
        assert!(text.contains("truncated"));
        assert!(text.len() <= MAX_SNAPSHOT + 100);
    }
}
