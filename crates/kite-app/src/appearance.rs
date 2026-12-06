//! Appearance (`kite.appearance`), keyboard shortcut presets (`kite.shortcuts`) and "show where
//! it will click" (`kite.show_click_target`), saved in prefs.json. The UI styles itself from these.
use crate::{agent_runner, prefs};
use serde_json::{json, Value as Json};

/// The defaults, and what each key accepts.
fn defaults() -> Json {
    json!({"theme": "auto", "density": "compact", "text_size": 13, "dither": true, "grain": true, "full_url": false, "reduce_motion": false})
}

fn valid(key: &str, v: &Json) -> bool {
    match key {
        "theme" => matches!(v.as_str(), Some("auto" | "light" | "dark")),
        "density" => matches!(v.as_str(), Some("compact" | "comfortable")),
        "text_size" => v.as_f64().is_some_and(|n| (11.0..=18.0).contains(&n)),
        "dither" | "grain" | "full_url" | "reduce_motion" => v.is_boolean(),
        _ => false,
    }
}

pub fn appearance() -> Json {
    let mut out = defaults();
    if let Some(saved) = prefs::get("appearance").as_object() {
        for (k, v) in saved {
            if valid(k, v) {
                out[k] = v.clone();
            }
        }
    }
    out
}

/// `set_appearance`: { key = value, ... }, any subset of the keys.
pub fn set_appearance(arg: &Json) {
    let mut a = appearance();
    for (k, v) in arg.as_object().into_iter().flatten() {
        if valid(k, v) {
            a[k] = v.clone();
        } else {
            eprintln!("kite: set_appearance: bad {k} = {v}");
        }
    }
    prefs::set("appearance", a);
    publish();
}

pub const PRESETS: &[&str] = &["kite", "arc", "chrome", "safari"];

/// Command -> key for a preset (contract.luau's commands). Keys like "cmd+shift+e".
pub fn preset_keys(preset: &str) -> Json {
    let mut keys = json!({
        "new_tab": "cmd+t", "close_tab": "cmd+w", "focus_omnibox": "cmd+l", "reload": "cmd+r",
        "back": "cmd+[", "forward": "cmd+]", "toggle_panel": "cmd+e", "new_chat": "cmd+shift+e", "toggle_sidebar": "cmd+s",
    });
    match preset {
        "arc" => {
            keys["toggle_panel"] = json!("cmd+shift+a");
            keys["new_chat"] = json!("cmd+option+n");
        }
        "chrome" => {
            keys["toggle_sidebar"] = json!("cmd+option+s");
            keys["toggle_panel"] = json!("cmd+shift+a");
        }
        "safari" => {
            keys["toggle_sidebar"] = json!("cmd+shift+l");
            keys["toggle_panel"] = json!("cmd+shift+a");
        }
        _ => {}
    }
    keys
}

fn preset() -> String {
    prefs::get("shortcuts").as_str().filter(|p| PRESETS.contains(p)).unwrap_or("kite").to_string()
}

pub fn set_shortcut_preset(name: &str) {
    if PRESETS.contains(&name) {
        prefs::set("shortcuts", json!(name));
        publish();
    }
}

pub fn show_click_target() -> bool {
    prefs::get("show_click_target").as_bool().unwrap_or(false)
}

pub fn set_show_click_target(on: bool) {
    prefs::set("show_click_target", json!(on));
    publish();
}

pub fn publish() {
    agent_runner::set_shared("kite.appearance", appearance());
    let p = preset();
    agent_runner::set_shared("kite.shortcuts", json!({"preset": p, "presets": PRESETS, "keys": preset_keys(&p)}));
    agent_runner::set_shared("kite.show_click_target", json!(show_click_target()));
}
