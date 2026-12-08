//! Full-screen chats: the open chat fills the content area (chats on the left, the conversation in the middle,
//! the page its agent uses on the right). Which chats are full-screen is kept in prefs.json (`fullscreen_chats`)
//! and published as `kite.fullscreen`.
use crate::{agent_runner, orchestra, prefs, tabs};
use serde_json::{json, Value as Json};
use zgx_script::ScriptHost;

pub const ACTIONS: &[&str] = &["agent_fullscreen"];

pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| agent_runner::invoke(name, &arg));
    }
    publish();
}

/// One of ACTIONS (from agent_runner::invoke). False: not a full-screen action.
pub fn invoke(name: &str, arg: &Json) -> bool {
    if name != "agent_fullscreen" {
        return false;
    }
    let Some(chat) = agent_runner::open_id() else { return true };
    let list = set(&chats(), chat, arg.as_bool());
    let on = list.contains(&chat);
    prefs::set("fullscreen_chats", json!(list));
    publish();
    if on {
        show_agent_tab(chat);
    }
    true
}

/// The open chat stops being full-screen: the user opened a new tab page, which is drawn where the chat was.
pub fn leave() {
    let Some(chat) = agent_runner::open_id() else { return };
    let list = chats();
    if list.contains(&chat) {
        prefs::set("fullscreen_chats", json!(set(&list, chat, Some(false))));
        publish();
    }
}

/// Chat `to` opens while `from` is open: when `from` is full-screen, `to` is too (the view stays).
pub fn carry(from: Option<i64>, to: i64) {
    let list = chats();
    if from.is_some_and(|f| list.contains(&f)) && !list.contains(&to) {
        prefs::set("fullscreen_chats", json!(set(&list, to, Some(true))));
        publish();
    }
}

/// The full-screen chats.
fn chats() -> Vec<i64> {
    prefs::get("fullscreen_chats").as_array().into_iter().flatten().filter_map(Json::as_i64).collect()
}

/// `list` with `chat` full-screen (`on` Some(true)), not (Some(false)) or the other way round (None).
pub fn set(list: &[i64], chat: i64, on: Option<bool>) -> Vec<i64> {
    let on = on.unwrap_or(!list.contains(&chat));
    let mut out: Vec<i64> = list.iter().copied().filter(|c| *c != chat).collect();
    if on {
        out.push(chat);
    }
    out
}

pub fn publish() {
    agent_runner::set_shared("kite.fullscreen", json!(chats()));
    // The Live pane pictures the agent's tabs, the active one too (activity.rs casts it while this is on).
    crate::activity::changed();
}

/// The open chat is full-screen (main thread).
pub fn on() -> bool {
    agent_runner::open_id().is_some_and(|chat| chats().contains(&chat))
}

/// The right pane shows the newest tab of the chat or its subagents, when it has one.
fn show_agent_tab(chat: i64) {
    let newest = orchestra::tree(chat).into_iter().flat_map(orchestra::tabs_of).max();
    if let Some(tab) = newest {
        tabs::with(|t| t.select(tab));
    }
}

#[cfg(test)]
mod tests {
    use super::set;

    #[test]
    fn toggles_and_sets() {
        assert_eq!(set(&[], 7, None), vec![7]);
        assert_eq!(set(&[3, 7], 7, None), vec![3]);
        assert_eq!(set(&[3, 7], 7, Some(true)), vec![3, 7], "on stays on, once");
        assert_eq!(set(&[3], 7, Some(false)), vec![3]);
        assert_eq!(set(&[3, 7], 3, Some(false)), vec![7]);
    }
}
