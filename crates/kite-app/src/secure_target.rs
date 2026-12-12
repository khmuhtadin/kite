//! Native, one-use private field capability. Only the broker can ask for one;
//! normal CDP, selection actions and recording are disabled BEFORE any prompt.
use crate::{
    cdp, main_thread, profiles,
    secure_input::Guard,
    tabs::{self, TabId},
};
use anyhow::{ensure, Context, Result};
use cef::*;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, LazyLock, Mutex,
    },
    time::{Duration, Instant},
};

const STALE: &str = "Private step unavailable or changed. Finish manually in a fresh tab.";
const GMAIL: &str = "https://mail.google.com";
const TTL: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum FieldKind {
    Password,
    ApiKey,
    Otp,
}

static SHIELDS: LazyLock<Mutex<HashMap<TabId, Arc<Shield>>>> = LazyLock::new(Mutex::default);
static SCRIPTED: LazyLock<Mutex<HashSet<TabId>>> = LazyLock::new(Mutex::default);
// Never overlap native app input/preview with securing a tab.
static COMPUTER: std::sync::RwLock<()> = std::sync::RwLock::new(());

pub fn exclusive_ui() -> Result<impl Drop> {
    COMPUTER.try_write().map_err(|_| anyhow::anyhow!(STALE))
}

pub fn computer_access() -> Result<impl Drop> {
    let permit = COMPUTER.try_read().map_err(|_| anyhow::anyhow!(STALE))?;
    ensure!(!any(), "Close private input tabs before using computer tools.");
    Ok(permit)
}

pub fn any() -> bool {
    !SHIELDS.lock().unwrap().is_empty()
}
pub fn protected(tab: TabId) -> bool {
    SHIELDS.lock().unwrap().contains_key(&tab)
}
pub fn scripted(tab: TabId) {
    SCRIPTED.lock().unwrap().insert(tab);
}

fn shield(tab: TabId) -> Option<Arc<Shield>> {
    SHIELDS.lock().unwrap().get(&tab).cloned()
}

struct Shield {
    _lease: kite_mcp::SecureLease,
    tab: TabId,
    profile: String,
    destination: Option<TabId>, // only a new, protected Gmail source has a destination
    expires: Instant,
    cancelled: AtomicBool,
    // Native menu opening pins the message; native command commits exactly once.
    menu: Mutex<Option<Page>>,
    selected: Mutex<Option<Page>>,
}

