//! Tools that talk to Kite's agent panel rather than a page: `show` (a rich answer block),
//! `automation_propose` (a scheduled task the user confirms) and `ask_user` (questions the user answers in the
//! panel; the call waits for them). The app registers its `Panel` once.
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};

pub const KINDS: &[&str] = &["comparison", "products", "sources", "checklist", "table"];

pub trait Panel: Send + Sync {
    /// Add a block `{kind, data}` to the chat's transcript.
    fn show(&self, chat: Option<&str>, kind: &str, data: Value) -> anyhow::Result<()>;
    /// Queue an automation for the user to confirm. Returns its id.
    fn propose_automation(&self, chat: Option<&str>, spec: Value) -> anyhow::Result<String>;
    /// Put `questions` (`[{question, options: [text], allow_text}]`) to the user and block until they answer.
    /// Returns one answer per question, in order (None: skipped).
    fn ask(&self, _chat: Option<&str>, _questions: Value) -> anyhow::Result<Vec<Option<String>>> {
        anyhow::bail!("no one to ask here")
    }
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
        json!({
            "name": "ask_user",
            "description": "Ask the user one or more questions in Kite's panel and wait for the answers. Use it when you \
cannot go on without a decision (which item, which account, which of two readings). Give 2-4 short options when you can; \
the user may also type their own answer. Several questions are shown one at a time. A skipped question comes back as \
\"(skipped)\": then decide yourself.",
            "inputSchema": {"type": "object", "properties": {
                "questions": {"type": "array", "minItems": 1, "maxItems": 5, "items": {"type": "object", "properties": {
                    "question": str,
                    "options": {"type": "array", "items": str, "maxItems": 6},
                    "allow_text": {"type": "boolean", "description": "Let the user type a different answer (default true)."}
                }, "required": ["question"], "additionalProperties": false}}
            }, "required": ["questions"], "additionalProperties": false},
            "annotations": {"readOnlyHint": true},
        }),
    ]
}

/// A panel tool's MCP content, or None when `name` is not one.
pub fn call(name: &str, args: &Value, chat: Option<&str>) -> Option<anyhow::Result<Value>> {
    if name == "ask_user" {
        return Some(ask(args, chat));
    }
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

/// `ask_user`: the questions, cleaned up, to the panel; the answers back as "Q: … / A: …" lines.
fn ask(args: &Value, chat: Option<&str>) -> anyhow::Result<Value> {
    let panel = PANEL.get().ok_or_else(|| anyhow::anyhow!("no Kite panel here"))?;
    let list = args["questions"].as_array().filter(|l| !l.is_empty()).ok_or_else(|| anyhow::anyhow!("questions: give at least one"))?;
    let mut questions = Vec::new();
    for q in list {
        let text = q["question"].as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| anyhow::anyhow!("each question needs a question"))?;
        let options: Vec<&str> = q["options"].as_array().map(|o| o.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        let allow_text = q["allow_text"].as_bool().unwrap_or(true) || options.is_empty();
        questions.push(json!({"question": text, "options": options, "allow_text": allow_text}));
    }
    let answers = panel.ask(chat, Value::Array(questions.clone()))?;
    let text = questions
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let a = answers.get(i).cloned().flatten().unwrap_or_else(|| "(skipped)".into());
            format!("Q: {}\nA: {a}", q["question"].as_str().unwrap_or(""))
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    Ok(json!([{"type": "text", "text": text}]))
}
