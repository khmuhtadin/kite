//! Loadouts (contract.luau "Loadouts"): named presets of an agent, a model and a reasoning effort, picked from the
//! composer's model pill (⌥1..⌥9) and edited in Settings › Models. Saved in prefs.json `loadouts`; until the user
//! saves a list, a few are made from the agents Kite found. A loadout can carry instructions (added before the
//! agent's first prompt while a chat runs on it) and one can be the default (new chats start on it).
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};

pub const EFFORTS: [&str; 4] = ["low", "medium", "high", "max"];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Loadout {
    pub name: String,
    /// AgentInfo.id ("claude-code", "codex", "acp:<name>", "openai:<provider>").
    pub agent: String,
    /// None: the agent's default model.
    #[serde(default)]
    pub model: Option<String>,
    /// "low" | "medium" | "high" | "max"; None: the agent's default.
    #[serde(default)]
    pub effort: Option<String>,
    /// Put before the agent's first prompt while a chat runs on this loadout; "" none.
    #[serde(default)]
    pub instructions: String,
    /// New chats start on it (at most one).
    #[serde(default)]
    pub default: bool,
}

/// The saved list, cleaned: no empty names or agents, unknown efforts dropped. None: nothing saved yet.
pub fn from_json(v: &Json) -> Option<Vec<Loadout>> {
    let list = v.as_array()?;
    Some(
        list.iter()
            .filter_map(|l| serde_json::from_value::<Loadout>(l.clone()).ok())
            .filter(|l| !l.name.trim().is_empty() && !l.agent.is_empty())
            .map(|mut l| {
                l.name = l.name.trim().to_string();
                l.model = l.model.filter(|m| !m.is_empty());
                l.effort = l.effort.filter(|e| EFFORTS.contains(&e.as_str()));
                l.instructions = l.instructions.trim().chars().take(2000).collect();
                l
            })
            .scan(false, |seen, mut l| {
                l.default = l.default && !*seen;
                *seen |= l.default;
                Some(l)
            })
            .collect(),
    )
}

/// What the user starts with: Claude Code's Opus and Sonnet, Codex's default model.
pub fn defaults(agents: &[String]) -> Vec<Loadout> {
    let l = |name: &str, agent: &str, model: Option<&str>, effort: &str| Loadout {
        name: name.into(),
        agent: agent.into(),
        model: model.map(String::from),
        effort: Some(effort.into()),
        ..Default::default()
    };
    let mut out = Vec::new();
    if agents.iter().any(|a| a == "claude-code") {
        out.push(l("Opus", "claude-code", Some("opus"), "high"));
        out.push(l("Sonnet", "claude-code", Some("sonnet"), "medium"));
    }
    if agents.iter().any(|a| a == "codex") {
        out.push(l("Codex", "codex", None, "high"));
    }
    out
}

/// The saved list, else the defaults for `agents`.
pub fn load(agents: &[String]) -> Vec<Loadout> {
    from_json(&crate::prefs::get("loadouts")).unwrap_or_else(|| defaults(agents))
}

/// The loadout new chats start on.
pub fn default_loadout() -> Option<Loadout> {
    from_json(&crate::prefs::get("loadouts"))?.into_iter().find(|l| l.default)
}

/// The instructions of the loadout a chat runs on (its agent, model and effort), for the agent's first prompt.
pub fn instructions_for(agent: &str, model: Option<&str>, effort: Option<&str>) -> String {
    let list = from_json(&crate::prefs::get("loadouts")).unwrap_or_default();
    instructions_in(&list, agent, model, effort)
}

fn instructions_in(list: &[Loadout], agent: &str, model: Option<&str>, effort: Option<&str>) -> String {
    let Some(l) = list.iter().find(|l| l.agent == agent && l.model.as_deref() == model && l.effort.as_deref() == effort) else {
        return String::new();
    };
    if l.instructions.is_empty() {
        return String::new();
    }
    format!("Instructions for this model ({}):\n{}\n", l.name, l.instructions)
}

/// `save_loadouts`: the whole list, in order (create, edit, reorder and delete all send it).
pub fn save(v: &Json) {
    let list = from_json(v).unwrap_or_default();
    crate::prefs::set("loadouts", json!(list));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_list_round_trips_and_is_cleaned() {
        let saved = json!([
            {"name": " Opus ", "agent": "claude-code", "model": "opus", "effort": "max"},
            {"name": "Codex", "agent": "codex", "model": "", "effort": "huge"},
            {"name": "", "agent": "codex"},
            {"agent": "codex"},
        ]);
        let list = from_json(&saved).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0], Loadout { name: "Opus".into(), agent: "claude-code".into(), model: Some("opus".into()), effort: Some("max".into()), ..Default::default() });
        assert_eq!(list[1].model, None);
        assert_eq!(list[1].effort, None);
        // What `save` writes reads back the same.
        assert_eq!(from_json(&json!(list)).unwrap(), list);
    }

    #[test]
    fn nothing_saved_means_defaults_and_an_empty_list_stays_empty() {
        assert_eq!(from_json(&Json::Null), None);
        assert_eq!(from_json(&json!([])), Some(Vec::new()));
        let d = defaults(&["codex".into(), "claude-code".into()]);
        let names: Vec<&str> = d.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Opus", "Sonnet", "Codex"]);
        assert!(defaults(&["acp:kimi".into()]).is_empty());
    }

    #[test]
    fn one_default_and_instructions_for_the_matching_loadout() {
        let saved = json!([
            {"name": "Opus", "agent": "claude-code", "model": "opus", "effort": "high", "default": true, "instructions": "  British English.  "},
            {"name": "Sonnet", "agent": "claude-code", "model": "sonnet", "default": true},
        ]);
        let list = from_json(&saved).unwrap();
        assert!(list[0].default);
        assert!(!list[1].default);
        assert_eq!(list[0].instructions, "British English.");
        assert_eq!(instructions_in(&list, "claude-code", Some("opus"), Some("high")), "Instructions for this model (Opus):\nBritish English.\n");
        assert_eq!(instructions_in(&list, "claude-code", Some("opus"), None), "");
        assert_eq!(instructions_in(&list, "claude-code", Some("sonnet"), None), "");
    }
}
