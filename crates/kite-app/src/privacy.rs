//! Settings › Privacy, Private browsing, Passwords and About (contract.luau "Privacy and About"): the switches kept in
//! prefs.json, clearing browsing data, and the app's version.
//! Publishes `kite.privacy`: { block_ads, gpc, private_erase, offer_save_logins } and `kite.version`.
use crate::{agent_runner, prefs, profiles, store_glue};
use cef::*;
use serde_json::{json, Value as Json};
use std::sync::atomic::{AtomicBool, Ordering};
use zgx_script::{ScriptHost, Value};

pub const ACTIONS: &[&str] = &["set_privacy", "clear_browsing_data"];

// Read on CEF's IO thread for every request: kept here, not looked up in prefs.json.
static BLOCK_ADS: AtomicBool = AtomicBool::new(true);
static GPC: AtomicBool = AtomicBool::new(false);

fn on(key: &str, default: bool) -> bool {
    prefs::get(key).as_bool().unwrap_or(default)
}

/// Ads and trackers are blocked (adblock.rs); off: no site is filtered. Any thread.
pub fn block_ads() -> bool {
    BLOCK_ADS.load(Ordering::Relaxed)
}

/// Every request says `Sec-GPC: 1` (adblock.rs's request handler). Any thread.
pub fn gpc() -> bool {
    GPC.load(Ordering::Relaxed)
}

/// The in-memory private session is dropped once the last private tab closes (private.rs).
pub fn private_erase() -> bool {
    on("private_erase", true)
}

/// Kite offers to save a login just sent (vault.rs).
pub fn offer_save_logins() -> bool {
    on("offer_save_logins", true)
}

pub fn install(host: &ScriptHost) {
    BLOCK_ADS.store(on("block_ads", true), Ordering::Relaxed);
    GPC.store(on("gpc", false), Ordering::Relaxed);
    for name in ACTIONS {
        host.action(*name, move |arg| invoke(name, &arg));
    }
    publish();
    agent_runner::set_shared("kite.version", json!(env!("CARGO_PKG_VERSION")));
}

fn publish() {
    agent_runner::set_shared(
        "kite.privacy",
        json!({
            "block_ads": block_ads(),
            "gpc": gpc(),
            "private_erase": private_erase(),
            "offer_save_logins": offer_save_logins(),
        }),
    );
}

pub fn invoke(name: &str, arg: &Value) {
    let arg: Json = serde_json::from_str(&arg.to_json()).unwrap_or(Json::Null);
    match name {
        "set_privacy" => {
            for key in ["block_ads", "gpc", "private_erase", "offer_save_logins"] {
                if let Some(v) = arg[key].as_bool() {
                    prefs::set(key, json!(v));
                }
            }
            BLOCK_ADS.store(on("block_ads", true), Ordering::Relaxed);
            GPC.store(on("gpc", false), Ordering::Relaxed);
            publish();
        }
        "clear_browsing_data" => clear(arg["history"] == true, arg["cookies"] == true, arg["cache"] == true),
        _ => {}
    }
}

/// Clear history (kite.db), cookies and the HTTP cache of every profile (main thread). Private tabs keep theirs
/// (they are in memory and gone when they close).
fn clear(history: bool, cookies: bool, cache: bool) {
    if history {
        store_glue::with(|s| s.delete_history_older_than(0));
    }
    for p in profiles::list() {
        if cookies {
            if let Some(m) = profiles::cookie_manager(&p.id) {
                m.delete_cookies(None, None, None);
            }
        }
        if cache {
            if let Some(c) = profiles::request_context_of(&p.id) {
                // CEF calls the callback when done, without checking for none: a null one crashes.
                c.clear_http_cache(Some(&mut CacheCleared::new()));
            }
        }
    }
    let mut what = Vec::new();
    if history {
        what.push("history");
    }
    if cookies {
        what.push("cookies");
    }
    if cache {
        what.push("cache");
    }
    if !what.is_empty() {
        agent_runner::notice(json!({"text": format!("Cleared {}", what.join(", ")), "kind": "success"}));
    }
}

wrap_completion_callback! {
    struct CacheCleared;

    impl CompletionCallback {
        fn on_complete(&self) {}
    }
}
