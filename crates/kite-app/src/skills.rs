//! Skills management: the built-in site skills (Gmail, GitHub, Amazon, ...; shipped like kite-browser),
//! and the skills folder in Settings. `~/Kite/skills/<name>` is enabled (Claude loads it as a plugin, the
//! others get `library::skills_index`); disabling moves the folder to `~/Kite/skills-disabled/<name>`.
use crate::{agent_runner, library};
use serde_json::{json, Value as Json};
use std::path::PathBuf;

const SITE_SKILLS: &[(&str, &str)] = &[
    ("site-airtable", include_str!("../skills/site-airtable/SKILL.md")),
    ("site-amazon", include_str!("../skills/site-amazon/SKILL.md")),
    ("site-asana", include_str!("../skills/site-asana/SKILL.md")),
    ("site-booking", include_str!("../skills/site-booking/SKILL.md")),
    ("site-clickup", include_str!("../skills/site-clickup/SKILL.md")),
    ("site-confluence", include_str!("../skills/site-confluence/SKILL.md")),
    ("site-coupang", include_str!("../skills/site-coupang/SKILL.md")),
    ("site-discord", include_str!("../skills/site-discord/SKILL.md")),
    ("site-github", include_str!("../skills/site-github/SKILL.md")),
    ("site-gmail", include_str!("../skills/site-gmail/SKILL.md")),
    ("site-google-calendar", include_str!("../skills/site-google-calendar/SKILL.md")),
    ("site-google-docs", include_str!("../skills/site-google-docs/SKILL.md")),
    ("site-google-drive", include_str!("../skills/site-google-drive/SKILL.md")),
    ("site-google-forms", include_str!("../skills/site-google-forms/SKILL.md")),
    ("site-google-sheets", include_str!("../skills/site-google-sheets/SKILL.md")),
    ("site-google-slides", include_str!("../skills/site-google-slides/SKILL.md")),
    ("site-jira", include_str!("../skills/site-jira/SKILL.md")),
    ("site-linear", include_str!("../skills/site-linear/SKILL.md")),
    ("site-linkedin", include_str!("../skills/site-linkedin/SKILL.md")),
    ("site-notion", include_str!("../skills/site-notion/SKILL.md")),
    ("site-outlook", include_str!("../skills/site-outlook/SKILL.md")),
    ("site-shopee", include_str!("../skills/site-shopee/SKILL.md")),
    ("site-slack", include_str!("../skills/site-slack/SKILL.md")),
    ("site-tokopedia", include_str!("../skills/site-tokopedia/SKILL.md")),
    ("site-trello", include_str!("../skills/site-trello/SKILL.md")),
    ("site-x", include_str!("../skills/site-x/SKILL.md")),
    ("site-youtube", include_str!("../skills/site-youtube/SKILL.md")),
];

fn enabled_dir() -> PathBuf {
    library::plugin_dir().join("skills")
}

fn disabled_dir() -> PathBuf {
    library::plugin_dir().join("skills-disabled")
}

/// Write the site skills (each launch: they ship with Kite), except the ones the user disabled.
pub fn install() {
    for (name, text) in SITE_SKILLS {
        if disabled_dir().join(name).exists() {
            continue;
        }
        let dir = enabled_dir().join(name);
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join("SKILL.md"), text)) {
            eprintln!("kite: skills: {e}");
        }
    }
}

/// `description:` from a SKILL.md's front matter.
fn description(text: &str) -> String {
    let front = text.strip_prefix("---\n").and_then(|t| t.split("\n---").next()).unwrap_or("");
    front.lines().find_map(|l| l.strip_prefix("description:")).unwrap_or("").trim().to_string()
}

/// `kite.skills`: { name, description, enabled, builtin }, enabled first, by name.
pub fn publish() {
    let mut list: Vec<(bool, String, String)> = Vec::new();
    for (enabled, dir) in [(true, enabled_dir()), (false, disabled_dir())] {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(text) = std::fs::read_to_string(e.path().join("SKILL.md")) else { continue };
            list.push((!enabled, e.file_name().to_string_lossy().into_owned(), description(&text)));
        }
    }
    list.sort();
    let builtin = |n: &str| n == "kite-browser" || SITE_SKILLS.iter().any(|s| s.0 == n);
    let list: Vec<Json> = list
        .into_iter()
        .map(|(off, name, desc)| json!({"name": name, "description": desc, "enabled": !off, "builtin": builtin(&name)}))
        .collect();
    agent_runner::set_shared("kite.skills", Json::Array(list));
}

/// `set_skill_enabled` { name, enabled }: move the folder between skills/ and skills-disabled/.
pub fn set_enabled(name: &str, enabled: bool) {
    if name.is_empty() || name.contains('/') || name.starts_with('.') {
        return;
    }
    let (from, to) = if enabled { (disabled_dir(), enabled_dir()) } else { (enabled_dir(), disabled_dir()) };
    if let Err(e) = move_skill(&from.join(name), &to.join(name)) {
        eprintln!("kite: skill {name}: {e}");
    }
    publish();
}

fn move_skill(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    if !from.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(to.parent().unwrap())?;
    std::fs::rename(from, to)
}

/// `skills_reveal`: ~/Kite/skills in Finder.
pub fn reveal() {
    let _ = std::fs::create_dir_all(enabled_dir());
    let _ = std::process::Command::new("open").arg(enabled_dir()).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_the_current_skill_state_keeps_its_files() {
        let root = std::env::temp_dir().join(format!("kite-skill-state-{}", std::process::id()));
        let enabled = root.join("skills/mine");
        let disabled = root.join("skills-disabled/mine");
        std::fs::create_dir_all(&enabled).unwrap();
        std::fs::write(enabled.join("SKILL.md"), "my skill").unwrap();
        assert!(move_skill(&disabled, &enabled).is_ok());
        assert_eq!(std::fs::read_to_string(enabled.join("SKILL.md")).unwrap(), "my skill");
        move_skill(&enabled, &disabled).unwrap();
        assert!(move_skill(&enabled, &disabled).is_ok());
        assert_eq!(std::fs::read_to_string(disabled.join("SKILL.md")).unwrap(), "my skill");
        std::fs::remove_dir_all(root).unwrap();
    }
}
