//! Settings › General's browser prefs (`kite.browser`), saved in prefs.json under "browser": what
//! opens on startup, which tab shows after closing one, the downloads folder, asking where to save
//! each download, and confirming before quitting.
use crate::{agent_runner, prefs};
use serde_json::{json, Value as Json};
use std::path::PathBuf;
use zgx_script::ScriptHost;

pub const ACTIONS: &[&str] = &["set_browser_prefs", "choose_download_folder", "open_downloads_folder"];

fn defaults() -> Json {
    json!({"startup": "restore", "after_close": "next", "download_dir": "", "download_ask": false, "confirm_quit": false})
}

fn valid(key: &str, v: &Json) -> bool {
    match key {
        "startup" => matches!(v.as_str(), Some("restore" | "newtab")),
        "after_close" => matches!(v.as_str(), Some("next" | "recent")),
        "download_dir" => v.is_string(),
        "download_ask" | "confirm_quit" => v.is_boolean(),
        _ => false,
    }
}

pub fn get() -> Json {
    let mut out = defaults();
    if let Some(saved) = prefs::get("browser").as_object() {
        for (k, v) in saved {
            if valid(k, v) {
                out[k] = v.clone();
            }
        }
    }
    out
}

/// `set_browser_prefs`: { key = value, ... }, any subset of the keys.
pub fn set(arg: &Json) {
    let mut b = get();
    for (k, v) in arg.as_object().into_iter().flatten() {
        if valid(k, v) {
            b[k] = v.clone();
        } else {
            eprintln!("kite: set_browser_prefs: bad {k} = {v}");
        }
    }
    prefs::set("browser", b);
    publish();
}

pub fn publish() {
    agent_runner::set_shared("kite.browser", get());
}

/// On startup only pinned tabs and folders come back, with a new tab.
pub fn startup_new_tab() -> bool {
    get()["startup"] == "newtab"
}

/// After closing the active tab, the last used tab shows (else the neighbour below).
pub fn after_close_recent() -> bool {
    get()["after_close"] == "recent"
}

pub fn download_dir() -> PathBuf {
    match get()["download_dir"].as_str() {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from(std::env::var("HOME").unwrap()).join("Downloads"),
    }
}

pub fn download_ask() -> bool {
    get()["download_ask"] == true
}

pub fn confirm_quit() -> bool {
    get()["confirm_quit"] == true
}

/// "Quit Kite?" with Quit and Cancel (main thread). True: quit.
pub fn ask_quit() -> bool {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use objc2_foundation::NSString;
    unsafe {
        let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
        let _: () = msg_send![&*alert, setMessageText: &*NSString::from_str("Quit Kite?")];
        let _: () = msg_send![&*alert, setInformativeText: &*NSString::from_str("Your tabs come back next time. Agents at work stop.")];
        let _: Retained<AnyObject> = msg_send![&*alert, addButtonWithTitle: &*NSString::from_str("Quit")];
        let _: Retained<AnyObject> = msg_send![&*alert, addButtonWithTitle: &*NSString::from_str("Cancel")];
        let answer: isize = msg_send![&*alert, runModal];
        answer == 1000 // NSAlertFirstButtonReturn
    }
}

pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| invoke(name, &serde_json::from_str(&arg.to_json()).unwrap_or(Json::Null)));
    }
    publish();
}

pub fn invoke(name: &str, arg: &Json) {
    match name {
        "set_browser_prefs" => set(arg),
        // A modal panel: from a zgx frame, as agent_runner's pick_folder.
        "choose_download_folder" => zgx::native_view::post(|| {
            if let Some(dir) = agent_runner::choose_folder() {
                set(&json!({"download_dir": dir.to_string_lossy()}));
            }
        }),
        "open_downloads_folder" => {
            let _ = std::process::Command::new("open").arg(download_dir()).spawn();
        }
        _ => eprintln!("kite: unknown action {name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_take_only_their_values() {
        assert!(valid("startup", &json!("newtab")));
        assert!(!valid("startup", &json!("blank")));
        assert!(valid("after_close", &json!("recent")));
        assert!(!valid("download_ask", &json!("yes")));
        assert!(!valid("theme", &json!("dark")));
    }
}
