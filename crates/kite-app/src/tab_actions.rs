//! The actions for spaces, pins, folders, the archive, split view, peek, the
//! ⌃Tab switcher and tidy_tabs (ui/host/contract.luau). The tab model
//! (tab_model.rs) decides; tabs.rs shows.
use crate::{agent_runner, main_thread, tabs};
use serde_json::{json, Value as Json};
use zgx_script::ScriptHost;

pub const ACTIONS: &[&str] = &[
    "new_space",
    "edit_space",
    "delete_space",
    "switch_space",
    "space_step",
    "space_index",
    "move_to_space",
    "pin_tab",
    "new_folder",
    "edit_folder",
    "delete_folder",
    "move_to_folder",
    "move_tab",
    "move_folder",
    "restore_archived",
    "clear_archive",
    "set_archive_hours",
    "split_tabs",
    "close_split",
    "unsplit_tab",
    "move_split",
    "split_beside",
    "split_preview",
    "open_bookmark",
    "hold_pages",
    "split_new_tab",
    "set_divider",
    "open_peek",
    "close_peek",
    "peek_to_tab",
    "switch_tab",
    "switch_tab_back",
    "switcher_pick",
    "switcher_cancel",
    "tidy_tabs",
];

pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| {
            let arg: Json = serde_json::from_str(&arg.to_json()).unwrap_or(Json::Null);
            invoke(name, &arg);
        });
    }
}

