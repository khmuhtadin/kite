//! Private tabs (⌘⇧N): browsers in an in-memory request context (no cookies,
//! cache or history written; tabs.rs skips history and the saved session for
//! them), never shown to agents (`tabs::SNAPSHOT` leaves them out and
//! browser_api.rs refuses their ids). After Kite has been in the background
//! for a minute they lock: the page is hidden until Touch ID (or the login
//! password) unlocks them.
//! Publishes `kite.private`: { tabs: { number }, locked: boolean }.
use crate::tabs::{self, TabId};
use block2::RcBlock;
use cef::*;
use objc2::{msg_send, rc::Retained, runtime::{AnyClass, AnyObject, Bool}};
use objc2_app_kit::NSView;
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

const LOCK_AFTER: Duration = Duration::from_secs(60);

static PRIVATE: LazyLock<Mutex<HashSet<TabId>>> = LazyLock::new(Default::default);

thread_local! {
    static CONTEXT: RefCell<Option<RequestContext>> = const { RefCell::new(None) };
    static CONTAINER: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };
    static LOCKED: Cell<bool> = const { Cell::new(false) };
    static AWAY_SINCE: Cell<Option<Instant>> = const { Cell::new(None) };
}

#[link(name = "LocalAuthentication", kind = "framework")]
unsafe extern "C" {}

/// Any thread.
pub fn is_private(tab: TabId) -> bool {
    PRIVATE.lock().unwrap().contains(&tab)
}

/// The view holding every tab's page (main.rs), hidden while locked.
pub fn set_container(view: Retained<NSView>) {
    CONTAINER.with(|c| *c.borrow_mut() = Some(view));
}

pub fn install() {
    publish();
    watch();
}

/// Open `url` in a new private tab.
pub fn open(url: &str) {
    let id = tabs::next_id();
    PRIVATE.lock().unwrap().insert(id);
    tabs::with(|t| t.open(id, url));
    publish();
}

/// The request context for a tab's browser: the shared in-memory one for
/// private tabs, None (the global one) for the others.
pub fn request_context(tab: TabId) -> Option<RequestContext> {
    if !is_private(tab) {
        return None;
    }
    Some(CONTEXT.with(|c| {
        c.borrow_mut()
            .get_or_insert_with(|| {
                // An empty cache path: everything stays in memory.
                let settings = RequestContextSettings::default();
                request_context_create_context(Some(&settings), None).expect("private request context")
            })
            .clone()
    }))
}

fn publish() {
    let mut list: Vec<TabId> = PRIVATE.lock().unwrap().iter().copied().collect();
    list.sort();
    crate::pages::publish("kite.private", json!({"tabs": list, "locked": LOCKED.get()}));
}

/// Every 2 s: lock after a minute in the background, and keep the page hidden
/// while a locked private tab is shown.
fn watch() {
    crate::engine::run_after(Duration::from_secs(2), || crate::main_thread::run(|| {
        let mtm = objc2::MainThreadMarker::new().unwrap();
        let active = objc2_app_kit::NSApp(mtm).isActive();
        let away = if active { None } else { Some(AWAY_SINCE.get().unwrap_or_else(Instant::now)) };
        AWAY_SINCE.set(away);
        if !LOCKED.get() && away.is_some_and(|t| t.elapsed() >= LOCK_AFTER) && !PRIVATE.lock().unwrap().is_empty() {
            LOCKED.set(true);
            publish();
        }
        forget_closed();
        let shown_private = tabs::with(|t| t.active_id()).flatten().is_some_and(is_private);
        let hide = LOCKED.get() && shown_private;
        CONTAINER.with(|c| {
            if let Some(view) = c.borrow().as_ref() {
                if view.isHidden() != hide {
                    view.setHidden(hide);
                }
            }
        });
        watch();
    }));
}

/// Drop closed tabs from the private ones; once none is left, the in-memory session (cookies, cache) goes with
/// them unless Settings › Private browsing keeps it until Kite quits (`private_erase`).
fn forget_closed() {
    let open: HashSet<TabId> = tabs::with(|t| t.urls().into_iter().map(|(id, _)| id).collect()).unwrap_or_default();
    let mut private = PRIVATE.lock().unwrap();
    let before = private.len();
    private.retain(|id| open.contains(id));
    let gone = private.len() != before;
    let empty = private.is_empty();
    drop(private);
    if empty && crate::privacy::private_erase() {
        CONTEXT.with(|c| c.borrow_mut().take());
    }
    if gone {
        publish();
    }
}

/// Ask for Touch ID (or the login password); unlock on success.
pub fn unlock() {
    if !LOCKED.get() {
        return;
    }
    let Some(class) = AnyClass::get(c"LAContext") else { return };
    let context: Retained<AnyObject> = unsafe { msg_send![class, new] };
    let reason = objc2_foundation::NSString::from_str("show your private tabs");
    let keep = context.clone();
    let reply = RcBlock::new(move |ok: Bool, _error: *mut AnyObject| {
        let _ = &keep;
        if ok.as_bool() {
            crate::main_thread::run(|| {
                LOCKED.set(false);
                publish();
                CONTAINER.with(|c| {
                    if let Some(view) = c.borrow().as_ref() {
                        view.setHidden(false);
                    }
                });
            });
        }
    });
    // LAPolicyDeviceOwnerAuthentication (2): Touch ID, else the password.
    let _: () = unsafe { msg_send![&context, evaluatePolicy: 2isize, localizedReason: &*reason, reply: &*reply] };
}