impl Shield {
    fn live(&self) -> bool {
        !self.cancelled.load(Ordering::Acquire)
            && Instant::now() < self.expires
            && profiles::of_tab(self.tab) == self.profile
            && !crate::private::is_private(self.tab)
    }
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

pub fn invalidate(tab: TabId) {
    if let Some(s) = shield(tab) {
        s.cancel();
    }
}

/// Called when the tab was removed, not when it merely went to the background.
pub fn closed(tab: TabId) {
    SCRIPTED.lock().unwrap().remove(&tab);
    if let Some(s) = SHIELDS.lock().unwrap().remove(&tab) {
        s.cancel();
    }
}

pub fn selected(tab: TabId) {
    let shields = SHIELDS.lock().unwrap();
    let destination = shields.get(&tab).and_then(|s| s.destination).unwrap_or(tab);
    for s in shields.values() {
        if s.destination.unwrap_or(s.tab) != destination {
            s.cancel();
        }
    }
}

/// Navigation/redirect/frame swap cancels a grant. Only the protected mail
/// picker may navigate before selection, and only inside the approved origin.
pub fn navigating(tab: TabId, url: &str) -> bool {
    let Some(s) = shield(tab) else { return true };
    if s.destination.is_none() {
        s.cancel();
        return true; // Never block the destination site's own navigation.
    }
    s.menu.lock().unwrap().take();
    if !gmail_page(url) || s.selected.lock().unwrap().is_some() {
        s.cancel();
        return false;
    }
    true
}

pub fn display_origin(url: &str) -> String {
    origin(url).unwrap_or_default()
}

fn origin(url: &str) -> Option<String> {
    // CEF has already canonicalized the URL. Require an exact round-trip of
    // the full authority, including nonstandard ports; no userinfo/escapes.
    let uri: ureq::http::Uri = url.parse().ok()?;
    let a = uri.authority()?;
    let domain = a.host();
    if uri.scheme_str() != Some("https")
        || a.as_str().contains(['@', '%', '*', '\\'])
        || domain.is_empty()
        || !domain.is_ascii()
        || domain.ends_with('.')
    {
        return None;
    }
    let expected = match a.port_u16() {
        Some(443) | None => format!("https://{domain}"),
        Some(0) => return None,
        Some(port) => format!("https://{domain}:{port}"),
    };
    url.strip_prefix(&expected)?.starts_with('/').then_some(expected)
}

fn gmail_page(url: &str) -> bool {
    origin(url).as_deref() == Some(GMAIL) && url.starts_with("https://mail.google.com/mail/")
}

fn message(url: &str) -> bool {
    let Some((base, hash)) = url.split_once('#') else {
        return false;
    };
    let Some(account) = base.strip_prefix("https://mail.google.com/mail/u/").and_then(|v| v.strip_suffix('/')) else {
        return false;
    };
    let Some((folder, id)) = hash.split_once('/') else {
        return false;
    };
    !account.is_empty()
        && account.bytes().all(|b| b.is_ascii_digit())
        && matches!(folder, "inbox" | "all")
        && (12..=128).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn code_only(code: &str) -> bool {
    (6..=8).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_digit())
}

#[derive(Clone, PartialEq, Eq)]
struct Page {
    browser: i32,
    frame: String,
    url: String,
}

/// CEF and the actual per-profile request context, never page-supplied metadata.
fn native_page(browser: &Browser, profile: &str) -> Option<Page> {
    let frame = browser.main_frame()?;
    let host = browser.host()?;
    let mut expected = profiles::request_context_of(profile)?;
    let url = CefString::from(&frame.url()).to_string();
    let frame_id = CefString::from(&frame.identifier()).to_string();
    if browser.is_valid() != 1
        || browser.is_loading() != 0
        || frame.is_valid() != 1
        || frame.is_main() != 1
        || host.has_dev_tools() != 0
        || frame_id.is_empty()
        || host.request_context()?.is_same(Some(&mut expected)) != 1
        || origin(&url).is_none()
    {
        return None;
    }
    Some(Page { browser: browser.identifier(), frame: frame_id, url })
}

fn current(s: &Shield) -> Option<Page> {
    if !s.live() || !crate::extensions::clean_launch() || crate::dialogs::open_dialog(s.tab).is_some() {
        return None;
    }
    let b = tabs::with(|t| t.browser(s.tab)).flatten()?;
    native_page(&b, &s.profile)
}

fn on_main<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    let (send, recv) = mpsc::channel();
    let start = Instant::now();
    main_thread::run(move || {
        if start.elapsed() < Duration::from_secs(5) {
            let _ = send.send(f());
        }
    });
    recv.recv_timeout(Duration::from_secs(6)).map_err(|_| anyhow::anyhow!(STALE))?
}

fn reserve(tab: TabId, profile: String, destination: Option<TabId>, expires: Instant) -> Result<Arc<Shield>> {
    ensure!(crate::extensions::clean_launch(), "Restart Kite without third-party extensions, or complete this step manually.");
    ensure!(
        std::env::var_os("KITE_DEBUG").is_none()
            && !SCRIPTED.lock().unwrap().contains(&tab)
            && !crate::private::is_private(tab)
            && profiles::of_tab(tab) == profile,
        STALE
    );
    let _exclusive = exclusive_ui()?;
    let s = Arc::new(Shield {
        _lease: kite_mcp::secure_lease(tab)?,
        tab,
        profile,
        destination,
        expires,
        cancelled: AtomicBool::new(false),
        menu: Mutex::default(),
        selected: Mutex::default(),
    });
    SHIELDS.lock().unwrap().insert(tab, s.clone());
    Ok(s)
}

pub struct Target {
    s: Arc<Shield>,
    page: Page,
    origin: String,
    kind: FieldKind,
    object: String,
    sticky: bool,
}

impl Target {
    pub fn tab(&self) -> TabId {
        self.s.tab
    }
    pub fn profile(&self) -> &str {
        &self.s.profile
    }
    pub fn origin(&self) -> &str {
        &self.origin
    }
    pub fn live(&self) -> bool {
        self.s.live()
    }

    fn call(&self, method: &str, params: Value, guard: Option<Guard>) -> Result<Value> {
        let s = self.s.clone();
        let page = self.page.clone();
        let otp = self.kind == FieldKind::Otp && guard.is_some();
        cdp::TabCdp { tab: self.tab() }
            .secure(method, params, move || {
                if current(&s).as_ref() != Some(&page) || tabs::with(|t| t.secure_active(s.tab)) != Some(true) {
                    return false;
                }
                if otp {
                    let source = SHIELDS.lock().unwrap().values().find(|a| a.destination == Some(s.tab)).cloned();
                    if !source.is_some_and(|src| {
                        let selected = src.selected.lock().unwrap().clone();
                        selected.is_some() && current(&src) == selected && src.live()
                    }) {
                        return false;
                    }
                }
                s.live() && guard.as_ref().is_none_or(Guard::live)
            })
            .map_err(|_| anyhow::anyhow!(STALE))
    }