pub fn invoke(name: &str, a: &Json) {
    let s = |v: &Json| v.as_str().map(String::from);
    let id = |v: &Json| v.as_u64();
    if name == "tidy_tabs" {
        return tidy();
    }
    tabs::with(|t| {
        match name {
            "new_space" => {
                // The first "Space N" no space has.
                let free = || (1..).map(|n| format!("Space {n}")).find(|name| !t.model.spaces.iter().any(|s| s.name == *name)).unwrap();
                let name = s(&a["name"]).unwrap_or_else(free);
                let space = t.model.new_space(&name, a["icon"].as_str().unwrap_or("circle"), a["color"].as_str().unwrap_or("gray"));
                t.switch_space(space);
            }
            "edit_space" => {
                if let Some(space) = id(&a["id"]) {
                    t.model.edit_space(space, a["name"].as_str(), a["icon"].as_str(), a["color"].as_str());
                }
            }
            "delete_space" => {
                if let Some(space) = id(a) {
                    t.delete_space(space);
                }
            }
            // A bookmark's row was clicked: its tab, opened in the space's profile if it has none yet.
            "open_bookmark" => {
                let (Some(bookmark), Some(url)) = (a["id"].as_i64(), a["url"].as_str()) else { return };
                match t.model.bookmark_tab(bookmark) {
                    Some(tab) => t.select(tab),
                    None => {
                        let tab = tabs::next_id();
                        crate::profiles::set_tab(tab, &crate::profiles::of_space(t.model.space));
                        t.open(tab, &tabs::fix_url(url));
                        t.model.set_bookmark(tab, bookmark);
                        t.changed();
                    }
                }
            }
            "switch_space" => {
                if let Some(space) = id(a) {
                    t.switch_space(space);
                }
            }
            // A swipe on the sidebar: arg 1 (next) or -1 (previous).
            "space_step" => {
                let space = t.model.space_by_step(a.as_i64().unwrap_or(1));
                t.switch_space(space);
            }
            // ⌃1–9: arg 1..=9.
            "space_index" => {
                let space = id(a).and_then(|n| t.model.spaces.get((n as usize).wrapping_sub(1))).map(|s| s.id);
                if let Some(space) = space {
                    t.switch_space(space);
                }
            }
            "move_to_space" => {
                if let (Some(tab), Some(space)) = (id(&a["tab"]), id(&a["space"])) {
                    t.model.move_to_space(tab, space);
                    // The active tab moved away: show the next one here.
                    if t.active_id() == Some(tab) {
                        t.switch_space(space);
                    }
                }
            }
            "pin_tab" => {
                let tab = id(&a["id"]).or(t.active_id());
                if let Some(tab) = tab {
                    let pinned = a["pinned"].as_bool().unwrap_or(!t.model.place(tab).is_some_and(|p| p.pinned));
                    t.model.pin(tab, pinned);
                }
            }
            "new_folder" => {
                let name = s(&a["name"]).unwrap_or_else(|| "New Folder".into());
                let pinned = a["pinned"].as_bool().unwrap_or(false);
                let folder = t.model.new_folder(&name, pinned, id(&a["parent"]), a["color"].as_str());
                for tab in a["tabs"].as_array().into_iter().flatten().filter_map(Json::as_u64) {
                    t.model.move_to_folder(tab, Some(folder));
                }
            }
            "edit_folder" => {
                if let Some(folder) = id(&a["id"]) {
                    // color: a string sets it, false clears it (a plain folder), nil leaves it.
                    let color = match &a["color"] {
                        Json::String(c) => Some(Some(c.as_str())),
                        Json::Bool(false) => Some(None),
                        _ => None,
                    };
                    t.model.edit_folder(folder, a["name"].as_str(), color, a["open"].as_bool());
                }
            }
            "delete_folder" => {
                if let Some(folder) = id(a) {
                    t.model.delete_folder(folder);
                }
            }
            "move_to_folder" => {
                if let Some(tab) = id(&a["tab"]) {
                    t.model.move_to_folder(tab, id(&a["folder"]));
                }
            }
            "move_tab" => {
                if let (Some(tab), Some(before)) = (id(&a["tab"]), id(&a["before"])) {
                    t.model.move_before(tab, before);
                } else if let (Some(tab), Some(after)) = (id(&a["tab"]), id(&a["after"])) {
                    t.model.move_after(tab, after);
                }
            }
            "move_folder" => {
                if let (Some(folder), Some(before)) = (id(&a["folder"]), id(&a["before"])) {
                    t.model.move_folder(folder, before, false);
                } else if let (Some(folder), Some(after)) = (id(&a["folder"]), id(&a["after"])) {
                    t.model.move_folder(folder, after, true);
                }
            }
            "restore_archived" => {
                if let Some(index) = id(a) {
                    t.restore_archived(index as usize);
                }
            }
            "clear_archive" => t.model.archive.clear(),
            "set_archive_hours" => {
                if let Some(hours) = id(a) {
                    t.model.archive_hours = hours;
                }
            }
            // arg: { tab ids } (nil: the active tab and the most recent other one).
            "split_tabs" => {
                let list: Vec<u64> = match a.as_array() {
                    Some(list) => list.iter().filter_map(Json::as_u64).collect(),
                    None => t.model.mru_visible().into_iter().take(2).collect(),
                };
                t.split(&list);
            }
            "close_split" => t.model.close_split(),
            "unsplit_tab" => {
                if let Some(tab) = id(a) {
                    t.model.unsplit(tab);
                }
            }
            "move_split" => {
                if let Some(before) = id(&a["before"]) {
                    t.model.move_split_before(before);
                }
            }
            // A tab dropped on the page: beside it, on the side it was dropped.
            "split_preview" => t.split_preview(a.as_bool().unwrap_or(false)),
            "hold_pages" => t.hold_pages(a["w"].as_f64().unwrap_or(0.0), a["h"].as_f64().unwrap_or(0.0)),
            "split_beside" => {
                // The pages follow the container again before the split lays them out.
                t.end_split_preview();
                if let (Some(active), Some(tab)) = (t.active_id(), id(&a["tab"])) {
                    if t.model.split_beside(active, tab, a["side"].as_str() == Some("left")) {
                        let panes = t.model.split.clone();
                        return t.split(&panes);
                    }
                }
            }
            // ⌘\: a new tab beside the page; again, the split closes (the focused pane stays).
            "split_new_tab" => {
                let active = t.active_id();
                if active.is_some_and(|a| t.model.split.contains(&a)) {
                    t.model.close_split();
                } else if let Some(active) = active {
                    return t.split_new_tab(active);
                }
            }
            "set_divider" => {
                if let (Some(i), Some(at)) = (id(&a["index"]), a["at"].as_f64()) {
                    t.model.set_divider(i as usize, at);
                }
            }
            "open_peek" => {
                if let Some(url) = s(a) {
                    t.open_peek(&tabs::fix_url(&url));
                }
            }
            "close_peek" => t.close_peek(),
            "peek_to_tab" => t.peek_to_tab(),
            "switch_tab" => t.switch(true),
            "switch_tab_back" => t.switch(false),
            "switcher_pick" => t.end_switch(id(a), false),
            "switcher_cancel" => t.end_switch(None, true),
            _ => unreachable!("not a tab action: {name}"),
        }
        t.set_homes();
        t.changed();
    });
}

