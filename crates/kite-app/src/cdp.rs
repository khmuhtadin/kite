//! CDP over CEF: DevTools messages go straight to a tab's browser host
//! (`send_dev_tools_message`), replies come back through an observer. No
//! remote debugging port. `send` blocks its (worker) thread; the CEF calls
//! run on the main thread, which is CEF's UI thread. Events reach `subscribe`d
//! listeners on the main thread; `post` sends from it without waiting.
use crate::{main_thread, tabs, tabs::TabId};
use cef::*;
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{
        atomic::{AtomicI32, Ordering},
        mpsc, Arc, LazyLock, Mutex,
    },
    time::Duration,
};

type Reply = Result<Value, String>;

static NEXT_ID: AtomicI32 = AtomicI32::new(1);
static PENDING: LazyLock<Mutex<crate::lifecycle::Pending<Value>>> = LazyLock::new(Default::default);
/// (tab, event name) -> who hears it (`subscribe`).
static LISTENERS: LazyLock<Mutex<HashMap<(TabId, String), Arc<kite_automation::Listener>>>> = LazyLock::new(Default::default);

thread_local! {
    /// One observer per tab, added on first use (main thread).
    static OBSERVERS: RefCell<HashMap<TabId, Registration>> = RefCell::new(HashMap::new());
}

pub struct TabCdp {
    pub tab: TabId,
}

impl kite_automation::Cdp for TabCdp {
    fn send(&self, method: &str, params: Value) -> anyhow::Result<Value> {
        self.call(method, params, true, false, None)
    }

    /// The listener runs on the main thread, under a CEF callback: it must not block, nor touch zgx or the tabs.
    fn subscribe(&self, event: &str, listener: kite_automation::Listener) {
        if kite_mcp::is_verifying(self.tab) { return; }
        LISTENERS.lock().unwrap().insert((self.tab, event.to_string()), Arc::new(listener));
    }
}

/// The tab's observer, added on first use (main thread).
fn observe(tab: TabId, host: &BrowserHost) -> bool {
    if OBSERVERS.with(|o| o.borrow().contains_key(&tab)) {
        return true;
    }
    // CEF can re-enter during registration. Never keep a RefCell borrow live across that call.
    let Some(registration) = host.add_dev_tools_message_observer(Some(&mut Observer::new(tab))) else { return false };
    OBSERVERS.with(|o| o.borrow_mut().insert(tab, registration));
    true
}

/// Send a DevTools message without waiting for its reply (main thread). Nothing for a sleeping or closed tab.
pub fn post(tab: TabId, method: &str, params: Value) {
    if kite_mcp::is_verifying(tab) && !matches!(method, "Page.stopScreencast" | "Runtime.releaseObject") { return; }
    let Some(browser) = tabs::with(|t| t.browser(tab)).flatten() else { return };
    let Some(host) = browser.host().filter(|host| observe(tab, host)) else { return };
    let message = json!({"id": NEXT_ID.fetch_add(1, Ordering::Relaxed), "method": method, "params": params});
    host.send_dev_tools_message(Some(message.to_string().as_bytes()));
}

impl TabCdp {
    /// An extension's scoped capture must not wake a sleeping target or run after a tab switch.
    pub fn capture_if(&self, params: Value, guard: impl FnOnce() -> bool + Send + 'static) -> anyhow::Result<Value> {
        self.call("Page.captureScreenshot", params, false, false, Some(Box::new(guard)))
    }

    /// Only the private field broker uses this path. No waking, retrying,
    /// logging of renderer errors, or fallback to the public CDP path.
    pub(crate) fn secure(&self, method: &str, params: Value, guard: impl FnOnce() -> bool + Send + 'static) -> anyhow::Result<Value> {
        anyhow::ensure!(matches!(method, "Page.getFrameTree" | "Page.createIsolatedWorld" | "Runtime.evaluate" | "Runtime.callFunctionOn"), "private step unavailable");
        self.call(method, params, false, true, Some(Box::new(guard)))
    }

