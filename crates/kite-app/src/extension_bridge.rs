//! What Chrome extensions need from the browser window Kite doesn't have (extensions.rs loads them).
//!
//! Kite's pages are windowless browsers, so Chromium's extension API finds no browser window: `chrome.tabs.query`
//! finds no tab, `chrome.windows.*` no window, `tabs.create` and `windows.create` fail, and `tabs.captureVisibleTab`
//! has nothing to capture. BRIDGE_JS stands in for those, in the extension pages Kite opens (`go`) and in every
//! extension's service worker (extensions.rs writes it into the extension's folder, ahead of its own worker). Tabs
//! come from the pages Kite's own extension has seen. Capture is a separate, narrower capability: a user-opened
//! popup can capture its original page only. A background worker has no provable Kite tab, so it cannot capture.
use crate::{cdp, main_thread, tabs, tabs::TabId};
use cef::{CefString, ImplBrowser, ImplBrowserHost, ImplFrame, ImplRequestContext};
use serde_json::{json, Value as Json};
use std::{cell::RefCell, io::Read, sync::{atomic::AtomicUsize, Arc}};

mod capture;
use capture::Page;

static CAPTURES: AtomicUsize = AtomicUsize::new(0);

pub const BINDING: &str = "kiteExtension";
pub const BRIDGE_JS: &str = r#"(() => {
  if (location.protocol !== 'chrome-extension:' || globalThis.kiteBridge) return;
  // Only the exact popup document gets a capture capability. The copy in service workers is always null.
  const capture = /*KITE_CAPTURE*/ null;
  const kite = (m) => globalThis.kiteExtension?.(JSON.stringify(m));
  const answer = (made, done) => {
    if (done) made.then(done);
    return made;
  };
  // The extension API may not be there yet when this runs: then again as a page's own scripts start, or soon in a
  // worker.
  const patch = () => {
    if (!globalThis.chrome || !chrome.tabs) return false;
    globalThis.kiteBridge = true;
    const win = { id: 1, focused: true, top: 0, left: 0, width: 1280, height: 800, incognito: false, type: 'normal', state: 'normal', alwaysOnTop: false };
    // Only a page opens tabs (a click in it). Workers open their welcome pages at every launch (Chromium installs
    // Kite's extensions anew each time), and a burst of tabs opening at launch crashes Chromium.
    const open = (url) => globalThis.document && kite({ open: new URL(url || 'about:blank', location.href).href });

    const create = chrome.tabs.create.bind(chrome.tabs);
    chrome.tabs.create = (o, done) => answer(create(o).catch(() => {
      open(o && o.url);
      return { id: -1, index: 0, windowId: win.id, active: true, url: o && o.url };
    }), done);

    const seen = () => new Promise((ok) => {
      chrome.runtime.sendMessage('gddehpaoaoiijmbgbohbddgekdfaobgd', { kite: 'tabs' }, (r) => {
        void chrome.runtime.lastError;
        ok(r || { active: null, tabs: [] });
      });
    });
    const fits = (url, pattern) => pattern === '<all_urls>'
      || new RegExp('^' + pattern.replace(/[.+?^${}()|[\]\\]/g, '\\$&').replace(/\*/g, '.*') + '$').test(url);
    const wanted = (t, q) => {
      for (const k of ['active', 'highlighted', 'status', 'pinned', 'title', 'index']) {
        if (q[k] !== undefined && q[k] !== t[k]) return false;
      }
      if (q.windowId !== undefined && q.windowId !== win.id && q.windowId !== -2) return false;
      if (q.url) return [].concat(q.url).some((p) => fits(t.url || '', p));
      return true;
    };
    const query = chrome.tabs.query.bind(chrome.tabs);
    chrome.tabs.query = (q, done) => {
      q = q || {};
      return answer(query(q).then(async (tabs) => {
        if (tabs.length) return tabs;
        const s = await seen();
        const all = await Promise.all(s.tabs.map((id) => chrome.tabs.get(id).catch(() => null)));
        return all.filter(Boolean)
          .map((t, i) => ({ ...t, index: i, windowId: win.id, active: t.id === s.active, highlighted: t.id === s.active, selected: t.id === s.active }))
          .filter((t) => wanted(t, q));
      }), done);
    };

    // A picture of the page showing, taken by Kite.
    const shots = new Map();
    let next = 0;
    globalThis.kiteShot = (id, url) => {
      const pending = shots.get(id);
      if (!pending) return; // Late or duplicate reply after timeout.
      shots.delete(id);
      clearTimeout(pending.timer);
      pending.ok(url || undefined);
    };
    chrome.tabs.captureVisibleTab = (a, b, c) => {
      const done = [a, b, c].find((x) => typeof x === 'function');
      const o = [a, b].find((x) => x && typeof x === 'object') || {};
      return answer(new Promise((ok) => {
        if (!capture || !globalThis.kitePopup || !globalThis.kiteExtension || shots.size >= 4) return ok(undefined);
        const id = ++next;
        const timer = setTimeout(() => globalThis.kiteShot(id), 40000);
        shots.set(id, {ok, timer});
        try {
          kite({ shot: id, capture, format: o.format || 'jpeg', quality: o.quality });
        } catch {
          globalThis.kiteShot(id);
        }
      }), done);
    };

    // A popup is not in a tab (Bitwarden, for one, sizes itself only when it knows that), and closes itself.
    if (globalThis.kitePopup) {
      chrome.tabs.getCurrent = (done) => answer(Promise.resolve(undefined), done);
      window.close = () => kite({ close: true });
    }

    if (chrome.windows) {
      const one = (o) => o && o.populate ? chrome.tabs.query({}).then((tabs) => ({ ...win, tabs })) : Promise.resolve({ ...win });
      chrome.windows.getCurrent = (o, done) => typeof o === 'function' ? answer(one(), o) : answer(one(o), done);
      chrome.windows.getLastFocused = chrome.windows.getCurrent;
      chrome.windows.get = (id, o, done) => typeof o === 'function' ? answer(one(), o) : answer(one(o), done);
      chrome.windows.getAll = (o, done) => typeof o === 'function' ? answer(one().then((w) => [w]), o) : answer(one(o).then((w) => [w]), done);
      const make = chrome.windows.create.bind(chrome.windows);
      chrome.windows.create = (o, done) => answer(make(o).catch(() => {
        [].concat((o && o.url) || []).forEach(open);
        return { ...win };
      }), done);
    }
    return true;
  };
  let tries = 0;
  const again = () => patch() || (tries++ < 100 && setTimeout(again, 50));
  if (!patch()) globalThis.document ? document.addEventListener('readystatechange', patch, { once: true }) : again();
})()"#;

