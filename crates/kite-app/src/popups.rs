//! Script popups (`window.open` with window features, as "Sign in with
//! Google / GitHub / Apple" use) open in a small window of their own that CEF
//! creates, so the page keeps `window.opener` and can `postMessage` back and
//! `window.close()` itself. Links and plain `window.open` become tabs (tabs.rs).
use crate::tabs::{send, Ev, LIVE_BROWSERS};
use cef::*;
use std::{cell::RefCell, sync::atomic::Ordering};

thread_local! {
    static OPEN: RefCell<Vec<Browser>> = const { RefCell::new(Vec::new()) };
}

/// Close every popup window (quitting).
pub fn close_all() {
    for browser in OPEN.with(|o| o.borrow().clone()) {
        if let Some(host) = browser.host() {
            host.close_browser(1);
        }
    }
}

wrap_client! {
    pub struct PopupClient {}

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(PopupLifeSpan::new())
        }
    }
}

wrap_life_span_handler! {
    struct PopupLifeSpan {}

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            LIVE_BROWSERS.fetch_add(1, Ordering::AcqRel);
            if let Some(browser) = browser {
                OPEN.with(|o| o.borrow_mut().push(browser.clone()));
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                let id = browser.identifier();
                OPEN.with(|o| o.borrow_mut().retain(|b| b.identifier() != id));
            }
            LIVE_BROWSERS.fetch_sub(1, Ordering::AcqRel);
            send(Ev::Closed);
        }
    }
}
