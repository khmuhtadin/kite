//! Page dialogs (alert, confirm, prompt, leave-page) in Kite's UI instead of
//! native panels: CEF's JS dialog handler keeps the callback and publishes the
//! dialog; `respond_dialog` (or an agent's `dialog` tool) answers it. While a
//! dialog is open the page is frozen, so cdp.rs fails fast for that tab.
//! Publishes `kite.dialogs`: { { tab, kind, message, default, url } }; kind:
//! "alert" | "confirm" | "prompt" | "beforeunload" | "auth" (a site's sign-in:
//! HTTP authentication, answered with a user name and a password; CEF's own
//! sign-in window crashes when its tab closes under it).
use crate::tabs::TabId;
use cef::*;
use serde_json::json;
use std::{cell::RefCell, collections::HashMap, sync::LazyLock, sync::Mutex};

struct Pending {
    tab: TabId,
    kind: &'static str,
    message: String,
    default: String,
    url: String,
    callback: Answer,
}

enum Answer {
    Js(JsdialogCallback),
    Auth(AuthCallback),
}

impl Answer {
    fn cancel(self) {
        match self {
            Answer::Js(c) => c.cont(0, None),
            Answer::Auth(c) => c.cancel(),
        }
    }
}

thread_local! {
    static PENDING: RefCell<Vec<Pending>> = const { RefCell::new(Vec::new()) };
}
/// Tab -> the open dialog as text, for other threads (cdp.rs, browser_api.rs).
static OPEN: LazyLock<Mutex<HashMap<TabId, String>>> = LazyLock::new(Default::default);

/// The tab's open dialog, described (any thread).
pub fn open_dialog(tab: TabId) -> Option<String> {
    OPEN.lock().unwrap().get(&tab).cloned()
}

pub fn publish() {
    let list: Vec<_> = PENDING.with(|p| {
        p.borrow()
            .iter()
            .map(|d| json!({"tab": d.tab, "kind": d.kind, "message": d.message, "default": d.default, "url": d.url}))
            .collect()
    });
    let mut open = OPEN.lock().unwrap();
    open.clear();
    PENDING.with(|p| {
        for d in p.borrow().iter() {
            let mut text = format!("{} from {}: {:?}", d.kind, d.url, d.message);
            if d.kind == "prompt" {
                text.push_str(&format!(" (default {:?})", d.default));
            }
            open.insert(d.tab, text);
        }
    });
    drop(open);
    crate::pages::publish("kite.dialogs", json!(list));
}

fn push(d: Pending) {
    // One per tab: a newer one replaces an older one (cancelled, after the borrow: CEF may call back).
    let old = PENDING.with(|p| {
        let mut p = p.borrow_mut();
        let old = p.iter().position(|o| o.tab == d.tab).map(|i| p.remove(i));
        p.push(d);
        old
    });
    if let Some(old) = old {
        old.callback.cancel();
    }
    publish();
}

/// Answer the tab's dialog: OK (`accept`) or Cancel; `text` for a prompt (the user name for a sign-in).
pub fn respond(tab: TabId, accept: bool, text: Option<String>, password: Option<String>) {
    let Some(d) = PENDING.with(|p| {
        let mut p = p.borrow_mut();
        p.iter().position(|d| d.tab == tab).map(|i| p.remove(i))
    }) else {
        return;
    };
    let input = text.unwrap_or(d.default);
    match d.callback {
        Answer::Js(c) => c.cont(accept as i32, Some(&CefString::from(input.as_str()))),
        Answer::Auth(c) if accept => c.cont(Some(&CefString::from(input.as_str())), Some(&CefString::from(password.unwrap_or_default().as_str()))),
        Answer::Auth(c) => c.cancel(),
    }
    publish();
}

/// A site asks for a user name and password (`auth_credentials`, IO thread).
pub fn ask_auth(tab: TabId, host: String, realm: String, url: String, callback: AuthCallback) {
    let callback = SendAuth(callback);
    crate::main_thread::run(move || {
        let callback = callback;
        let message = if realm.is_empty() { host } else { format!("{host}: {realm}") };
        push(Pending { tab, kind: "auth", message, default: String::new(), url, callback: Answer::Auth(callback.0) });
    });
}

struct SendAuth(AuthCallback);
// CEF's callbacks are reference counted and may be used from any thread.
unsafe impl Send for SendAuth {}