    fn field(&self, value: Option<&str>, guard: Option<Guard>) -> Result<()> {
        let kind = match self.kind {
            FieldKind::Password => "password",
            FieldKind::ApiKey => "api",
            FieldKind::Otp => "otp",
        };
        // A stalled renderer may consume a command long after the UI sent
        // it. Reject it in the isolated world too, never queue a retry.
        let remaining = guard
            .as_ref()
            .map_or(Duration::ZERO, Guard::remaining)
            .min(self.s.expires.saturating_duration_since(Instant::now()))
            .min(Duration::from_secs(2));
        let until = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).context(STALE)? + remaining).as_millis() as u64;
        let reply = self.call(
            "Runtime.callFunctionOn",
            json!({
                "objectId": self.object,
                "functionDeclaration": "function(k,u,o,v,t) { return this(k,u,o,v,t); }",
                "arguments": [{"value":kind}, {"value":self.page.url}, {"value":self.origin}, {"value":value}, {"value":until}],
                "silent":true, "returnByValue":true, "userGesture":false
            }),
            guard,
        )?;
        ensure!(reply.get("exceptionDetails").is_none() && reply["result"]["value"] == true, STALE);
        Ok(())
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        self.s.cancel();
        let s = self.s.clone();
        let sticky = self.sticky;
        let object = std::mem::take(&mut self.object);
        main_thread::run(move || {
            if !shield(s.tab).is_some_and(|p| Arc::ptr_eq(&s, &p)) {
                return;
            }
            if !object.is_empty() {
                cdp::post(s.tab, "Runtime.releaseObject", json!({"objectId": object}));
            }
            // Any dispatched insertion, even an uncertain timeout, remains
            // invisible to agents until the user closes the tab.
            if !sticky {
                SHIELDS.lock().unwrap().remove(&s.tab);
                drop(s);
                tabs::with(|t| t.publish());
            }
        });
    }
}

pub fn pin(tab: TabId, kind: FieldKind) -> Result<Target> {
    let mut target = on_main(move || {
        let profile = profiles::of_tab(tab);
        ensure!(tabs::with(|t| t.secure_active(tab)) == Some(true), STALE);
        let b = tabs::with(|t| t.browser(tab)).flatten().context(STALE)?;
        let page = native_page(&b, &profile).context(STALE)?;
        let origin = origin(&page.url).context(STALE)?;
        ensure!(origin != GMAIL && !crate::activity::casting(tab) && !crate::activity::open(), STALE);
        let s = reserve(tab, profile, None, Instant::now() + TTL)?;
        let target = Target { s, page, origin, kind, object: String::new(), sticky: false };
        cdp::isolate(tab);
        tabs::with(|t| t.shield(tab));
        Ok(target)
    })?;
    let tree = target.call("Page.getFrameTree", json!({}), None)?;
    let frame = &tree["frameTree"]["frame"];
    ensure!(
        frame["securityOrigin"] == target.origin && frame["loaderId"].as_str().is_some_and(|s| !s.is_empty()) && frame.get("parentId").is_none(),
        STALE
    );
    let world = target.call("Page.createIsolatedWorld", json!({"frameId": frame["id"].as_str().context(STALE)?}), None)?;
    let result = target.call(
        "Runtime.evaluate",
        json!({
            "expression":include_str!("secure_field.js"), "contextId": world["executionContextId"].as_i64().context(STALE)?,
            "silent":true, "returnByValue":false, "userGesture":false
        }),
        None,
    )?;
    ensure!(result.get("exceptionDetails").is_none() && result["result"]["type"] == "function", STALE);
    target.object = result["result"]["objectId"].as_str().context(STALE)?.to_owned();
    target.field(None, None)?;
    Ok(target)
}

pub fn revalidate(target: &Target) -> bool {
    target.live() && target.field(None, None).is_ok()
}

pub fn insert(mut target: Target, secret: &str, guard: Guard) -> Result<()> {
    ensure!(!secret.is_empty() && secret.len() <= 16_384 && guard.live() && target.live(), STALE);
    if target.kind == FieldKind::Otp {
        ensure!(code_only(secret), STALE);
        let s = target.s.clone();
        let check = guard.clone();
        on_main(move || {
            let active = tabs::with(|t| t.active_id()).flatten().context(STALE)?;
            ensure!(
                s.live() && check.live() && (active == s.tab || shield(active).is_some_and(|a| a.destination == Some(s.tab) && a.live())),
                STALE
            );
            if active != s.tab {
                tabs::with(|t| t.select(s.tab));
            }
            Ok(())
        })?;
    }
    ensure!(guard.live() && revalidate(&target), STALE);
    target.sticky = true;
    target.field(Some(secret), Some(guard))
}

