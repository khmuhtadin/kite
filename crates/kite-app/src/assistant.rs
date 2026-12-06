//! Settings › Assistant and Settings › Capabilities (contract.luau "Assistant and capabilities").
//! Assistant (`prefs.json` `assistant`): a name, the language and tone of answers and the user's own instructions,
//! which go into every agent's first prompt (`preamble`), plus the default agent and folder of new chats.
//! Capabilities (`prefs.json` `capabilities`): browser use, web requests, subagents and files outside the project,
//! on by default. Off, their Kite MCP tools are hidden (kite-mcp `capabilities`) and reads and writes outside
//! the chat's folder are refused without asking. Computer use, memory, awareness and notifications keep their own
//! switches (their pages); the Capabilities page shows them too.
use crate::{agent_runner, prefs};
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::NSString;
use serde_json::{json, Value as Json};
use std::path::PathBuf;

/// (code, name) of the languages answers can be in; "system" follows the Mac's first language.
pub const LANGUAGES: &[(&str, &str)] = &[
    ("id", "Indonesian"),
    ("en", "English"),
    ("ms", "Malay"),
    ("jv", "Javanese"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("de", "German"),
    ("pt", "Portuguese"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("zh", "Chinese"),
    ("ar", "Arabic"),
];
pub const TONES: &[&str] = &["balanced", "concise", "friendly", "formal"];
/// The capabilities this file keeps (the others are memory, computer use, awareness, notifications).
pub const CAPABILITIES: &[&str] = &["browser", "web", "subagents", "outside_files"];

#[derive(Debug, Clone, PartialEq)]
pub struct Assistant {
    pub name: String,
    pub language: String,
    pub tone: String,
    pub instructions: String,
    pub default_agent: String,
    pub default_folder: String,
}

impl Assistant {
    /// From `prefs.json` (missing or bad fields take their defaults).
    pub fn from_json(v: &Json) -> Assistant {
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let language = text("language");
        let tone = text("tone");
        Assistant {
            name: Some(text("name")).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Kite".into()),
            language: if LANGUAGES.iter().any(|l| l.0 == language) { language } else { "system".into() },
            tone: if TONES.contains(&tone.as_str()) { tone } else { "balanced".into() },
            instructions: text("instructions"),
            default_agent: text("default_agent"),
            default_folder: text("default_folder"),
        }
    }

    fn to_json(&self) -> Json {
        json!({
            "name": self.name, "language": self.language, "tone": self.tone, "instructions": self.instructions,
            "default_agent": self.default_agent, "default_folder": self.default_folder,
        })
    }

    /// What goes before every agent's first prompt. `system` is the Mac's language, by name.
    pub fn preamble(&self, system: &str) -> String {
        let language = LANGUAGES.iter().find(|l| l.0 == self.language).map_or(system, |l| l.1);
        let mut text = format!(
            "<kite_assistant>\nIn Kite you are called {}. Answer in {language} unless the user writes in another language; then answer in theirs.\n",
            self.name
        );
        match self.tone.as_str() {
            "concise" => text.push_str("Keep answers short and to the point.\n"),
            "friendly" => text.push_str("Be warm and conversational.\n"),
            "formal" => text.push_str("Be formal and precise.\n"),
            _ => {}
        }
        let instructions = self.instructions.trim();
        if !instructions.is_empty() {
            text.push_str(&format!("The user's instructions for every task:\n{instructions}\n"));
        }
        text.push_str("</kite_assistant>\n\n");
        text
    }
}

pub fn get() -> Assistant {
    Assistant::from_json(&prefs::get("assistant"))
}

/// The Mac's first preferred language, by name ("Indonesian"); its code when Kite has no name for it.
pub fn system_language() -> String {
    let first: Option<Retained<NSString>> = unsafe {
        let list: Retained<AnyObject> = msg_send![class!(NSLocale), preferredLanguages];
        msg_send![&*list, firstObject]
    };
    let tag = first.map(|s| s.to_string()).unwrap_or_else(|| "en".into());
    let code = tag.split(['-', '_']).next().unwrap_or("en").to_string();
    LANGUAGES.iter().find(|l| l.0 == code).map_or(code, |l| l.1.to_string())
}

/// For every agent's first prompt (chats, subagents, automations).
pub fn preamble() -> String {
    get().preamble(&system_language())
}

/// The agent new chats start with: the default loadout's, else the one picked here.
pub fn default_agent() -> String {
    if let Some(l) = crate::loadouts::default_loadout() {
        return l.agent;
    }
    Some(get().default_agent).filter(|a| !a.is_empty()).unwrap_or_else(|| "claude-code".into())
}

/// The folder new chats outside a project start in (the user's pick, else `~/Kite`).
pub fn default_folder() -> PathBuf {
    let picked = get().default_folder;
    let path = std::path::Path::new(&picked);
    if path.is_absolute() && path.is_dir() {
        return PathBuf::from(picked);
    }
    PathBuf::from(std::env::var("HOME").unwrap()).join("Kite")
}

/// A capability of `CAPABILITIES` (on unless turned off).
pub fn capability(name: &str) -> bool {
    prefs::get("capabilities")[name].as_bool().unwrap_or(true)
}

/// For kite-mcp: the capabilities that are off now, Kite's own and the ones with their own switch.
fn off() -> Vec<String> {
    let mut off: Vec<String> = CAPABILITIES.iter().filter(|c| !capability(c)).map(|c| c.to_string()).collect();
    if !crate::memory::enabled() {
        off.push("memory".into());
    }
    if prefs::get("computer_use") != json!(true) {
        off.push("computer".into());
    }
    off
}

/// Reads and writes outside the chat's folder while "Files outside projects" is off: refused, never asked.
pub fn refuses(category: kite_perm::Category) -> bool {
    matches!(category, kite_perm::Category::ReadOutside | kite_perm::Category::WriteOutside) && !capability("outside_files")
}

pub fn install() {
    kite_mcp::capabilities::set_source(off);
    publish();
}

fn publish() {
    let a = get();
    let mut v = a.to_json();
    v["system_language"] = json!(system_language());
    v["languages"] = Json::Array(LANGUAGES.iter().map(|(code, name)| json!({"code": code, "name": name})).collect());
    agent_runner::set_shared("kite.assistant", v);
    let caps: serde_json::Map<String, Json> = CAPABILITIES.iter().map(|c| (c.to_string(), json!(capability(c)))).collect();
    agent_runner::set_shared("kite.capabilities", Json::Object(caps));
}

/// `set_assistant` {field: value, ...}: the fields given change, cut to sane lengths.
fn set(changes: &Json) {
    let mut v = get().to_json();
    for (key, max) in [("name", 40), ("language", 10), ("tone", 10), ("instructions", 4000), ("default_agent", 80), ("default_folder", 1024)] {
        if let Some(text) = changes[key].as_str() {
            v[key] = json!(text.chars().take(max).collect::<String>());
        }
    }
    prefs::set("assistant", Assistant::from_json(&v).to_json());
    publish();
}

/// The folder picker for the default folder (main thread).
fn pick_folder() {
    use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
    let mtm = objc2::MainThreadMarker::new().unwrap();
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setCanCreateDirectories(true);
    panel.setMessage(Some(&NSString::from_str("Choose the folder new chats start in")));
    if panel.runModal() != NSModalResponseOK {
        return;
    }
    if let Some(path) = panel.URL().and_then(|u| u.path()) {
        set(&json!({"default_folder": path.to_string()}));
    }
}

pub const ACTIONS: &[&str] = &["set_assistant", "pick_assistant_folder", "set_capability"];

pub fn invoke(name: &str, arg: &Json) {
    match name {
        "set_assistant" => set(arg),
        "pick_assistant_folder" => pick_folder(),
        "set_capability" => {
            if let (Some(cap), Some(on)) = (arg["name"].as_str(), arg["on"].as_bool()) {
                if CAPABILITIES.contains(&cap) {
                    let mut caps = prefs::get("capabilities");
                    if !caps.is_object() {
                        caps = json!({});
                    }
                    caps[cap] = json!(on);
                    prefs::set("capabilities", caps);
                    publish();
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_bad_values() {
        let a = Assistant::from_json(&Json::Null);
        assert_eq!((a.name.as_str(), a.language.as_str(), a.tone.as_str()), ("Kite", "system", "balanced"));
        let a = Assistant::from_json(&json!({"name": "  ", "language": "xx", "tone": "angry"}));
        assert_eq!((a.name.as_str(), a.language.as_str(), a.tone.as_str()), ("Kite", "system", "balanced"));
        assert_eq!(Assistant::from_json(&a.to_json()), a);
    }

    #[test]
    fn preamble_says_name_language_tone_and_instructions() {
        let a = Assistant::from_json(&json!({"name": "Rara", "tone": "concise", "instructions": "  Prices in rupiah.  "}));
        let p = a.preamble("Indonesian");
        assert!(p.contains("called Rara"));
        assert!(p.contains("Answer in Indonesian"), "system language by default");
        assert!(p.contains("short and to the point"));
        assert!(p.contains("every task:\nPrices in rupiah.\n"));
        let p = Assistant::from_json(&json!({"language": "en"})).preamble("Indonesian");
        assert!(p.contains("Answer in English"));
        assert!(!p.contains("instructions"));
    }
}
