//! Page dialogs (alert, confirm, prompt, leave-page) in Kite's UI instead of
//! native panels: CEF's JS dialog handler keeps the callback and publishes the
//! dialog; `respond_dialog` (or an agent's `dialog` tool) answers it. While a
//! dialog is open the page is frozen, so cdp.rs fails fast for that tab.
//! Publishes `kite.dialogs`: { { tab, kind, message, default, url } }; kind:
//! "alert" | "confirm" | "prompt" | "beforeunload".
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
    callback: JsdialogCallback,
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
    PENDING.with(|p| {
        let mut p = p.borrow_mut();
        // One per tab: a newer one replaces an older one (cancelled).
        if let Some(i) = p.iter().position(|o| o.tab == d.tab) {
            p.remove(i).callback.cont(0, None);
        }
        p.push(d);
    });
    publish();
}

/// Answer the tab's dialog: OK (`accept`) or Cancel; `text` for a prompt.
pub fn respond(tab: TabId, accept: bool, text: Option<String>) {
    let Some(d) = PENDING.with(|p| {
        let mut p = p.borrow_mut();
        p.iter().position(|d| d.tab == tab).map(|i| p.remove(i))
    }) else {
        return;
    };
    let input = text.unwrap_or(d.default);
    d.callback.cont(accept as i32, Some(&CefString::from(input.as_str())));
    publish();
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
                callback: callback.clone(),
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
            let url = browser.and_then(|b| b.main_frame()).map(|f| CefString::from(&f.url()).to_string()).unwrap_or_default();
            push(Pending {
                tab: self.tab,
                kind: "beforeunload",
                message: message_text.map(|m| m.to_string()).unwrap_or_default(),
                default: String::new(),
                url,
                callback: callback.clone(),
            });
            1
        }

        fn on_reset_dialog_state(&self, _browser: Option<&mut Browser>) {
            reset(self.tab);
        }
    }
}