pub struct GmailSource(Arc<Shield>);

impl GmailSource {
    pub fn tab(&self) -> TabId {
        self.0.tab
    }
    pub fn profile(&self) -> &str {
        &self.0.profile
    }
    pub fn origin(&self) -> &str {
        GMAIL
    }
    pub fn open(&self) -> bool {
        self.0.live() && self.0.destination.and_then(shield).is_some_and(|s| s.live())
    }
    pub fn live(&self) -> bool {
        self.open() && self.0.selected.lock().unwrap().is_some()
    }
}

impl Drop for GmailSource {
    fn drop(&mut self) {
        self.0.cancel();
        let tab = self.tab();
        main_thread::run(move || {
            tabs::with(|t| t.close(tab));
        });
    }
}

/// Only after the user chooses Open Gmail in the native broker.
pub fn open_gmail(destination: &Target) -> Result<GmailSource> {
    ensure!(destination.kind == FieldKind::Otp && revalidate(destination), STALE);
    let dest = destination.s.clone();
    on_main(move || {
        ensure!(
            dest.live()
                && tabs::with(|t| t.secure_active(dest.tab)) == Some(true)
                && !SHIELDS.lock().unwrap().values().any(|s| s.destination == Some(dest.tab)),
            STALE
        );
        let tab = tabs::next_id();
        profiles::set_tab(tab, &dest.profile);
        let s = match reserve(tab, dest.profile.clone(), Some(dest.tab), dest.expires) {
            Ok(s) => s,
            Err(e) => {
                profiles::forget_tab(tab);
                return Err(e);
            }
        };
        let source = GmailSource(s);
        tabs::with(|t| t.open(tab, "https://mail.google.com/mail/"));
        if tabs::with(|t| t.browser(tab)).flatten().is_none() {
            profiles::forget_tab(tab);
            closed(tab);
            anyhow::bail!(STALE);
        }
        ensure!(source.open(), STALE);
        Ok(source)
    })
}

// CEF callbacks: do not borrow the tab model or open a modal while inside CEF.
fn mail_page(tab: TabId, browser: &Browser, frame: &Frame) -> Option<(Arc<Shield>, Page)> {
    let s = shield(tab)?;
    if !s.live() || !shield(s.destination?)?.live() || frame.is_main() != 1 || frame.is_valid() != 1 || s.selected.lock().unwrap().is_some() {
        return None;
    }
    let page = native_page(browser, &s.profile)?;
    if !message(&page.url)
        || CefString::from(&frame.url()).to_string() != page.url
        || CefString::from(&frame.identifier()).to_string() != page.frame
    {
        return None;
    }
    Some((s, page))
}

pub fn arm_menu(tab: TabId, browser: &Browser, frame: &Frame) -> bool {
    let Some((s, page)) = mail_page(tab, browser, frame) else {
        return false;
    };
    *s.menu.lock().unwrap() = Some(page);
    true
}

pub fn choose(tab: TabId, browser: &Browser, frame: &Frame, params: &ContextMenuParams) {
    let Some((s, page)) = mail_page(tab, browser, frame) else {
        return;
    };
    if s.menu.lock().unwrap().take().as_ref() != Some(&page) || params.is_editable() != 0 {
        return;
    }
    let code = zeroize::Zeroizing::new(CefString::from(&params.selection_text()).to_string());
    if !code_only(&code) {
        return;
    }
    *s.selected.lock().unwrap() = Some(page.clone());
    main_thread::run(move || {
        if current(&s).as_ref() == Some(&page)
            && tabs::with(|t| t.secure_active(tab)) == Some(true)
            && s.destination.and_then(shield).is_some_and(|d| d.live())
        {
            crate::secure_input::offer_code(tab, &code);
        } else {
            s.cancel();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_https_and_message_only() {
        assert_eq!(origin("https://example.test:9443/path?x=a#b").as_deref(), Some("https://example.test:9443"));
        for url in ["https://user@example.test/", "http://example.test/", "https://example.test:99999/", "https://x%40y/"] {
            assert!(origin(url).is_none());
        }
        assert!(message("https://mail.google.com/mail/u/0/#inbox/Abc0123456789012"));
        for url in [
            "https://mail.google.com.example/mail/u/0/#inbox/Abc0123456789012",
            "https://mail.google.com/mail/u/0/#inbox",
            "https://mail.google.com/mail/u/0/#drafts/Abc0123456789012",
            "https://mail.google.com/mail/u/0/#inbox/Abc0123456789012/other",
        ] {
            assert!(!message(url));
        }
        assert!(code_only("012345"));
        for invalid in ["12345", " 012345", "123456789", "code:123456", "１２３４５６"] {
            assert!(!code_only(invalid));
        }
    }
}