/// Take tab `tab` (opened blank) to extension page `url`, with BRIDGE_JS in place first.
pub fn go(tab: TabId, url: String, popup: bool) {
    use kite_automation::Cdp;
    let capture = if popup { issue(tab, &url) } else { None };
    let bridge = BRIDGE_JS.replacen("/*KITE_CAPTURE*/ null", &json!(capture).to_string(), 1);
    let script = format!("if (globalThis === top && location.href === {}) {{ globalThis.kitePopup = {popup};\n{bridge} }}", json!(url));
    let spawned = std::thread::Builder::new().spawn(move || {
        let cdp = cdp::TabCdp { tab };
        // Start-up scripts only run with the Page domain on.
        let went = (|| {
            cdp.send("Page.enable", json!({}))?;
            cdp.send("Page.addScriptToEvaluateOnNewDocument", json!({"source": script}))?;
            cdp.send("Runtime.addBinding", json!({"name": BINDING}))?;
            cdp.send("Page.navigate", json!({"url": url}))
        })();
        if !matches!(went, Ok(ref result) if result["errorText"].as_str().unwrap_or_default().is_empty()) {
            failed(tab, popup);
        }
    });
    if spawned.is_err() {
        failed(tab, popup);
    }
}

/// Replacing a popup cancels its in-flight navigation. Only a failure of the current one is actionable.
fn failed(tab: TabId, popup: bool) {
    main_thread::run(move || {
        let current = tabs::with(|t| {
            if popup && t.peek_id() != Some(tab) || t.browser(tab).is_none() {
                return false;
            }
            if popup {
                t.close_peek();
            }
            true
        });
        if current == Some(true) {
            crate::agent_runner::notice(json!({"text": "Could not open the extension page. Try again.", "kind": "error"}));
        }
    });
}

/// BINDING was called (main thread, under a CEF callback) by the extension page in tab `tab`.
pub fn called(tab: TabId, payload: &str, context: Option<i64>) {
    let Ok(m) = serde_json::from_str::<Json>(payload) else { return };
    if let Some(url) = m["open"].as_str() {
        open(tab, url);
    } else if m["close"] == true {
        main_thread::run(move || {
            tabs::with(|t| if t.peek_id() == Some(tab) { t.close_peek() });
        });
    } else if let (Some(id), Some(context)) = (m["shot"].as_i64(), context) {
        // Do not borrow Tabs while inside a CEF callback. The opener was bound before the popup navigated.
        let grant = GRANT.with(|g| g.borrow().clone());
        let Some(grant) = grant.filter(|g| g.popup == tab && m["capture"].as_str() == Some(g.key.as_str())) else { return };
        let reply = grant.clone();
        let respond = move |url| shot_reply(reply, context, id, url);
        let Some(permit) = crate::lifecycle::CapturePermit::acquire(&CAPTURES) else {
            return respond(None);
        };
        let send = respond.clone();
        if std::thread::Builder::new().spawn(move || {
            let _permit = permit;
            send(shot(grant, &m));
        }).is_err() {
            respond(None);
        }
    }
}

struct Grant {
    popup: TabId,
    browser: i32,
    url: String,
    page: Page,
    key: String,
}