// --- tidy_tabs ---

/// Ask the cheapest agent (the next one when it fails) to group the current space's loose tabs; the
/// answer becomes tab groups (`kite.tidying` while it thinks).
fn tidy() {
    let Some(list) = tabs::with(|t| {
        if t.tidying {
            return None;
        }
        let snapshot = tabs::SNAPSHOT.lock().unwrap().clone();
        let loose: Vec<Json> = t
            .model
            .loose()
            .into_iter()
            .filter_map(|id| snapshot.iter().find(|s| s.id == id))
            .map(|s| json!({"id": s.id, "title": s.title, "url": s.url}))
            .collect();
        if loose.len() < 3 {
            return None;
        }
        t.tidying = true;
        t.changed();
        Some(loose)
    })
    .flatten() else {
        agent_runner::notice(json!({"text": "Nothing to tidy", "kind": "info"}));
        return;
    };
    let prompt = format!("{TIDY_PROMPT}\n{}", Json::Array(list));
    let agents = agent_runner::one_shot_agents();
    std::thread::spawn(move || {
        let mut by = None;
        let result = crate::page_summary::one_shot_any(&agents, &prompt).and_then(|(answer, b)| {
            by = b;
            parse_groups(&answer)
        });
        main_thread::run(move || {
            tabs::with(|t| {
                t.tidying = false;
                if let Ok(groups) = &result {
                    t.model.apply_groups(groups);
                }
                t.changed();
            });
            match result {
                Ok(groups) => {
                    let by = by.map(|b| format!(" (by {b})")).unwrap_or_default();
                    agent_runner::notice(json!({"text": format!("Tidied into {} groups{by}", groups.len()), "kind": "success"}))
                }
                Err(e) => agent_runner::notice(json!({"text": format!("Tidy failed: {e:#}"), "kind": "error"})),
            }
        });
    });
}

const TIDY_PROMPT: &str = "Group these browser tabs by topic. Answer with JSON only, no prose: \
{\"groups\": [{\"name\": \"<1-3 words>\", \"tabs\": [<tab ids>]}]}. Put each tab in at most one group; \
leave out tabs that fit no group of two or more. The tabs:";

/// `{"groups": [{"name", "tabs"}]}`, anywhere in the answer (models wrap it in prose or fences).
fn parse_groups(answer: &str) -> anyhow::Result<Vec<(String, Vec<u64>)>> {
    let (Some(start), Some(end)) = (answer.find('{'), answer.rfind('}')) else {
        anyhow::bail!("the agent gave no JSON");
    };
    let v: Json = serde_json::from_str(&answer[start..=end])?;
    Ok(v["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| {
            let name = g["name"].as_str()?.to_string();
            let tabs = g["tabs"].as_array()?.iter().filter_map(Json::as_u64).collect();
            Some((name, tabs))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_from_a_wrapped_answer() {
        let answer = "Sure:\n```json\n{\"groups\": [{\"name\": \"Rust\", \"tabs\": [1, 3]}, {\"tabs\": [2]}]}\n```";
        assert_eq!(parse_groups(answer).unwrap(), vec![("Rust".to_string(), vec![1, 3])]);
        assert!(parse_groups("no").is_err());
    }
}
