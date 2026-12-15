//! Script popups (`window.open` with window features, as "Sign in with
//! Google / GitHub / Apple" use) open in a small window of their own that CEF
//! creates, so the page keeps `window.opener` and can `postMessage` back and
//! `window.close()` itself. Links and plain `window.open` become tabs (tabs.rs).
use crate::tabs::{send, Ev, TabId, LIVE_BROWSERS};
use cef::*;
use objc2::rc::Retained;
use objc2_app_kit::{NSFloatingWindowLevel, NSView, NSWindow};
use objc2_foundation::{NSPoint, NSSize};
use std::{cell::{Cell, RefCell}, sync::atomic::Ordering};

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

thread_local! {
    /// The meeting's mini window and its tab, while it is open.
    static FLOATING: RefCell<Option<(TabId, Retained<NSWindow>)>> = const { RefCell::new(None) };
    /// The size its page asked for, known before the window opened.
    static ASKED: Cell<Option<(f64, f64)>> = const { Cell::new(None) };
}

/// The size a page asked for its mini window (tabs.rs): CEF opens it at a size of its own.
pub fn float_size(w: f64, h: f64) {
    match FLOATING.with(|f| f.borrow().clone()) {
        Some((_, window)) => place(&window, Some((w, h))),
        None => ASKED.set(Some((w, h))),
    }
}

/// The tab's mini window is open. Its page then keeps drawing though it is not shown (tabs.rs `layout`): a hidden
/// page runs no frames, and Google Meet fills its mini window from them.
pub fn floating(tab: TabId) -> bool {
    FLOATING.with(|f| f.borrow().as_ref().is_some_and(|(t, _)| *t == tab))
}

/// A meeting's mini window stays over every other window, in the screen's bottom right corner.
fn float(browser: &Browser, tab: TabId) {
    let handle = browser.host().map(|h| h.window_handle() as *mut NSView);
    let Some(window) = handle.and_then(|v| unsafe { Retained::retain(v) }).and_then(|v| v.window()) else { return };
    window.setLevel(NSFloatingWindowLevel);
    place(&window, ASKED.take());
    FLOATING.with(|f| *f.borrow_mut() = Some((tab, window)));
    send(Ev::Floating);
}

fn place(window: &NSWindow, size: Option<(f64, f64)>) {
    if let Some((w, h)) = size {
        window.setContentSize(NSSize::new(w, h));
    }
    if let Some(screen) = window.screen() {
        let (area, size) = (screen.visibleFrame(), window.frame().size);
        window.setFrameOrigin(NSPoint::new(area.origin.x + area.size.width - size.width - 20.0, area.origin.y + 20.0));
    }
}

wrap_client! {
    // `float`: a meeting's mini window (tabs.rs) and its tab, not a sign-in popup.
    pub struct PopupClient {
        float: Option<TabId>,
    }

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(PopupLifeSpan::new(self.float))
        }
    }
}

wrap_life_span_handler! {
    struct PopupLifeSpan {
        float: Option<TabId>,
    }

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            LIVE_BROWSERS.fetch_add(1, Ordering::AcqRel);
            if let Some(browser) = browser {
                OPEN.with(|o| o.borrow_mut().push(browser.clone()));
                if let Some(tab) = self.float {
                    float(browser, tab);
                }
            }
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if self.float.is_some() {
                FLOATING.with(|f| *f.borrow_mut() = None);
                send(Ev::Floating);
            }
            if let Some(browser) = browser {
                let id = browser.identifier();
                OPEN.with(|o| o.borrow_mut().retain(|b| b.identifier() != id));
            }
            LIVE_BROWSERS.fetch_sub(1, Ordering::AcqRel);
            send(Ev::Closed);
        }
    }
}
