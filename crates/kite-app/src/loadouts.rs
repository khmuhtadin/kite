//! Loadouts (contract.luau "Loadouts"): named presets of an agent, a model and a reasoning effort, picked from the
//! composer's model pill (⌥1..⌥9) and edited in Settings › Models. Saved in prefs.json `loadouts`; until the user
//! saves a list, a few are made from the agents Kite found.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};

pub const EFFORTS: [&str; 4] = ["low", "medium", "high", "max"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
                l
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
        assert_eq!(list[0], Loadout { name: "Opus".into(), agent: "claude-code".into(), model: Some("opus".into()), effort: Some("max".into()) });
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
}