    fn call(&self, method: &str, mut params: Value, first: bool, secure: bool, guard: Option<Box<dyn FnOnce() -> bool + Send>>) -> anyhow::Result<Value> {
        anyhow::ensure!(secure == kite_mcp::is_verifying(self.tab), "tab unavailable");
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        PENDING.lock().unwrap().insert(id, self.tab, tx);
        // Do not clone the private call's structured arguments into another
        // JSON value. Scrub the Rust transport buffers on every exit.
        let message = if secure {
            use zeroize::Zeroize;
            let mut request = json!({"id": id, "method": method});
            request["params"] = params.take();
            let wire = zeroize::Zeroizing::new(request.to_string());
            if let Some(Value::String(secret)) = request.pointer_mut("/params/arguments/3/value") {
                secret.zeroize();
            }
            wire
        } else {
            zeroize::Zeroizing::new(json!({"id": id, "method": method, "params": &params}).to_string())
        };
        let tab = self.tab;
        main_thread::run(move || {
            if !PENDING.lock().unwrap().waiting(id) {
                return; // Timed out, closed, or its renderer stopped while still queued.
            }
            if secure != kite_mcp::is_verifying(tab) {
                return reply(id, Err("tab unavailable".into()));
            }
            let Some(browser) = tabs::with(|t| t.browser(tab)).flatten() else {
                if guard.is_some() {
                    return reply(id, Err("capture target unavailable".into()));
                }
                // A sleeping tab: open its page again (not shown) for the agent's next call.
                let woke = tabs::with(|t| {
                    let woke = t.wake(tab);
                    t.changed();
                    woke
                });
                let error = match woke {
                    Some(true) => format!("tab {tab} was asleep and is loading again: wait a moment and try again"),
                    _ => format!("tab {tab} is closed"),
                };
                reply(id, Err(error));
                return;
            };
            let Some(host) = browser.host().filter(|host| observe(tab, host)) else {
                reply(id, Err(format!("tab {tab}: DevTools unavailable")));
                return;
            };
            if secure != kite_mcp::is_verifying(tab) || guard.is_some_and(|allowed| !allowed()) {
                return reply(id, Err("capture no longer authorized".into()));
            }
            if host.send_dev_tools_message(Some(message.as_bytes())) == 0 {
                reply(id, Err("CEF refused the DevTools message".into()));
            }
        });
        // A page dialog freezes the page, and a closed tab never answers: report them instead of waiting out the
        // timeout.
        let mut result = Err(mpsc::RecvTimeoutError::Timeout);
        for _ in 0..300 {
            result = rx.recv_timeout(Duration::from_millis(100));
            if result.is_ok() || crate::dialogs::open_dialog(tab).is_some() {
                break;
            }
            // The snapshot leaves out the peek and private tabs: those wait as before.
            let listed = !secure && tabs::PEEK.load(Ordering::Acquire) != tab && !crate::private::is_private(tab);
            if listed && !tabs::SNAPSHOT.lock().unwrap().iter().any(|t| t.id == tab) {
                PENDING.lock().unwrap().remove(id);
                anyhow::bail!("{method}: tab {tab} is closed");
            }
        }
        PENDING.lock().unwrap().remove(id);
        if secure {
            return result.ok().and_then(Result::ok).ok_or_else(|| anyhow::anyhow!("private step unavailable"));
        }
        anyhow::ensure!(!kite_mcp::is_verifying(tab), "tab unavailable");
        match result {
            Ok(Ok(v)) => Ok(v),
            // Woken just now (see above): give the page a moment, then once more.
            Ok(Err(e)) if e.contains("was asleep") && first => {
                std::thread::sleep(Duration::from_secs(2));
                self.call(method, params, false, false, None)
            }
            Ok(Err(e)) => anyhow::bail!("{method}: {e}"),
            Err(_) => match crate::dialogs::open_dialog(tab) {
                Some(d) => anyhow::bail!("the page shows a dialog ({d}); answer it with the `dialog` tool"),
                None => anyhow::bail!("{method}: no reply in 30 s"),
            },
        }
    }
}

fn reply(id: i32, r: Reply) {
    if let Some(tx) = PENDING.lock().unwrap().remove(id) {
        let _ = tx.send(r);
    }
}

pub fn cancel_pending(tab: TabId, reason: &str) {
    PENDING.lock().unwrap().cancel(tab, reason);
}

/// Cancel any pre-existing callbacks before private data can arrive. Keep
/// the registered observer so the isolated field capability can use it.
pub fn isolate(tab: TabId) {
    crate::extension_bridge::revoke(tab);
    cancel_pending(tab, "tab unavailable");
    LISTENERS.lock().unwrap().retain(|(t, _), _| *t != tab);
    post(tab, "Page.stopScreencast", json!({}));
    crate::activity::forget(tab);
}

/// A closed tab's observer goes with it (main thread).
pub fn forget(tab: TabId) {
    crate::extension_bridge::revoke(tab);
    cancel_pending(tab, "closed or put to sleep");
    OBSERVERS.with(|o| o.borrow_mut().remove(&tab));
    LISTENERS.lock().unwrap().retain(|(t, _), _| *t != tab);
    crate::activity::forget(tab);
    crate::vault::forget(tab);
}

wrap_dev_tools_message_observer! {
    struct Observer {
        tab: TabId,
    }

    impl DevToolsMessageObserver {
        // Every message (replies and events). Replies carry our id; events go to
        // the selection popup (its binding call) and to `subscribe`d listeners.
        fn on_dev_tools_message(&self, _browser: Option<&mut Browser>, message: Option<&[u8]>) -> i32 {
            let Some(msg) = message.and_then(|m| serde_json::from_slice::<Value>(m).ok()) else { return 0 };
            if let Some(id) = msg["id"].as_i64() {
                let r = match msg.get("error") {
                    Some(e) => Err(e["message"].as_str().unwrap_or("error").to_string()),
                    None => Ok(msg["result"].clone()),
                };
                reply(id as i32, r);
            } else if kite_mcp::is_verifying(self.tab) {
                return 1;
            } else if msg["method"] == "Runtime.bindingCalled" && msg["params"]["name"] == kite_automation::readable::SELECTION_BINDING {
                crate::selection::called(self.tab, msg["params"]["payload"].as_str().unwrap_or(""));
            } else if msg["method"] == "Runtime.bindingCalled" && msg["params"]["name"] == crate::extension_bridge::BINDING {
                crate::extension_bridge::called(self.tab, msg["params"]["payload"].as_str().unwrap_or(""), msg["params"]["executionContextId"].as_i64());
            } else if msg["method"] == "Runtime.bindingCalled" && msg["params"]["name"] == kite_automation::login::LOGIN_BINDING {
                // Saved logins (vault.rs). The payload can hold what the user typed as a password: never logged.
                crate::vault::called(self.tab, msg["params"]["payload"].as_str().unwrap_or(""));
            } else if let Some(method) = msg["method"].as_str() {
                let listener = LISTENERS.lock().unwrap().get(&(self.tab, method.to_string())).cloned();
                if let Some(listener) = listener {
                    listener(&msg["params"]);
                }
            }
            1
        }
    }
}