thread_local! {
    static GRANT: RefCell<Option<Arc<Grant>>> = const { RefCell::new(None) };
}

/// An active tab moving away and back, a fresh document or a sleeping browser requires a fresh popup.
pub fn revoke(tab: TabId) {
    GRANT.with(|g| {
        g.borrow_mut().take_if(|g| g.popup == tab || g.page.tab == tab);
    });
}

pub fn revoke_profile(profile: &str) {
    GRANT.with(|g| {
        g.borrow_mut().take_if(|g| g.page.profile == profile);
    });
}

pub fn navigating(tab: TabId) {
    GRANT.with(|g| {
        g.borrow_mut().take_if(|g| g.page.tab == tab);
    });
}

/// The profile map alone defaults to "default" for missing ids. Require live CEF contexts as well.
fn page(popup: TabId) -> Option<(Page, i32, String)> {
    let (active, source, target) = tabs::with(|t| {
        let active = t.active_id()?;
        if t.peek_id() != Some(popup) || active == popup {
            return None;
        }
        Some((active, t.browser(popup)?, t.browser(active)?))
    }).flatten()?;
    if source.is_valid() != 1 || target.is_valid() != 1 || target.is_loading() != 0 {
        return None;
    }
    let profile = crate::profiles::of_tab(popup);
    let mut expected = crate::profiles::request_context_of(&profile)?;
    let same_context = source.host()?.request_context()?.is_same(Some(&mut expected)) == 1
        && target.host()?.request_context()?.is_same(Some(&mut expected)) == 1;
    let current = Page {
        tab: active,
        browser: target.identifier(),
        profile: crate::profiles::of_tab(active),
        url: CefString::from(&target.main_frame()?.url()).to_string(),
    };
    if !current.eligible(&profile, same_context, crate::private::is_private(active) || crate::private::is_private(popup),
                         kite_mcp::is_verifying(active) || kite_mcp::is_verifying(popup)) {
        return None;
    }
    Some((current, source.identifier(), CefString::from(&source.main_frame()?.url()).to_string()))
}

fn issue(popup: TabId, url: &str) -> Option<String> {
    GRANT.with(|g| g.borrow_mut().take());
    let (page, browser, _) = page(popup)?;
    let (extension, _) = url.strip_prefix("chrome-extension://")?.split_once('/')?;
    if !crate::extensions::capture_allowed(&page.profile, extension) {
        return None;
    }
    let mut bytes = [0u8; 24];
    std::fs::File::open("/dev/urandom").ok()?.read_exact(&mut bytes).ok()?;
    let key: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let grant = Grant { popup, browser, url: url.to_string(), page, key: key.clone() };
    GRANT.with(|g| *g.borrow_mut() = Some(Arc::new(grant)));
    Some(key)
}

fn valid(grant: &Arc<Grant>) -> bool {
    let Some((current, browser, url)) = page(grant.popup) else { return false };
    current == grant.page && browser == grant.browser && url == grant.url
        && GRANT.with(|g| g.borrow().as_ref().is_some_and(|live| Arc::ptr_eq(live, grant)))
}

/// A reply belongs to the requesting execution context, never a later document in the same popup.
fn shot_reply(grant: Arc<Grant>, context: i64, id: i64, url: Option<String>) {
    main_thread::run(move || {
        let url = url.filter(|_| valid(&grant));
        let expression = format!("globalThis.kiteShot?.({id}, {})", json!(url));
        cdp::post(grant.popup, "Runtime.evaluate", json!({"expression": expression, "contextId": context}));
    });
}

/// A tab for `url` (its own pages and the web), in the profile of the asking page `from`. The popup closes, as
/// Chrome's does when a tab opens.
fn open(from: TabId, url: &str) {
    let own = url.starts_with("chrome-extension://");
    if !own && !url.starts_with("https://") && !url.starts_with("http://") {
        return;
    }
    let url = url.to_string();
    let profile = crate::profiles::of_tab(from);
    main_thread::run(move || {
        tabs::with(|t| if t.peek_id() == Some(from) { t.close_peek() });
        if !own {
            return crate::profiles::open(&profile, &url);
        }
        let id = tabs::next_id();
        crate::profiles::set_tab(id, &profile);
        tabs::with(|t| t.open(id, "about:blank"));
        go(id, url, false);
    });
}

/// Never substitute whichever tab happens to be active when the worker or UI queue runs.
fn shot(grant: Arc<Grant>, m: &Json) -> Option<String> {
    let format = if m["format"] == "png" { "png" } else { "jpeg" };
    let mut params = json!({"format": format});
    if format == "jpeg" {
        params["quality"] = json!(m["quality"].as_i64().unwrap_or(92).clamp(0, 100));
    }
    let shot = cdp::TabCdp { tab: grant.page.tab }.capture_if(params, move || valid(&grant)).ok()?;
    shot["data"].as_str().map(|d| format!("data:image/{format};base64,{d}"))
}
