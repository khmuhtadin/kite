//! Page features around the tabs: ad blocking (adblock.rs), boosts
//! (boosts.rs), downloads, page dialogs, error pages, zoom, private tabs and
//! tab previews. tabs.rs calls the hooks below from its CEF handlers; each
//! feature lives in its own file. Keys and actions: ui/host/contract.luau
//! "Pages".
use crate::{lifecycle::{Recovery, Retry}, tabs::TabId};
use cef::*;
use serde_json::json;
use std::cell::RefCell;
use zgx_script::{ScriptHost, Value};

thread_local! {
    static RECOVERY: RefCell<Recovery> = RefCell::new(Recovery::default());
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
    crate::vault::install(host);
    crate::permissions::install();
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

pub fn on_load_start(tab: TabId, browser: &Browser, frame: &Frame) {
    if frame.is_main() != 1 {
        return;
    }
    crate::secure_target::navigating(tab, &CefString::from(&frame.url()).to_string());
    crate::extension_bridge::navigating(tab);
    RECOVERY.with(|r| r.borrow_mut().navigating(browser.identifier()));
    crate::permissions::forget_tab(tab);
    crate::zoom::apply(browser, &CefString::from(&frame.url()).to_string());
}

pub fn on_load_end(tab: TabId, _browser: &Browser, frame: &Frame) {
    if frame.is_main() != 1 {
        return;
    }
    if kite_mcp::is_verifying(tab) { return; }
    if crate::errors::show(tab, frame) {
        return;
    }
    crate::selection::page_loaded(tab);
    crate::activity::page_loaded(tab);
    crate::awareness::page_loaded(tab);
    let url = CefString::from(&frame.url()).to_string();
    crate::vault::page_loaded(tab, &url);
    let mut js = String::new();
    if let Some(css) = crate::adblock::cosmetic_css(&url) {
        js.push_str(&crate::boosts::style_js("kite-adblock", &css));
    }
    if let Some(boost) = crate::boosts::lookup(&crate::boosts::dir(), &site(&url)).filter(|b| b.enabled) {
        crate::secure_target::scripted(tab);
        js.push_str(&crate::boosts::script(&boost));
    }
    if !js.is_empty() {
        frame.execute_java_script(Some(&CefString::from(js.as_str())), None, 0);
    }
}

pub fn on_load_error(tab: TabId, frame: &Frame, code: Errorcode, text: &str, url: &str) {
    if crate::secure_target::protected(tab) { crate::secure_target::invalidate(tab); return; }
    if frame.is_main() == 1 {
        crate::errors::failed(tab, frame, *code.as_ref() as i32, text, url);
    }
}

/// A page's renderer died. Never borrow the tab model from the CEF callback or its raw timer:
/// a nested run loop can fire while a previous tab operation still owns it.
pub fn renderer_crashed(tab: TabId, id: i32, status: TerminationStatus, code: i32) {
    use std::time::{Duration, Instant};
    crate::secure_target::invalidate(tab);
    let retry = RECOVERY.with(|r| r.borrow_mut().crash(id, Instant::now()));
    if retry == Retry::AlreadyScheduled {
        return;
    }
    // No URLs, page titles, or renderer-provided error strings in the diagnostic.
    eprintln!("kite: tab {tab} renderer {status:?} (code {code}), recovery: {retry:?}");
    crate::main_thread::run(move || {
        if crate::tabs::with(|t| t.browser(tab)).flatten().is_none_or(|b| b.identifier() != id) {
            return;
        }
        crate::cdp::cancel_pending(tab, "renderer stopped");
        if retry == Retry::Exhausted {
            crate::agent_runner::notice(json!({"text": "A page repeatedly stopped. Automatic reload paused. Reload it manually to retry.", "kind": "error"}));
            return;
        }
        let Retry::Schedule(ticket) = retry else { return };
        crate::engine::run_after(Duration::from_millis(300), move || {
            crate::main_thread::run(move || {
                let browser = crate::tabs::with(|t| t.browser(tab)).flatten();
                let current = browser.as_ref().map(|b| b.identifier());
                if RECOVERY.with(|r| r.borrow_mut().take(id, ticket, current, Instant::now())) {
                    if let Some(browser) = browser {
                        browser.reload();
                    }
                }
            });
        });
    });
}

pub fn browser_closed(id: i32) {
    RECOVERY.with(|r| r.borrow_mut().closed(id));
}

/// The handlers tabs.rs's client hands CEF.
pub fn request_handler(tab: TabId) -> RequestHandler {
    crate::adblock::KiteRequests::new(tab)
}

pub fn download_handler(tab: TabId) -> DownloadHandler {
    crate::downloads::KiteDownloads::new(tab)
}

pub fn context_menu_handler(tab: TabId) -> ContextMenuHandler {
    crate::selection::KiteMenu::new(tab)
}

pub fn jsdialog_handler(tab: TabId) -> JsdialogHandler {
    crate::dialogs::KiteDialogs::new(tab)
}

// --- Actions (contract.luau "Pages"). ---

pub const ACTIONS: &[&str] = &[
    "toggle_adblock",
    "save_boost",
    "remove_boost",
    "toggle_boost",
    "cancel_download",
    "open_download",
    "reveal_download",
    "clear_downloads",
    "respond_dialog",
    "zoom_in",
    "zoom_out",
    "zoom_reset",
    "page_zoom_in",
    "page_zoom_out",
    "page_zoom_reset",
    "set_ui_zoom",
    "new_private_tab",
    "unlock_private",
    "answer_permission",
    "reset_site_permission",
];

fn actions(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| invoke(name, &arg));
    }
}

