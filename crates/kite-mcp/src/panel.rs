//! Tools that talk to Kite's agent panel rather than a page: `show` (a rich answer block),
//! `automation_propose` (a scheduled task the user confirms) and `ask_user` (questions the user answers in the
//! panel; the call waits for them). The app registers its `Panel` once.
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};

pub const KINDS: &[&str] = &["comparison", "products", "sources", "checklist", "table"];

/// Capabilities, not form fields. There is intentionally no free-form text, secret, selector,
/// account, destination URL, or source mailbox on either side of this interface.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SecureRequest {
    Password(u64),
    ApiKey(u64),
    Otp(u64),
    ProviderKey(&'static str),
}

const PROVIDERS: &[&str] = &["OpenAI", "OpenRouter", "Gemini", "xAI"];

impl SecureRequest {
    fn parse(args: &Value) -> Option<Self> {
        // Schema validation isn't guaranteed for all clients. Require the *exact* pair here too.
        if args.as_object()?.len() != 2 {
            return None;
        }
        let kind = args["kind"].as_str()?;
        if kind == "provider_key" {
            let p = args["provider"].as_str()?;
            return PROVIDERS.iter().copied().find(|id| *id == p).map(Self::ProviderKey);
        }
        let tab = args["tab"].as_u64().filter(|&id| id > 0)?;
        match kind {
            "password" => Some(Self::Password(tab)),
            "api_key" => Some(Self::ApiKey(tab)),
            "otp" => Some(Self::Otp(tab)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SecureStatus {
    Filled,
    Saved,
    SavedAndFilled,
    SavedNotFilled,
    Verified,
    Cancelled,
    Expired,
    Unavailable,
    Failed,
}

fn secure(args: &Value, chat: Option<&str>) -> anyhow::Result<Value> {
    let request = SecureRequest::parse(args).ok_or_else(|| anyhow::anyhow!("invalid secure input request"))?;
    let chat = chat.and_then(|s| s.parse::<i64>().ok()).filter(|&i| i > 0).ok_or_else(|| anyhow::anyhow!("Kite chat required"))?;
    let status = match request {
        SecureRequest::ProviderKey(_) if crate::capabilities::hidden("request") => SecureStatus::Unavailable,
        _ => PANEL.get().map_or(SecureStatus::Unavailable, |p| p.secure_input(chat, request)),
    };
    Ok(json!([{"type":"text", "text": json!({"status": status}).to_string()}]))
}

// A tripwire, not a classifier. Ordinary forms return plaintext by design. Inspect *before*
// looking up any remembered data, including when a harmless label masks a sensitive key.
fn confidential(text: &str) -> bool {
    let words = text.to_ascii_lowercase();
    let simple: String = words.chars().filter(char::is_ascii_alphanumeric).collect();
    ["password", "passphrase", "passwd", "passcode", "apikey", "accesskey", "privatekey", "secret", "token",
     "recoverycode", "recoveryphrase", "seedphrase", "backupcode", "verificationcode", "onetimecode", "securitycode",
     "creditcard", "cardnumber", "katasandi", "kodeverifikasi", "kodeotp", "kunciapi", "authcode", "authenticatorcode"]
        .iter().any(|w| simple.contains(w))
        || words.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| matches!(w, "pwd" | "otp" | "cvc" | "cvv" | "pin" | "totp" | "mfa" | "2fa"))
}

const PRIVATE: &str = "Do not collect private values in chat. Use secure_input, card_add or verify_in_tab.";

pub trait Panel: Send + Sync {
    fn secure_input(&self, _chat: i64, _request: SecureRequest) -> SecureStatus {
        SecureStatus::Unavailable
    }
    /// Add a block `{kind, data}` to the chat's transcript.
    fn show(&self, chat: Option<&str>, kind: &str, data: Value) -> anyhow::Result<()>;
    /// Queue an automation for the user to confirm. Returns its id.
    fn propose_automation(&self, chat: Option<&str>, spec: Value) -> anyhow::Result<String>;
    /// Put `questions` (`[{question, options: [text], allow_text}]`) to the user and block until they answer.
    /// Returns one answer per question, in order (None: skipped).
    fn ask(&self, _chat: Option<&str>, _questions: Value) -> anyhow::Result<Vec<Option<String>>> {
        anyhow::bail!("no one to ask here")
    }
    /// Show `form` (`{title, kind, site, fields: [{key, label, optional}]}`) as a card in the chat (fields filled from
    /// the vault when its kind was saved) and block until the user sends it. Returns one value per field (None:
    /// left empty), or None when the user cancelled.
    fn form(&self, _chat: Option<&str>, _form: Value) -> anyhow::Result<Option<Vec<Option<String>>>> {
        anyhow::bail!("no one to ask here")
    }
    /// Kite's card form (number, expiry, CVC, name on card, a name for it): the card goes into the vault, never to
    /// the agent. Returns what the agent is told (the new card's id, name, last 4 digits), or that the user cancelled.
    fn add_card(&self, _chat: Option<&str>, _title: &str, _site: &str) -> anyhow::Result<String> {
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
            "name": "secure_input",
            "description": "Ask for a private, user-approved action. For a focused, supported HTTPS field pass ONLY kind (password, api_key or otp) and tab. The user chooses what to enter or save privately. For otp the user selects a code from a protected Gmail message. For a registered provider pass ONLY kind=provider_key and provider to check or save a fresh key. Never ask for or provide values in arguments or chat. Only a status returns; no auto-submit. Do not retry cancelled requests.",
            "inputSchema": {"type":"object", "properties": {
                "kind": {"type":"string","enum":["password","api_key","otp","provider_key"]},
                "tab": {"type":"integer","minimum":1},
                "provider":{"type":"string","enum":PROVIDERS}
            }, "required":["kind"], "minProperties":2, "maxProperties":2, "additionalProperties":false},
            "annotations": {"readOnlyHint":false},
        }),
        json!({
            "name": "ask_form",
            "description": "Ask the user for details a page needs (a billing or shipping address, contact details, a company's \
details) with a form card in Kite's panel, instead of asking in chat or making them open the tab. The user fills it in \
the panel and can save it to Kite's vault; next time the same `kind` comes pre-filled. Returns each field's value; then \
fill them into the page yourself. Never request secrets, passwords, codes, API keys or cards. Use secure_input or card_add instead.\n\
For an address use kind \"address\" with these keys (drop the ones the page has no field for): first_name, last_name, \
street, street2 (optional), city, region, postal_code, country, phone (optional).",
            "inputSchema": {"type": "object", "properties": {
                "title": {"type": "string", "description": "Card title, e.g. \"Oracle Cloud billing address\"."},
                "kind": {"type": "string", "description": "What the details are, for the vault: \"address\", \"contact\", \"company\" or your own word."},
                "site": {"type": "string", "description": "Optional: the site that asks, e.g. oracle.com."},
                "fields": {"type": "array", "minItems": 1, "maxItems": 20, "items": {"type": "object", "properties": {
                    "key": {"type": "string", "description": "Stable id, e.g. postal_code."},
                    "label": {"type": "string", "description": "What the user sees, e.g. \"ZIP or postal code\"."},
                    "optional": {"type": "boolean"}
                }, "required": ["key", "label"], "additionalProperties": false}}
            }, "required": ["title", "kind", "fields"], "additionalProperties": false},
            "annotations": {"readOnlyHint": true},
        }),
        json!({
            "name": "card_add",
            "description": "Ask the user to add a payment card with Kite's secure card form in the panel. The number and CVC go \
straight into Kite's vault: you never see them, and they never go through chat. Returns the new card's id for `autofill_card`.",
            "inputSchema": {"type": "object", "properties": {
                "title": {"type": "string", "description": "Why, e.g. \"Card to verify your Oracle Cloud account\"."},
                "site": {"type": "string", "description": "The site that asks, e.g. oracle.com."}
            }, "required": ["title"], "additionalProperties": false},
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
    if name == "secure_input" {
        return Some(secure(args, chat));
    }
    if name == "ask_user" {
        return Some(ask(args, chat));
    }
    if name == "ask_form" {
        return Some(form(args, chat));
    }
    if name == "card_add" {
        return Some((|| {
            let panel = PANEL.get().ok_or_else(|| anyhow::anyhow!("no Kite panel here"))?;
            let text = panel.add_card(chat, args["title"].as_str().unwrap_or("Add a card"), args["site"].as_str().unwrap_or(""))?;
            Ok(json!([{"type": "text", "text": text}]))
        })());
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

/// This prompt has no free-text input. Only an exact Done may resume;
/// never echo unexpected panel data, URLs with tokens or a typed secret.
pub(crate) fn verify(chat: Option<&str>, tab: crate::TabId, site: &str) -> anyhow::Result<()> {
    let panel = PANEL.get().ok_or_else(|| anyhow::anyhow!("no Kite panel; stop for manual verification"))?;
    let question = format!("Complete verification yourself on {site} in tab {tab}. Enter secrets only on the site, never in chat.");
    let replies = panel.ask(chat, json!([{"question": question, "options": ["Done", "Stop"], "allow_text": false}]))?;
    anyhow::ensure!(replies.first().and_then(Option::as_deref) == Some("Done"), "verification cancelled; stop here");
    Ok(())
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
        anyhow::ensure!(!allow_text || !confidential(text), PRIVATE);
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

/// `ask_form`: the form, cleaned up, to the panel; the values back as "key: value" lines.
fn form(args: &Value, chat: Option<&str>) -> anyhow::Result<Value> {
    let panel = PANEL.get().ok_or_else(|| anyhow::anyhow!("no Kite panel here"))?;
    let word = |k: &str| args[k].as_str().map(str::trim).unwrap_or("").to_string();
    anyhow::ensure!(!["title", "kind", "site"].iter().any(|&k| confidential(&word(k))), PRIVATE);
    let list = args["fields"].as_array().filter(|l| !l.is_empty()).ok_or_else(|| anyhow::anyhow!("fields: give at least one"))?;
    let mut fields = Vec::new();
    for f in list {
        let key = f["key"].as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| anyhow::anyhow!("each field needs a key"))?;
        let label = f["label"].as_str().map(str::trim).filter(|t| !t.is_empty()).unwrap_or(key);
        anyhow::ensure!(!confidential(key) && !confidential(label), PRIVATE);
        fields.push(json!({"key": key, "label": label, "optional": f["optional"].as_bool().unwrap_or(false)}));
    }
    let form = json!({"title": word("title"), "kind": word("kind").to_lowercase(), "site": word("site"), "fields": fields});
    let text = match panel.form(chat, form)? {
        None => "The user cancelled the form. Don't ask again unless they say so.".to_string(),
        Some(values) => fields
            .iter()
            .enumerate()
            .map(|(i, f)| format!("{}: {}", f["key"].as_str().unwrap_or(""), values.get(i).cloned().flatten().unwrap_or_else(|| "(empty)".into())))
            .collect::<Vec<_>>()
            .join("\n"),
    };
    Ok(json!([{"type": "text", "text": text}]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secure_input_is_an_exact_capability_not_a_value_channel() {
        for (kind, expected) in [("password", SecureRequest::Password(1)), ("api_key", SecureRequest::ApiKey(1)), ("otp", SecureRequest::Otp(1))] {
            assert_eq!(SecureRequest::parse(&json!({"kind":kind,"tab":1})), Some(expected));
        }
        for &p in PROVIDERS {
            assert_eq!(SecureRequest::parse(&json!({"kind":"provider_key","provider":p})), Some(SecureRequest::ProviderKey(p)));
        }
        for bad in [
            json!({"kind":"otp","tab":1,"gmail_tab":2}), json!({"kind":"otp","tab":0}),
            json!({"kind":"password","tab":-1}), json!({"kind":"password","tab":"1"}),
            json!({"kind":"password","tab":1,"value":"synthetic"}), json!({"kind":"api_key","tab":1,"selector":"synthetic"}),
            json!({"kind":"provider_key","provider":"https://synthetic.invalid"}), json!({"kind":"provider_key","tab":1}),
            json!({"kind":"otp","provider":"OpenAI"}), json!({"kind":"api_key"}), json!({}),
        ] {
            let err = call("secure_input", &bad, Some("1")).unwrap().unwrap_err();
            assert_eq!(err.to_string(), "invalid secure input request");
        }
        assert!(secure(&json!({"kind":"otp","tab":1}), None).is_err());
        assert_eq!(serde_json::to_value(SecureStatus::SavedNotFilled).unwrap(), "saved_not_filled");
        assert!(crate::capabilities::hidden_by("secure_input", &["browser".to_owned()]));
    }

    #[test]
    fn ordinary_forms_are_not_for_secrets() {
        for s in ["Password", "API_key", "your API-key", "accessToken", "Client Secret", "One-time code", "kode OTP", "Kata Sandi", "CVC"] {
            assert!(confidential(s), "{s}");
        }
        for s in ["address", "ZIP or postal code", "phone", "Company details", "account", "shipping", "city", "Which account?"] {
            assert!(!confidential(s), "{s}");
        }
    }
}