/// Browsers Kite is closing (CEF browser ids): their leave-page question is answered "leave" at once, or the
/// close (and a quit) would wait for an answer from a tab that is gone.
static CLOSING: LazyLock<Mutex<std::collections::HashSet<i32>>> = LazyLock::new(Default::default);

/// Close a tab's browser (tabs.rs), past any leave-page question. A close asked for while a reload starts can
/// stall in CEF: the browser would never close (its page running on, hidden) and quit would wait for it forever.
/// A second later, such a close is finished by taking the view out of the window.
pub fn close_browser(browser: &Browser) {
    let Some(host) = browser.host() else { return };
    if !CLOSING.lock().unwrap().insert(browser.identifier()) {
        return;
    }
    host.close_browser(1);
    let browser = browser.clone();
    crate::engine::run_after(std::time::Duration::from_secs(1), move || {
        if !CLOSING.lock().unwrap().contains(&browser.identifier()) {
            return;
        }
        // Still open: CEF took the close as begun and waits for an answer that never comes. A windowed browser
        // also closes when its view leaves the window (what `do_close` does).
        eprintln!("kite: browser {} ignored its close; removing its view", browser.identifier());
        if let Some(host) = browser.host() {
            let view = host.window_handle() as *mut objc2_app_kit::NSView;
            if let Some(view) = unsafe { objc2::rc::Retained::retain(view) } {
                view.removeFromSuperview();
            }
        }
    });
}

/// A browser finished closing (on_before_close).
pub fn closed(browser: &Browser) {
    CLOSING.lock().unwrap().remove(&browser.identifier());
}

/// The tab closed or went to sleep: its dialog goes, refused.
pub fn forget(tab: TabId) {
    let gone = PENDING.with(|p| {
        let mut p = p.borrow_mut();
        p.iter().position(|d| d.tab == tab).map(|i| p.remove(i))
    });
    if let Some(d) = gone {
        d.callback.cancel();
        publish();
    }
}

/// The page went away (navigation, close): drop its dialog unanswered.
fn reset(tab: TabId) {
    let removed = PENDING.with(|p| {
        let mut p = p.borrow_mut();
        let before = p.len();
        p.retain(|d| d.tab != tab);
        before != p.len()
    });
    if removed {
        publish();
    }
}

wrap_jsdialog_handler! {
    pub struct KiteDialogs {
        tab: TabId,
    }

    impl JsdialogHandler {
        fn on_jsdialog(
            &self,
            _browser: Option<&mut Browser>,
            origin_url: Option<&CefString>,
            dialog_type: JsdialogType,
            message_text: Option<&CefString>,
            default_prompt_text: Option<&CefString>,
            callback: Option<&mut JsdialogCallback>,
            _suppress_message: Option<&mut i32>,
        ) -> i32 {
            let Some(callback) = callback else { return 0 };
            let kind = if dialog_type == JsdialogType::CONFIRM {
                "confirm"
            } else if dialog_type == JsdialogType::PROMPT {
                "prompt"
            } else {
                "alert"
            };
            push(Pending {
                tab: self.tab,
                kind,
                message: message_text.map(|m| m.to_string()).unwrap_or_default(),
                default: default_prompt_text.map(|m| m.to_string()).unwrap_or_default(),
                url: origin_url.map(|u| u.to_string()).unwrap_or_default(),
                callback: Answer::Js(callback.clone()),
            });
            1
        }

        fn on_before_unload_dialog(
            &self,
            browser: Option<&mut Browser>,
            message_text: Option<&CefString>,
            _is_reload: i32,
            callback: Option<&mut JsdialogCallback>,
        ) -> i32 {
            let Some(callback) = callback else { return 0 };
            if browser.as_ref().is_some_and(|b| CLOSING.lock().unwrap().contains(&b.identifier())) {
                callback.cont(1, None);
                return 1;
            }
            let url = browser.and_then(|b| b.main_frame()).map(|f| CefString::from(&f.url()).to_string()).unwrap_or_default();
            push(Pending {
                tab: self.tab,
                kind: "beforeunload",
                message: message_text.map(|m| m.to_string()).unwrap_or_default(),
                default: String::new(),
                url,
                callback: Answer::Js(callback.clone()),
            });
            1
        }

        fn on_reset_dialog_state(&self, _browser: Option<&mut Browser>) {
            reset(self.tab);
        }
    }
}
