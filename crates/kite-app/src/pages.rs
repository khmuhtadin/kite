//! Page features around the tabs: ad blocking (adblock.rs), boosts
//! (boosts.rs), downloads, page dialogs, error pages, zoom, private tabs and
//! tab previews. tabs.rs calls the hooks below from its CEF handlers; each
//! feature lives in its own file. Keys and actions: ui/host/contract.luau
//! "Pages".
use crate::tabs::TabId;
use cef::*;
use serde_json::json;
use std::cell::RefCell;
use zgx_script::{ScriptHost, Value};

thread_local! {
    static HOST: RefCell<Option<ScriptHost>> = const { RefCell::new(None) };
}

pub fn install(host: &ScriptHost) {
    HOST.with(|h| *h.borrow_mut() = Some(host.clone()));
    crate::adblock::install();
    crate::boosts::publish();
    crate::downloads::install();
    crate::dialogs::publish();
    crate::zoom::publish();
    crate::private::install();
    actions(host);
}

/// The script host (main thread), once the window made it.
pub fn host() -> Option<ScriptHost> {
    HOST.with(|h| h.borrow().clone())
}

/// Set a `kite.*` key (main thread). Deferred to the run loop: CEF handlers
/// call this, and zgx may be borrowed under them (see tabs.rs).
pub fn publish(key: &str, value: serde_json::Value) {
    let key = key.to_string();
    crate::engine::run_after(std::time::Duration::ZERO, move || {
        if let Some(host) = host() {
            host.shared(&key, Value::Nil).set(Value::from_json(&value.to_string()).unwrap());
        }
    });
}

/// The host of a URL ("" when it has none), without `www.`.
pub fn site(url: &str) -> String {
    let rest = url.split_once("://").map_or("", |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or("");
    host.trim_start_matches("www.").to_lowercase()
}

/// The active tab's page URL.
fn active_url() -> Option<String> {
    let id = crate::tabs::with(|t| t.active_id()).flatten()?;
    let browser = crate::tabs::with(|t| t.browser(id)).flatten()?;
    Some(CefString::from(&browser.main_frame()?.url()).to_string())
}

pub fn active_browser() -> Option<Browser> {
    let id = crate::tabs::with(|t| t.active_id()).flatten()?;
    crate::tabs::with(|t| t.browser(id)).flatten()
}

// --- Hooks from tabs.rs's load handler (main thread). ---

pub fn on_load_start(_tab: TabId, browser: &Browser, frame: &Frame) {
    if frame.is_main() != 1 {
        return;
    }
    crate::zoom::apply(browser, &CefString::from(&frame.url()).to_string());
}

pub fn on_load_end(tab: TabId, _browser: &Browser, frame: &Frame) {
    if frame.is_main() != 1 {
        return;
    }
    if crate::errors::show(tab, frame) {
        return;
    }
    let url = CefString::from(&frame.url()).to_string();
    let mut js = String::new();
    if let Some(css) = crate::adblock::cosmetic_css(&url) {
        js.push_str(&crate::boosts::style_js("kite-adblock", &css));
    }
    if let Some(boost) = crate::boosts::lookup(&crate::boosts::dir(), &site(&url)).filter(|b| b.enabled) {
        js.push_str(&crate::boosts::script(&boost));
    }
    if !js.is_empty() {
        frame.execute_java_script(Some(&CefString::from(js.as_str())), None, 0);
    }
}

pub fn on_load_error(tab: TabId, frame: &Frame, code: Errorcode, text: &str, url: &str) {
    if frame.is_main() == 1 {
        crate::errors::failed(tab, frame, *code.as_ref() as i32, text, url);
    }
}

/// The handlers tabs.rs's client hands CEF.
pub fn request_handler(tab: TabId) -> RequestHandler {
    crate::adblock::KiteRequests::new(tab)
}

pub fn download_handler(tab: TabId) -> DownloadHandler {
    crate::downloads::KiteDownloads::new(tab)
}

pub fn jsdialog_handler(tab: TabId) -> JsdialogHandler {
    crate::dialogs::KiteDialogs::new(tab)
}

// --- Actions (contract.luau "Pages"). ---

fn actions(host: &ScriptHost) {
    fn text(arg: &Value) -> Option<String> {
        match arg {
            Value::Str(s) => Some(s.to_string()),
            _ => None,
        }
    }
    fn json_of(arg: &Value) -> serde_json::Value {
        serde_json::from_str(&arg.to_json()).unwrap_or(serde_json::Value::Null)
    }
    host.action("toggle_adblock", |arg| {
        let site = text(&arg).or_else(|| active_url().map(|u| site(&u))).unwrap_or_default();
        if !site.is_empty() {
            crate::adblock::toggle_site(&site);
        }
    });
    host.action("save_boost", |arg| {
        let v = json_of(&arg);
        let host = v["host"].as_str().unwrap_or("");
        let result = crate::boosts::save(&crate::boosts::dir(), host, v["css"].as_str().unwrap_or(""), v["js"].as_str().unwrap_or(""));
        if let Err(e) = result {
            crate::agent_runner::notice(json!({"text": format!("Boost not saved: {e}"), "kind": "error"}));
        }
        crate::boosts::publish();
    });
    host.action("remove_boost", |arg| {
        if let Some(host) = text(&arg) {
            crate::boosts::remove(&crate::boosts::dir(), &host);
            crate::boosts::publish();
        }
    });
    host.action("toggle_boost", |arg| {
        if let Some(host) = text(&arg) {
            crate::boosts::toggle(&crate::boosts::dir(), &host);
            crate::boosts::publish();
        }
    });
    host.action("cancel_download", |arg| {
        if let Some(id) = arg.as_f64() {
            crate::downloads::cancel(id as u32);
        }
    });
    host.action("open_download", |arg| {
        if let Some(id) = arg.as_f64() {
            crate::downloads::open(id as u32, false);
        }
    });
    host.action("reveal_download", |arg| {
        if let Some(id) = arg.as_f64() {
            crate::downloads::open(id as u32, true);
        }
    });
    host.action("clear_downloads", |_| crate::downloads::clear());
    host.action("respond_dialog", |arg| {
        let v = json_of(&arg);
        if let Some(tab) = v["tab"].as_u64() {
            crate::dialogs::respond(tab, v["accept"].as_bool().unwrap_or(false), v["text"].as_str().map(str::to_string));
        }
    });
    host.action("zoom_in", |_| crate::zoom::step(1));
    host.action("zoom_out", |_| crate::zoom::step(-1));
    host.action("zoom_reset", |_| crate::zoom::step(0));
    host.action("set_ui_zoom", |arg| {
        if let Some(z) = arg.as_f64() {
            crate::zoom::set_ui(z);
        }
    });
    host.action("new_private_tab", |arg| {
        let url = text(&arg).map(|t| crate::tabs::fix_url(&t)).unwrap_or_else(|| crate::tabs::NEW_TAB_URL.to_string());
        crate::private::open(&url);
    });
    host.action("unlock_private", |_| crate::private::unlock());
}

#[cfg(test)]
mod tests {
    use super::site;

    #[test]
    fn sites() {
        assert_eq!(site("https://www.Example.com/a?b"), "example.com");
        assert_eq!(site("http://user@news.ycombinator.com:8080/x"), "news.ycombinator.com:8080");
        assert_eq!(site("about:blank"), "");
    }
}
