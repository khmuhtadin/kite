//! Tools that talk to Kite's agent panel rather than a page: `show` (a rich answer block) and
//! `automation_propose` (a scheduled task the user confirms). The app registers its `Panel` once.
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};

pub const KINDS: &[&str] = &["comparison", "products", "sources", "checklist", "table"];

pub trait Panel: Send + Sync {
    /// Add a block `{kind, data}` to the chat's transcript.
    fn show(&self, chat: Option<&str>, kind: &str, data: Value) -> anyhow::Result<()>;
    /// Queue an automation for the user to confirm. Returns its id.
    fn propose_automation(&self, chat: Option<&str>, spec: Value) -> anyhow::Result<String>;
}

static PANEL: OnceLock<Arc<dyn Panel>> = OnceLock::new();

pub fn set_panel(p: Arc<dyn Panel>) {
    let _ = PANEL.set(p);
}

pub fn list() -> Vec<Value> {
    let str = json!({"type": "string"});
    vec![
        json!({
            "name": "show",
            "description": "Show a structured block in the user's Kite panel instead of a long markdown answer. kinds and their data:\n\
- comparison: {title?, columns: [name], rows: [{label, values: [text]}]} (options side by side)\n\
- products: {items: [{title, url, price?, image?, rating?, note?}]}\n\
- sources: {items: [{title, url, snippet?}]}\n\
- checklist: {title?, items: [{text, done?}]}\n\
- table: {columns: [name], rows: [[cell]]}\n\
Keep a short text answer too; the block is shown right where you call this.",
            "inputSchema": {"type": "object", "properties": {
                "kind": {"type": "string", "enum": KINDS},
                "data": {"type": "object"}
            }, "required": ["kind", "data"], "additionalProperties": false},
            "annotations": {"readOnlyHint": true},
        }),
        json!({
            "name": "automation_propose",
            "description": "Propose a scheduled task (Kite automation) when the user asks for something recurring. Nothing runs until the user confirms it in Kite. schedule: \"every 30 min\", \"every 2 hours\", \"daily 08:00\", \"weekdays 09:30\", \"mon 10:00\", or 5-field cron \"0 8 * * 1-5\".",
            "inputSchema": {"type": "object", "properties": {
                "name": str,
                "prompt": {"type": "string", "description": "What the agent does each run, self-contained."},
                "schedule": str,
                "agent": {"type": "string", "description": "Optional agent id (default: this chat's agent)."},
                "trigger": {"type": "object", "description": "Optional: run only when something happens, checked on the schedule. {kind: \"page_change\", url, selector?, login?} runs when the page's text (or the selector's) changes; login: true reads it with the user's session. {kind: \"check\", prompt} asks a cheap model a yes/no question and runs when the answer turns to yes."}
            }, "required": ["name", "prompt", "schedule"], "additionalProperties": false},
            "annotations": {"readOnlyHint": false},
        }),
    ]
}

/// A panel tool's MCP content, or None when `name` is not one.
pub fn call(name: &str, args: &Value, chat: Option<&str>) -> Option<anyhow::Result<Value>> {
    if name != "show" && name != "automation_propose" {
        return None;
    }
    Some((|| {
        let panel = PANEL.get().ok_or_else(|| anyhow::anyhow!("no Kite panel here"))?;
        let text = if name == "show" {
            let kind = args["kind"].as_str().unwrap_or("");
            if !KINDS.contains(&kind) {
                anyhow::bail!("kind must be one of {}", KINDS.join(", "));
            }
            panel.show(chat, kind, args["data"].clone())?;
            "Shown to the user.".to_string()
        } else {
            let id = panel.propose_automation(chat, args.clone())?;
            format!("Proposed as automation {id}. The user confirms it in Kite; tell them it is waiting for their OK.")
        };
        Ok(json!([{"type": "text", "text": text}]))
    })())
}
