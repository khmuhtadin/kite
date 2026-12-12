//! Loadouts (contract.luau "Loadouts"): named presets of an agent, a model and a reasoning effort, picked from the
//! composer's model pill (⌥1..⌥9) and edited in Settings › Models. Saved in prefs.json `loadouts`; until the user
//! saves a list, a few are made from the agents Kite found. A loadout can carry instructions (added before the
//! agent's first prompt while a chat runs on it) and one can be the default (new chats start on it).
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Loadout {
    pub name: String,
    /// AgentInfo.id ("claude-code", "codex", "acp:<name>", "openai:<provider>").
    pub agent: String,
    /// None: the agent's default model.
    #[serde(default)]
    pub model: Option<String>,
    /// One of the agent's efforts (`kite.agents[].efforts`, e.g. "high", Antigravity's "xhigh"); None: the agent's
    /// default.
    #[serde(default)]
    pub effort: Option<String>,
    /// Put before the agent's first prompt while a chat runs on this loadout; "" none.
    #[serde(default)]
    pub instructions: String,
    /// New chats start on it (at most one).
    #[serde(default)]
    pub default: bool,
}

/// The saved list, cleaned: no empty names or agents, no empty models or efforts. None: nothing saved yet.
pub fn from_json(v: &Json) -> Option<Vec<Loadout>> {
    let list = v.as_array()?;
    Some(
        list.iter()
            .filter_map(|l| serde_json::from_value::<Loadout>(l.clone()).ok())
            .filter(|l| !l.name.trim().is_empty() && !l.agent.is_empty())
            .map(|mut l| {
                l.name = l.name.trim().to_string();
                l.model = l.model.filter(|m| !m.trim().is_empty());
                l.effort = l.effort.filter(|e| !e.trim().is_empty());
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

/// What the user starts with: Claude Code's Opus, Sonnet and Fable, Codex's and Antigravity's default model.
pub fn defaults(agents: &[String]) -> Vec<Loadout> {
    let l = |name: &str, agent: &str, model: Option<&str>, effort: Option<&str>| Loadout {
        name: name.into(),
        agent: agent.into(),
        model: model.map(String::from),
        effort: effort.map(String::from),
        ..Default::default()
    };
    let mut out = Vec::new();
    if agents.iter().any(|a| a == "claude-code") {
        out.push(l("Opus", "claude-code", Some("claude-opus-5-5"), Some("high")));
        out.push(l("Sonnet", "claude-code", Some("claude-sonnet-5-5"), Some("medium")));
        out.push(l("Fable", "claude-code", Some("claude-fable-5-2"), Some("high")));
    }
    if agents.iter().any(|a| a == "codex") {
        out.push(l("Codex", "codex", None, Some("high")));
    }
    if agents.iter().any(|a| a == "acp:agy") {
        out.push(l("Antigravity", "acp:agy", None, None));
    }
    out
}

/// The saved list. None: nothing saved yet. Claude Code aliases saved before Kite used full ids (`opus`) become
/// the full id (`claude-opus-5-5`), and the list is saved again (once: then there are none left).
fn saved() -> Option<Vec<Loadout>> {
    let mut list = from_json(&crate::prefs::get("loadouts"))?;
    if full_ids(&mut list) {
        crate::prefs::set("loadouts", json!(list));
    }
    Some(list)
}

/// `opus` / `sonnet` / `haiku` / `fable` in Claude Code loadouts to the full id of kite-agents' `CLAUDE_MODELS`.
/// True: something changed.
fn full_ids(list: &mut [Loadout]) -> bool {
    let mut changed = false;
    for l in list.iter_mut().filter(|l| l.agent == "claude-code") {
        let Some(alias @ ("opus" | "sonnet" | "haiku" | "fable")) = l.model.as_deref() else { continue };
        if let Some((id, _)) = kite_agents::CLAUDE_MODELS.iter().find(|(id, _)| id.starts_with(&format!("claude-{alias}-"))) {
            l.model = Some(id.to_string());
            changed = true;
        }
    }
    changed
}

/// The saved list, else the defaults for `agents`.
pub fn load(agents: &[String]) -> Vec<Loadout> {
    saved().unwrap_or_else(|| defaults(agents))
}

/// The loadout new chats start on.
pub fn default_loadout() -> Option<Loadout> {
    saved()?.into_iter().find(|l| l.default)
}

/// The instructions of the loadout a chat runs on (its agent, model and effort), for the agent's first prompt.
pub fn instructions_for(agent: &str, model: Option<&str>, effort: Option<&str>) -> String {
    let list = saved().unwrap_or_default();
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
            {"name": "Codex", "agent": "codex", "model": "", "effort": ""},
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
        assert_eq!(names, ["Opus", "Sonnet", "Fable", "Codex"]);
        assert_eq!(d[0].model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(d[2].model.as_deref(), Some("claude-fable-5-2"));
        assert!(defaults(&["acp:kimi".into()]).is_empty());
        let agy = defaults(&["acp:agy".into()]);
        assert_eq!(agy, [Loadout { name: "Antigravity".into(), agent: "acp:agy".into(), ..Default::default() }]);
    }

    #[test]
    fn any_agent_effort_is_kept() {
        let list = from_json(&json!([{"name": "Agy", "agent": "acp:agy", "effort": "xhigh"}])).unwrap();
        assert_eq!(list[0].effort.as_deref(), Some("xhigh"));
    }

    #[test]
    fn migration_only_rewrites_exact_claude_aliases() {
        let mut list = from_json(&json!([
            {"name":"Partial","agent":"claude-code","model":"opus-5","effort":"  "},
            {"name":"Fable","agent":"claude-code","model":"fable"},
            {"name":"Sonnet","agent":"claude-code","model":"sonnet"},
        ])).unwrap();
        assert!(full_ids(&mut list));
        assert_eq!(list[0].model.as_deref(), Some("opus-5"));
        assert_eq!(list[0].effort, None);
        assert_eq!(list[1].model.as_deref(), Some("claude-fable-5-2"));
        assert_eq!(list[2].model.as_deref(), Some("claude-sonnet-5-5"));
        assert!(!full_ids(&mut list));
    }

    #[test]
    fn claude_aliases_become_full_ids_and_instructions_still_match() {
        let saved = json!([
            {"name": "Opus", "agent": "claude-code", "model": "opus", "effort": "high", "instructions": "Be brief."},
            {"name": "Haiku", "agent": "claude-code", "model": "haiku"},
            {"name": "Fable", "agent": "claude-code", "model": "claude-fable-5-2"},
            {"name": "Codex", "agent": "codex", "model": "opus"},
        ]);
        let mut list = from_json(&saved).unwrap();
        assert!(full_ids(&mut list));
        let models: Vec<Option<&str>> = list.iter().map(|l| l.model.as_deref()).collect();
        assert_eq!(models, [Some("claude-opus-5-5"), Some("claude-haiku-5-5"), Some("claude-fable-5-2"), Some("opus")]);
        assert!(!full_ids(&mut list), "once: nothing left to rewrite");
        assert_eq!(instructions_in(&list, "claude-code", Some("claude-opus-5-5"), Some("high")), "Instructions for this model (Opus):\nBe brief.\n");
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
