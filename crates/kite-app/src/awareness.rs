//! Context awareness (contract.luau "Context awareness"), off by default. When on, Kite keeps what the user had on
//! screen in kite.db `captures` for a few days: the visible tab's readable text (at load and every 60 s), and with
//! its own switch the frontmost app and window title (every 30 s, through the Accessibility API). Never private
//! tabs, profiles marked "don't capture", blocked sites, URLs with secrets, or pages with a password field in use.
//! Once an hour the cheapest agent turns the last hour into a line or two of episodic memory. Agents read it all
//! with kite-mcp's `history_search` / `history_read`. Everything is in prefs.json and kite.db on this Mac.
use crate::{agent_runner, ai, cdp::TabCdp, main_thread, memory, page_summary, prefs, store_glue, tabs::TabId};
use cef::{ImplBrowser, ImplFrame};
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::NSString;
use serde_json::{json, Value as Json};
use std::ffi::c_void;
use std::time::Duration;

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;
/// Apps whose window titles are never kept.
const SKIP_APPS: &[&str] = &["1Password", "Bitwarden", "Keychain Access", "Passwords", "Dashlane", "KeePassXC", "LastPass"];
/// Other browsers: only their name is kept. Their window titles are page titles, which may come from a private
/// window or a blocked site.
const BROWSERS: &[&str] =
    &["Safari", "Google Chrome", "Firefox", "Arc", "Microsoft Edge", "Brave Browser", "Opera", "Zen", "Vivaldi", "Chromium", "Orion"];

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

/// The switch in Settings (prefs.json `awareness`, default off).
pub fn enabled() -> bool {
    prefs::get("awareness").as_bool().unwrap_or(false)
}

fn paused_until() -> i64 {
    prefs::get("awareness_paused_until").as_i64().unwrap_or(0)
}

/// Capturing right now: on and not paused.
fn capturing() -> bool {
    enabled() && paused_until() <= now()
}

fn desktop() -> bool {
    prefs::get("awareness_desktop").as_bool().unwrap_or(false)
}

fn summary() -> bool {
    prefs::get("awareness_summary").as_bool().unwrap_or(false)
}

/// Days raw captures are kept: 1, 7 (default) or 30.
fn retention() -> i64 {
    prefs::get("awareness_retention").as_i64().unwrap_or(7)
}

fn blocklist() -> Vec<String> {
    match prefs::get("awareness_blocklist").as_array() {
        Some(list) => list.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
        None => kite_store::DEFAULT_BLOCKLIST.iter().map(|s| s.to_string()).collect(),
    }
}

fn skip_profiles() -> Vec<String> {
    prefs::get("awareness_skip_profiles").as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect()
}

/// A URL that may be captured: http(s), not on the blocklist, no secret in its query string.
fn allowed_url(url: &str) -> bool {
    url.starts_with("http") && !kite_store::capture_blocked(url, &blocklist()) && !kite_store::secret_in_url(url)
}

pub fn install() {
    std::thread::spawn(|| loop {
        main_thread::run(|| {
            if let Some(tab) = crate::tabs::with(|t| t.active_id()).flatten() {
                capture(tab);
            }
        });
        std::thread::sleep(Duration::from_secs(60));
    });
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(30));
        capture_app();
    });
    // Every 5 minutes (a long sleep would stop while the Mac sleeps): old captures go, and the hourly summary.
    std::thread::spawn(|| loop {
        cleanup();
        main_thread::run(summarize);
        std::thread::sleep(Duration::from_secs(300));
    });
    publish();
}

/// A tab's page finished loading (pages.rs): captured a moment later, when it is the visible tab.
pub fn page_loaded(tab: TabId) {
    if capturing() {
        crate::engine::run_after(Duration::from_secs(2), move || crate::main_thread::run(move || capture(tab)));
    }
}

