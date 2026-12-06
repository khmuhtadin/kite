//! Sleeping tabs' settings (Settings › Tabs and Performance), saved in prefs.json:
//! `sleep_enabled` (default true), `sleep_minutes` (0: the memory mode's time), `sleep_keep_pinned`
//! (default false) and `memory_mode` ("lenient" | "balanced" | "aggressive", default "balanced").
//! Published as `kite.tab_sleep`. Also the Tabs page's "Close duplicates".
use crate::{pages, prefs, tabs};
use serde_json::{json, Value as Json};
use std::time::Duration;
use zgx_script::ScriptHost;

pub const ACTIONS: &[&str] = &["set_tab_sleep", "sleep_other_tabs", "close_duplicate_tabs"];

/// How long a hidden tab stays awake under each memory mode, in minutes.
pub fn mode_minutes(mode: &str) -> u64 {
    match mode {
        "lenient" => 360,
        "aggressive" => 5,
        _ => 20,
    }
}

fn mode() -> String {
    prefs::get("memory_mode").as_str().unwrap_or("balanced").to_string()
}

pub fn enabled() -> bool {
    prefs::get("sleep_enabled").as_bool().unwrap_or(true)
}

pub fn keep_pinned() -> bool {
    prefs::get("sleep_keep_pinned").as_bool().unwrap_or(false)
}

/// How long a hidden tab stays awake (`KITE_TAB_SLEEP_MINUTES` wins, for trying it quickly). None: never sleeps.
pub fn after() -> Option<Duration> {
    if let Some(m) = std::env::var("KITE_TAB_SLEEP_MINUTES").ok().and_then(|m| m.parse::<u64>().ok()) {
        return Some(Duration::from_secs(m * 60));
    }
    if !enabled() {
        return None;
    }
    let chosen = prefs::get("sleep_minutes").as_u64().unwrap_or(0);
    let minutes = if chosen == 0 { mode_minutes(&mode()) } else { chosen };
    Some(Duration::from_secs(minutes * 60))
}

fn publish() {
    pages::publish(
        "kite.tab_sleep",
        json!({
            "enabled": enabled(),
            "minutes": prefs::get("sleep_minutes").as_u64().unwrap_or(0),
            "keep_pinned": keep_pinned(),
            "mode": mode(),
        }),
    );
}

pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| {
            let arg: Json = serde_json::from_str(&arg.to_json()).unwrap_or(Json::Null);
            invoke(name, &arg);
        });
    }
    publish();
}

pub fn invoke(name: &str, a: &Json) {
    match name {
        "set_tab_sleep" => {
            if let Some(on) = a["enabled"].as_bool() {
                prefs::set("sleep_enabled", json!(on));
            }
            if let Some(m) = a["minutes"].as_u64() {
                prefs::set("sleep_minutes", json!(m));
            }
            if let Some(on) = a["keep_pinned"].as_bool() {
                prefs::set("sleep_keep_pinned", json!(on));
            }
            if let Some(m) = a["mode"].as_str().filter(|m| ["lenient", "balanced", "aggressive"].contains(m)) {
                prefs::set("memory_mode", json!(m));
            }
            publish();
        }
        "sleep_other_tabs" => {
            tabs::with(|t| t.sleep_others());
        }
        "close_duplicate_tabs" => {
            tabs::with(|t| t.close_duplicates());
        }
        _ => {}
    }
}

/// The tabs to close so each url is open once: of (id, url, last used) the copy used last stays.
pub fn duplicates(list: &[(u64, String, u64)]) -> Vec<u64> {
    let mut close = Vec::new();
    for (id, url, used) in list {
        let newer = list.iter().any(|(other, u, ou)| u == url && other != id && (ou > used || (ou == used && other < id)));
        if newer {
            close.push(*id);
        }
    }
    close
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_copy_used_last() {
        let list = vec![
            (1, "a".to_string(), 10),
            (2, "a".to_string(), 30),
            (3, "b".to_string(), 5),
            (4, "a".to_string(), 20),
        ];
        assert_eq!(duplicates(&list), vec![1, 4]);
    }

    #[test]
    fn same_time_keeps_one() {
        let list = vec![(7, "a".to_string(), 1), (3, "a".to_string(), 1)];
        assert_eq!(duplicates(&list), vec![7]);
    }

    #[test]
    fn modes() {
        assert_eq!(mode_minutes("lenient"), 360);
        assert_eq!(mode_minutes("balanced"), 20);
        assert_eq!(mode_minutes("aggressive"), 5);
    }
}
