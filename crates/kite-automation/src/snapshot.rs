//! Accessibility.getFullAXTree -> compact indented text with refs.
use serde_json::Value;
use std::collections::HashMap;
use std::fmt::Write;

pub const MAX_SNAPSHOT: usize = 40_000;

/// Roles that only wrap other content. Their children are printed in their place.
const TRANSPARENT: &[&str] = &[
    "generic", "none", "presentation", "paragraph", "InlineTextBox", "LineBreak", "LayoutTable",
    "LayoutTableRow", "LayoutTableCell", "Div", "Pre", "Section", "Abbr", "Ruby", "Mark",
    "emphasis", "strong", "subscript", "superscript", "code", "time", "DescriptionListDetail",
    "DescriptionListTerm", "group", "Unknown", "LabelText", "MenuListPopup",
];

/// Render the AX tree. Refs are `e<backendDOMNodeId>`, so they stay valid
/// for as long as the DOM node lives, across snapshots.
pub fn render(nodes: &[Value]) -> String {
    let by_id: HashMap<&str, &Value> = nodes.iter().filter_map(|n| Some((n["nodeId"].as_str()?, n))).collect();
    let mut out = String::new();
    if let Some(root) = nodes.first() {
        walk(root, &by_id, 0, "", &mut out);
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

fn walk(n: &Value, by_id: &HashMap<&str, &Value>, depth: usize, parent_name: &str, out: &mut String) {
    let role = n["role"]["value"].as_str().unwrap_or("");
    let name = n["name"]["value"].as_str().unwrap_or("").trim();
    let ignored = n["ignored"].as_bool().unwrap_or(false);

    let children = || {
        n["childIds"].as_array().into_iter().flatten().filter_map(|id| by_id.get(id.as_str()?).copied())
    };

    if role == "StaticText" {
        if !name.is_empty() && name != parent_name && !parent_name.contains(name) {
            let _ = writeln!(out, "{}text \"{}\"", "  ".repeat(depth), clip(name, 200));
        }
        return;
    }
    if ignored || (TRANSPARENT.contains(&role) && name.is_empty()) || role.is_empty() {
        for c in children() {
            walk(c, by_id, depth, parent_name, out);
        }
        return;
    }

    let role = if role == "RootWebArea" { "page" } else { role };
    let indent = "  ".repeat(depth);
    let _ = write!(out, "{indent}{role}");
    if !name.is_empty() {
        let _ = write!(out, " \"{}\"", clip(name, 200));
    }
    let value = match &n["value"]["value"] {
        Value::String(s) => s.clone(),
        Value::Number(x) => x.to_string(),
        _ => String::new(),
    };
    if !value.is_empty() && value != name {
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
    for c in children() {
        walk(c, by_id, depth + 1, &format!("{name} {value}"), out);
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