/// Capture the page of `tab` when it is the one on screen (Kite in front) and nothing rules it out (main thread).
fn capture(tab: TabId) {
    let mtm = objc2::MainThreadMarker::new().unwrap();
    if !capturing() || kite_mcp::is_verifying(tab) || crate::private::is_private(tab) || !objc2_app_kit::NSApp(mtm).isActive() {
        return;
    }
    if crate::tabs::with(|t| t.active_id()).flatten() != Some(tab) || skip_profiles().contains(&crate::profiles::of_tab(tab)) {
        return;
    }
    // A sleeping tab has no browser; asking its CDP would wake it.
    let Some(browser) = crate::tabs::with(|t| t.browser(tab)).flatten() else { return };
    let Some(frame) = browser.main_frame() else { return };
    if !allowed_url(&cef::CefString::from(&frame.url()).to_string()) {
        return;
    }
    std::thread::spawn(move || {
        let page = match kite_automation::Page::new(&TabCdp { tab }).capture() {
            Ok(Some(page)) => page,
            Ok(None) => return, // a password field in use
            Err(e) => return eprintln!("kite: awareness: tab {tab}: {e:#}"),
        };
        // The page may have moved on, or capture been switched off, while it was read.
        if !capturing() || kite_mcp::is_verifying(tab) || !allowed_url(&page.url) {
            return;
        }
        // Saved passwords never reach kite.db (a "show password" page, a password in the page's text).
        let title = crate::vault::scrub_url(&page.url, page.title);
        let text = crate::vault::scrub_url(&page.url, page.text);
        if store_glue::with(|s| s.add_capture("page", &page.url, &title, &text)).flatten().is_some() {
            main_thread::run(publish);
        }
    });
}

// --- Desktop apps (macOS Accessibility). ---

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> *const c_void;
    fn AXUIElementCopyAttributeValue(element: *const c_void, attribute: *const c_void, value: *mut *const c_void) -> i32;
    fn CFRelease(cf: *const c_void);
}

fn trusted() -> bool {
    crate::computer_mac::accessibility()
}

/// "granted", "denied" (asked, not given) or "not_asked".
fn accessibility() -> &'static str {
    if trusted() {
        "granted"
    } else if prefs::get("awareness_ax_asked").as_bool() == Some(true) {
        "denied"
    } else {
        "not_asked"
    }
}

/// macOS's own prompt, which leads to System Settings.
fn request_accessibility() {
    prefs::set("awareness_ax_asked", json!(true));
    crate::computer_mac::ask_accessibility();
}

fn open_accessibility_settings() {
    let _ = std::process::Command::new("open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility").spawn();
}

/// The frontmost app's name and its focused window's title ("" when it has none). None: Kite itself, or no app.
fn frontmost() -> Option<(String, String)> {
    unsafe {
        let workspace: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
        let app: Option<Retained<AnyObject>> = msg_send![&*workspace, frontmostApplication];
        let app = app?;
        let pid: i32 = msg_send![&*app, processIdentifier];
        if pid as u32 == std::process::id() {
            return None; // the browser capture covers Kite
        }
        let name: Option<Retained<NSString>> = msg_send![&*app, localizedName];
        let name = name?.to_string();
        let element = AXUIElementCreateApplication(pid);
        if element.is_null() {
            return Some((name, String::new()));
        }
        let title = copy_attribute(element, "AXFocusedWindow").map_or(String::new(), |window| {
            let title = copy_title(window);
            CFRelease(window);
            title
        });
        CFRelease(element);
        Some((name, title))
    }
}

/// `element`'s attribute value (retained; the caller releases it).
unsafe fn copy_attribute(element: *const c_void, attribute: &str) -> Option<*const c_void> {
    let attribute = NSString::from_str(attribute);
    let mut value: *const c_void = std::ptr::null();
    let error = unsafe { AXUIElementCopyAttributeValue(element, Retained::as_ptr(&attribute) as *const c_void, &mut value) };
    (error == 0 && !value.is_null()).then_some(value)
}

unsafe fn copy_title(window: *const c_void) -> String {
    let Some(value) = (unsafe { copy_attribute(window, "AXTitle") }) else { return String::new() };
    let object = unsafe { &*(value as *const AnyObject) };
    let title = object.downcast_ref::<NSString>().map(|s| s.to_string()).unwrap_or_default();
    unsafe { CFRelease(value) };
    title
}

