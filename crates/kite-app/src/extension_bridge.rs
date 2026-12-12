//! What Chrome extensions need from the browser window Kite doesn't have (extensions.rs loads them).
//!
//! Kite's pages are windowless browsers, so Chromium's extension API finds no browser window: `chrome.tabs.query`
//! finds no tab, `chrome.windows.*` no window, `tabs.create` and `windows.create` fail, and `tabs.captureVisibleTab`
//! has nothing to capture. BRIDGE_JS stands in for those, in the extension pages Kite opens (`go`) and in every
//! extension's service worker (extensions.rs writes it into the extension's folder, ahead of its own worker). Tabs
//! come from the pages Kite's own extension has seen (extensions.rs SEEN_JS), in one made-up window. What needs Kite
//! a page asks through BINDING (`called`); a worker (a picture of the page) through Kite's own extension, which posts
//! it to `address`'s server on 127.0.0.1.
use crate::{cdp, main_thread, tabs, tabs::TabId};
use serde_json::{json, Value as Json};
use std::{io::Read, sync::{atomic::AtomicUsize, OnceLock}, time::Duration};

static CAPTURES: AtomicUsize = AtomicUsize::new(0);

pub const BINDING: &str = "kiteExtension";
pub const BRIDGE_JS: &str = r#"(() => {
  if (location.protocol !== 'chrome-extension:' || globalThis.kiteBridge) return;
  // A page: Kite's binding. A worker: through Kite's own extension (extensions.rs SWITCH_JS); a picture comes back.
  const kite = (m) => {
    if (globalThis.kiteExtension) return kiteExtension(JSON.stringify(m));
    chrome.runtime.sendMessage('gddehpaoaoiijmbgbohbddgekdfaobgd', { kite: 'bridge', m }, (r) => {
      void chrome.runtime.lastError;
      if (m.shot) globalThis.kiteShot(m.shot, r && r.url);
    });
  };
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
        if (shots.size >= 4) return ok(undefined);
        const id = ++next;
        const timer = setTimeout(() => globalThis.kiteShot(id), 40000);
        shots.set(id, {ok, timer});
        try {
          kite({ shot: id, format: o.format || 'jpeg', quality: o.quality });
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
    let spawned = std::thread::Builder::new().spawn(move || {
        let cdp = cdp::TabCdp { tab };
        // Start-up scripts only run with the Page domain on.
        let went = (|| {
            cdp.send("Page.enable", json!({}))?;
            cdp.send("Page.addScriptToEvaluateOnNewDocument", json!({"source": format!("globalThis.kitePopup = {popup};\n{BRIDGE_JS}")}))?;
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
pub fn called(tab: TabId, payload: &str) {
    let Ok(m) = serde_json::from_str::<Json>(payload) else { return };
    if let Some(url) = m["open"].as_str() {
        open(tab, url);
    } else if m["close"] == true {
        main_thread::run(move || {
            tabs::with(|t| if t.peek_id() == Some(tab) { t.close_peek() });
        });
    } else if let Some(id) = m["shot"].as_i64() {
        let Some(permit) = crate::lifecycle::CapturePermit::acquire(&CAPTURES) else {
            return shot_reply(tab, id, None);
        };
        if std::thread::Builder::new().spawn(move || {
            let _permit = permit;
            shot_reply(tab, id, shot(&m));
        }).is_err() {
            shot_reply(tab, id, None);
        }
    }
}

fn shot_reply(tab: TabId, id: i64, url: Option<String>) {
    main_thread::run(move || {
        let expression = format!("globalThis.kiteShot?.({id}, {})", json!(url));
        cdp::post(tab, "Runtime.evaluate", json!({"expression": expression}));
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

/// `captureVisibleTab` asked by `m` ({format, quality}): a picture of the active tab's page as a data URL. A worker
/// thread.
fn shot(m: &Json) -> Option<String> {
    use kite_automation::Cdp;
    let format = if m["format"] == "png" { "png" } else { "jpeg" };
    let mut params = json!({"format": format});
    if format == "jpeg" {
        params["quality"] = json!(m["quality"].as_i64().unwrap_or(92));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    main_thread::run(move || {
        let _ = tx.send(tabs::with(|t| t.active_id()).flatten());
    });
    let active = rx.recv_timeout(Duration::from_secs(5)).ok().flatten()?;
    let shot = cdp::TabCdp { tab: active }.send("Page.captureScreenshot", params).ok()?;
    shot["data"].as_str().map(|d| format!("data:image/{format};base64,{d}"))
}

/// `port:token` of the server the workers' requests come to (started on first use). Kite's own extension reads it
/// from a cookie (extensions.rs `apply`) and posts each request with the token as its Authorization header.
pub fn address() -> &'static str {
    static ADDRESS: OnceLock<String> = OnceLock::new();
    ADDRESS.get_or_init(|| {
        let mut bytes = [0u8; 16];
        let _ = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes));
        let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let Ok(server) = tiny_http::Server::http("127.0.0.1:0") else {
            eprintln!("kite: extension bridge: no server");
            return String::new();
        };
        let port = server.server_addr().to_ip().map(|a| a.port()).unwrap_or(0);
        let auth = token.clone();
        std::thread::spawn(move || {
            for mut req in server.incoming_requests() {
                if !req.headers().iter().any(|h| h.field.equiv("Authorization") && h.value.as_str() == auth) {
                    let _ = req.respond(tiny_http::Response::empty(403));
                    continue;
                }
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                let m: Json = serde_json::from_str(&body).unwrap_or_default();
                let reply = if m["shot"].is_i64() { json!({"url": shot(&m)}) } else { json!({}) };
                let _ = req.respond(tiny_http::Response::from_string(reply.to_string()));
            }
        });
        format!("{port}:{token}")
    })
}