pub fn invoke(name: &str, arg: &Value) {
    let text = match arg {
        Value::Str(s) => Some(s.to_string()),
        _ => None,
    };
    let v: serde_json::Value = serde_json::from_str(&arg.to_json()).unwrap_or(serde_json::Value::Null);
    let id = arg.as_f64().map(|id| id as u32);
    match name {
        "toggle_adblock" => {
            let site = text.or_else(|| active_url().map(|u| site(&u))).unwrap_or_default();
            if !site.is_empty() {
                crate::adblock::toggle_site(&site);
            }
        }
        "save_boost" => {
            let host = v["host"].as_str().unwrap_or("");
            let result = crate::boosts::save(&crate::boosts::dir(), host, v["css"].as_str().unwrap_or(""), v["js"].as_str().unwrap_or(""));
            if let Err(e) = result {
                crate::agent_runner::notice(json!({"text": format!("Boost not saved: {e}"), "kind": "error"}));
            }
            crate::boosts::publish();
        }
        "remove_boost" => {
            if let Some(host) = text {
                crate::boosts::remove(&crate::boosts::dir(), &host);
                crate::boosts::publish();
            }
        }
        "toggle_boost" => {
            if let Some(host) = text {
                crate::boosts::toggle(&crate::boosts::dir(), &host);
                crate::boosts::publish();
            }
        }
        "cancel_download" => id.into_iter().for_each(crate::downloads::cancel),
        "open_download" => id.into_iter().for_each(|id| crate::downloads::open(id, false)),
        "reveal_download" => id.into_iter().for_each(|id| crate::downloads::open(id, true)),
        "clear_downloads" => crate::downloads::clear(),
        "respond_dialog" => {
            if let Some(tab) = v["tab"].as_u64() {
                crate::dialogs::respond(
                    tab,
                    v["accept"].as_bool().unwrap_or(false),
                    v["text"].as_str().map(str::to_string),
                    v["password"].as_str().map(str::to_string),
                );
            }
        }
        "zoom_in" => crate::zoom::step_app(1),
        "zoom_out" => crate::zoom::step_app(-1),
        "zoom_reset" => crate::zoom::step_app(0),
        "page_zoom_in" => crate::zoom::step(1),
        "page_zoom_out" => crate::zoom::step(-1),
        "page_zoom_reset" => crate::zoom::step(0),
        "set_ui_zoom" => {
            if let Some(z) = arg.as_f64() {
                crate::zoom::set_ui(z);
            }
        }
        "new_private_tab" => {
            let url = text.map(|t| crate::tabs::fix_url(&t)).unwrap_or_else(|| crate::tabs::NEW_TAB_URL.to_string());
            crate::private::open(&url);
            if url == crate::tabs::NEW_TAB_URL {
                crate::fullscreen::leave();
            }
        }
        "unlock_private" => crate::private::unlock(),
        "answer_permission" => {
            if let Some(id) = v["id"].as_u64() {
                crate::permissions::answer(id, v["allow"].as_bool().unwrap_or(false), v["remember"].as_bool().unwrap_or(true));
            }
        }
        "reset_site_permission" => {
            if let Some(site) = v["site"].as_str() {
                crate::permissions::reset_site(site, v["kind"].as_str());
            }
        }
        _ => {}
    }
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