/// Every 30 s (worker thread): the frontmost app and window title, when desktop capture is on and allowed.
fn capture_app() {
    static LAST: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);
    if !capturing() || !desktop() || crate::secure_target::any() {
        return;
    }
    let ok = trusted();
    if LAST.lock().unwrap().replace(ok) != Some(ok) {
        main_thread::run(publish); // the permission changed in System Settings
    }
    let Some((app, title)) = objc2::rc::autoreleasepool(|_| frontmost()).filter(|_| ok) else { return };
    let title = if BROWSERS.contains(&app.as_str()) { String::new() } else { title };
    // Switched off while the Accessibility calls ran: nothing is kept.
    if SKIP_APPS.contains(&app.as_str()) || !capturing() || !desktop() || crate::secure_target::any() {
        return;
    }
    if store_glue::with(|s| s.add_capture("app", &app, &title, "")).flatten().is_some() {
        main_thread::run(publish);
    }
}

// --- The hourly summary and retention. ---

/// "HH:MM" in the Mac's time zone.
fn local_time(t: i64) -> String {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
}

/// The local midnight that started the day of `t`.
fn local_midnight(t: i64) -> i64 {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    tm.tm_hour = 0;
    tm.tm_min = 0;
    tm.tm_sec = 0;
    unsafe { libc::mktime(&mut tm) }
}

/// Every 5 minutes (main thread): once an hour has passed since the last summary, the cheapest agent turns its
/// captures into a line or two of `episodic/<day>.md`. Needs memory and AI on.
fn summarize() {
    let upto = prefs::get("awareness_summarized_upto").as_i64().unwrap_or(0);
    let to = now();
    if !enabled() || !summary() || !memory::enabled() || !ai::enabled() || to - upto < HOUR {
        return;
    }
    let agents = agent_runner::one_shot_agents();
    if agents.is_empty() {
        return;
    }
    prefs::set("awareness_summarized_upto", json!(to));
    let from = upto.max(to - DAY);
    let Some(Some(prompt)) = store_glue::with(|s| s.captures_summary_prompt(from, to)) else { return };
    std::thread::spawn(move || match page_summary::one_shot_any(&agents, &prompt).map(|(reply, by)| {
        if let Some(by) = by {
            eprintln!("kite: awareness: summary by {by}");
        }
        reply
    }) {
        // Switched off while the model worked: the reply is dropped.
        Ok(_) if !enabled() || !summary() || !memory::enabled() => {}
        Ok(reply) => {
            let day = memory::local_date(from);
            if store_glue::with(|s| s.captures_summary_apply(&memory::dir(), &day, &local_time(from), &reply)) == Some(true) {
                main_thread::run(memory::publish);
            }
        }
        Err(e) => eprintln!("kite: awareness: summary: {e:#}"),
    });
}

/// Raw captures older than the retention go (at launch, every 24 h, and when the retention changes).
fn cleanup() {
    if store_glue::with(|s| s.delete_captures_before(now() - retention() * DAY)).unwrap_or(0) > 0 {
        main_thread::run(publish);
    }
}

// --- What agents read (kite-mcp `history_search` / `history_read`, through memory::KiteMemory). ---

/// Captures (while awareness is on) and browsing history matching `query`, at or after `since`.
pub fn history_search(query: &str, since: i64) -> anyhow::Result<Vec<Json>> {
    let mut out = Vec::new();
    if enabled() {
        for h in store_glue::with(|s| s.search_captures(query, since, 20)).unwrap_or_default() {
            let (title, snippet) = (crate::vault::scrub_url(&h.url, h.title), crate::vault::scrub_url(&h.url, h.snippet));
            out.push(json!({"id": h.id, "kind": h.kind, "title": title, "url": h.url, "at": h.at, "snippet": snippet}));
        }
    }
    let visits = store_glue::with(|s| s.search_history(query, 200)).ok_or_else(|| anyhow::anyhow!("history search failed"))?;
    for v in visits.into_iter().filter(|v| v.visited_at >= since).take(20) {
        out.push(json!({"kind": "visit", "title": v.title, "url": v.url, "at": v.visited_at}));
    }
    Ok(out)
}

