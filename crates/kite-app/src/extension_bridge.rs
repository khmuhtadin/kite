//! What Chrome extensions need from the browser window Kite doesn't have (extensions.rs loads them).
//!
//! Kite's pages are windowless browsers, so Chromium's extension API finds no browser window: `chrome.tabs.query`
//! finds no tab, `chrome.windows.*` no window, `tabs.create` and `windows.create` fail, and `tabs.captureVisibleTab`
//! has nothing to capture. BRIDGE_JS stands in for those, in the extension pages Kite opens (`go`) and in every
//! extension's service worker (`start`). Tabs come from the pages Kite's own extension has seen (extensions.rs
//! SEEN_JS), in one made-up window. What needs Kite calls BINDING in a page, and in a worker logs a `console.debug`
//! tagged WORKER_TAG (a binding in a worker crashes Chromium's browser process); cdp.rs hears both and `called`
//! answers.
use crate::{cdp, main_thread, tabs, tabs::TabId};
use serde_json::{json, Value as Json};
use std::{sync::Mutex, time::Duration};

pub const BINDING: &str = "kiteExtension";
pub const WORKER_TAG: &str = "kite-bridge";
pub const BRIDGE_JS: &str = r#"(() => {
  if (location.protocol !== 'chrome-extension:' || globalThis.kiteBridge) return;
  const kite = (m) => globalThis.kiteExtension ? kiteExtension(JSON.stringify(m)) : console.debug('kite-bridge', JSON.stringify(m));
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
    const open = (url) => kite({ open: new URL(url || 'about:blank', location.href).href });

    const create = chrome.tabs.create.bind(chrome.tabs);
    chrome.tabs.create = (o, done) => answer(create(o).catch(() => {
      open(o && o.url);
      return { id: -1, index: 0, windowId: win.id, active: true, url: o && o.url };
    }), done);

    const seen = () => new Promise((ok) => {
      chrome.runtime.sendMessage('ccekpglbhemaedednhnnpibgghppnegm', { kite: 'tabs' }, (r) => {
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
      shots.get(id)(url || undefined);
      shots.delete(id);
    };
    chrome.tabs.captureVisibleTab = (a, b, c) => {
      const done = [a, b, c].find((x) => typeof x === 'function');
      const o = [a, b].find((x) => x && typeof x === 'object') || {};
      return answer(new Promise((ok) => {
        next += 1;
        shots.set(next, ok);
        kite({ shot: next, format: o.format || 'jpeg', quality: o.quality });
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
    std::thread::spawn(move || {
        let cdp = cdp::TabCdp { tab };
        // Start-up scripts only run with the Page domain on.
        let went = (|| {
            cdp.send("Page.enable", json!({}))?;
            cdp.send("Page.addScriptToEvaluateOnNewDocument", json!({"source": format!("globalThis.kitePopup = {popup};\n{BRIDGE_JS}")}))?;
            cdp.send("Runtime.addBinding", json!({"name": BINDING}))?;
            cdp.send("Page.navigate", json!({"url": url}))
        })();
        if let Err(e) = went {
            eprintln!("kite: extension page {url}: {e:#}");
        }
    });
}

/// BINDING was called (main thread, under a CEF callback): from the extension page in tab `tab`, or from a service
/// worker attached through tab `tab` as DevTools `session`.
pub fn called(tab: TabId, session: Option<&str>, payload: &str) {
    let Ok(m) = serde_json::from_str::<Json>(payload) else { return };
    let session = session.map(str::to_string);
    if let Some(url) = m["open"].as_str() {
        open(tab, session.is_some(), url);
    } else if m["close"] == true {
        main_thread::run(move || {
            tabs::with(|t| if t.peek_id() == Some(tab) { t.close_peek() });
        });
    } else if let Some(id) = m["shot"].as_i64() {
        let format = if m["format"] == "png" { "png" } else { "jpeg" };
        let quality = m["quality"].as_i64().unwrap_or(92);
        main_thread::run(move || {
            let active = tabs::with(|t| t.active_id()).flatten();
            std::thread::spawn(move || shoot(tab, session, id, active, format, quality));
        });
    }
}

/// A tab for `url` (its own pages and the web), in the asking page's profile, or a worker's: the active tab's. The
/// popup closes, as Chrome's does when a tab opens.
fn open(tab: TabId, worker: bool, url: &str) {
    let own = url.starts_with("chrome-extension://");
    if !own && !url.starts_with("https://") && !url.starts_with("http://") {
        return;
    }
    let url = url.to_string();
    main_thread::run(move || {
        let from = if worker { tabs::with(|t| t.active_id()).flatten() } else { Some(tab) };
        let profile = from.map(crate::profiles::of_tab).unwrap_or_else(|| crate::profiles::DEFAULT.to_string());
        tabs::with(|t| t.close_peek());
        if !own {
            return crate::profiles::open(&profile, &url);
        }
        let id = tabs::next_id();
        crate::profiles::set_tab(id, &profile);
        tabs::with(|t| t.open(id, "about:blank"));
        go(id, url, false);
    });
}

/// `captureVisibleTab` number `id`: a picture of tab `active`'s page, handed back to the asker (a worker thread).
fn shoot(tab: TabId, session: Option<String>, id: i64, active: Option<TabId>, format: &'static str, quality: i64) {
    use kite_automation::Cdp;
    let mut params = json!({"format": format});
    if format == "jpeg" {
        params["quality"] = json!(quality);
    }
    let shot = active.and_then(|active| cdp::TabCdp { tab: active }.send("Page.captureScreenshot", params).ok());
    let url = shot.and_then(|s| s["data"].as_str().map(|d| format!("data:image/{format};base64,{d}")));
    let expression = format!("globalThis.kiteShot({id}, {})", json!(url));
    main_thread::run(move || cdp::post_in(tab, session.as_deref(), "Runtime.evaluate", json!({"expression": expression})));
}

/// The tab whose DevTools carries the service workers' sessions.
static HOST: Mutex<Option<TabId>> = Mutex::new(None);

/// At launch: every 2 s, attach to the extension service workers nothing is attached to yet, and run BRIDGE_JS in
/// them, with the Runtime domain on for its console messages. Chromium keeps a worker running while DevTools is on
/// it, so it keeps the bridge; one that starts later gets it within 2 s. The sessions go through one tab's DevTools
/// (HOST): when that tab closes or sleeps, they end, and the next pass attaches through another tab.
pub fn start() {
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(2));
        let Some(host) = host() else { continue };
        if let Err(e) = attach(host) {
            eprintln!("kite: extension workers: {e:#}");
            *HOST.lock().unwrap() = None;
        }
    });
}

/// HOST while its page is open, else another open tab (not the peek, not a private one). A worker thread.
fn host() -> Option<TabId> {
    let ids: Vec<TabId> = tabs::SNAPSHOT.lock().unwrap().iter().map(|t| t.id).collect();
    let current = *HOST.lock().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    main_thread::run(move || {
        let open = |id: TabId| tabs::with(|t| t.browser(id).is_some() && t.peek_id() != Some(id)).unwrap_or(false) && !crate::private::is_private(id);
        let _ = tx.send(current.filter(|id| ids.contains(id) && open(*id)).or_else(|| ids.into_iter().find(|id| open(*id))));
    });
    let host = rx.recv_timeout(Duration::from_secs(5)).ok().flatten();
    *HOST.lock().unwrap() = host;
    host
}

fn attach(host: TabId) -> anyhow::Result<()> {
    use kite_automation::Cdp;
    let cdp = cdp::TabCdp { tab: host };
    let targets = cdp.send("Target.getTargets", json!({}))?;
    for t in targets["targetInfos"].as_array().into_iter().flatten() {
        let url = t["url"].as_str().unwrap_or_default();
        let kites = url.contains(crate::extensions::SWITCH_ID);
        if t["type"] != "service_worker" || t["attached"] == true || !url.starts_with("chrome-extension://") || kites {
            continue;
        }
        let attached = cdp.send("Target.attachToTarget", json!({"targetId": t["targetId"], "flatten": true}))?;
        let Some(session) = attached["sessionId"].as_str().map(str::to_string) else { continue };
        main_thread::run(move || {
            cdp::post_in(host, Some(&session), "Runtime.enable", json!({}));
            cdp::post_in(host, Some(&session), "Runtime.evaluate", json!({"expression": BRIDGE_JS}));
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn workers_log_with_the_tag_cdp_listens_for() {
        assert!(super::BRIDGE_JS.contains(&format!("console.debug('{}'", super::WORKER_TAG)));
    }
}