pub fn history_read(id: i64) -> anyhow::Result<Json> {
    anyhow::ensure!(enabled(), "Context awareness is off (Settings > Memory > Awareness)");
    let c = store_glue::with(|s| s.capture(id)).flatten().ok_or_else(|| anyhow::anyhow!("no capture {id}"))?;
    // Captured before the login was saved: masked now.
    let (title, text) = (crate::vault::scrub_url(&c.url, c.title), crate::vault::scrub_url(&c.url, c.text));
    Ok(json!({"kind": c.kind, "url": c.url, "title": title, "at": c.at, "text": text}))
}

// --- Settings. ---

pub const ACTIONS: &[&str] = &[
    "set_awareness",
    "pause_awareness",
    "set_awareness_desktop",
    "request_accessibility",
    "open_accessibility_settings",
    "set_awareness_summary",
    "set_awareness_retention",
    "set_awareness_blocklist",
    "set_awareness_profile",
    "delete_all_captures",
];

/// A UI action (contract.luau "Context awareness"). False: not one of them.
pub fn invoke(name: &str, arg: &Json) -> bool {
    match name {
        "set_awareness" => {
            let on = arg.as_bool().unwrap_or(false);
            prefs::set("awareness", json!(on));
            prefs::set("awareness_paused_until", json!(0));
            if on {
                // The first summary covers what is captured from now on.
                prefs::set("awareness_summarized_upto", json!(now()));
            }
        }
        "pause_awareness" => {
            let secs = arg.as_f64().unwrap_or(0.0) as i64;
            prefs::set("awareness_paused_until", json!(if secs > 0 { now() + secs } else { 0 }));
        }
        "set_awareness_desktop" => {
            let on = arg.as_bool().unwrap_or(false);
            prefs::set("awareness_desktop", json!(on));
        }
        "request_accessibility" => request_accessibility(),
        "open_accessibility_settings" => open_accessibility_settings(),
        "set_awareness_summary" => prefs::set("awareness_summary", json!(arg.as_bool().unwrap_or(false))),
        "set_awareness_retention" => {
            let days = Some(arg.as_f64().unwrap_or(7.0) as i64).filter(|d| [1, 7, 30].contains(d)).unwrap_or(7);
            prefs::set("awareness_retention", json!(days));
            cleanup();
        }
        "set_awareness_blocklist" => {
            let list: Vec<String> =
                arg.as_array().into_iter().flatten().filter_map(|v| v.as_str()).map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect();
            prefs::set("awareness_blocklist", json!(list));
        }
        "set_awareness_profile" => {
            let profile = arg["profile"].as_str().unwrap_or("").to_string();
            let mut skip = skip_profiles();
            skip.retain(|p| *p != profile);
            if arg["capture"].as_bool() == Some(false) && !profile.is_empty() {
                skip.push(profile);
            }
            prefs::set("awareness_skip_profiles", json!(skip));
        }
        "delete_all_captures" => {
            store_glue::with(|s| s.delete_all_captures());
        }
        _ => return false,
    }
    publish();
    true
}

/// `kite.awareness` (main thread).
pub fn publish() {
    let (today, bytes) = store_glue::with(|s| s.capture_stats(local_midnight(now()))).unwrap_or((0, 0));
    agent_runner::set_shared(
        "kite.awareness",
        json!({
            "enabled": enabled(),
            "paused_until": paused_until(),
            "desktop": desktop(),
            "accessibility": accessibility(),
            "summary": summary(),
            "retention": retention(),
            "blocklist": blocklist(),
            "skip_profiles": skip_profiles(),
            "today": today,
            "bytes": bytes,
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_times() {
        let t = 1_796_472_000; // 2026-12-05 12:00 UTC
        let m = local_midnight(t);
        assert!(m <= t && t - m < DAY, "{m}");
        assert_eq!(local_time(m), "00:00");
        assert_eq!(local_time(t).len(), 5);
    }
}
