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
    static LOCKED: Cell<bool> = const { Cell::new(false) };
    static AWAY_SINCE: Cell<Option<Instant>> = const { Cell::new(None) };
}

#[link(name = "LocalAuthentication", kind = "framework")]
unsafe extern "C" {}

/// Any thread.
pub fn is_private(tab: TabId) -> bool {
    PRIVATE.lock().unwrap().contains(&tab)
}

/// Main thread only. A split can contain any mixture of public and private pages.
pub fn is_locked(id: TabId) -> bool {
    LOCKED.get() && is_private(id)
}

fn set_locked(locked: bool) {
    LOCKED.set(locked);
    // Change native visibility and redact the UI before returning to the event loop.
    tabs::with(|t| t.private_lock_changed());
    publish();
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
    // These calls run on the main thread outside CEF callbacks, like Tabs::publish.
    // Do not queue an old lock value behind a newer tab snapshot.
    if let Some(host) = crate::pages::host() {
        let value = json!({"tabs": list, "locked": LOCKED.get()});
        host.shared("kite.private", zgx_script::Value::Nil).set(zgx_script::Value::from_json(&value.to_string()).unwrap());
    }
}

/// Every 2 s: lock after a minute in the background. Visibility is enforced on every layout.
fn watch() {
    crate::engine::run_after(Duration::from_secs(2), || crate::main_thread::run(|| {
        let mtm = objc2::MainThreadMarker::new().unwrap();
        let active = objc2_app_kit::NSApp(mtm).isActive();
        let away = if active { None } else { Some(AWAY_SINCE.get().unwrap_or_else(Instant::now)) };
        AWAY_SINCE.set(away);
        if !LOCKED.get() && away.is_some_and(|t| t.elapsed() >= LOCK_AFTER) && !PRIVATE.lock().unwrap().is_empty() {
            set_locked(true);
        }
        forget_closed();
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
            crate::main_thread::run(|| set_locked(false));
        }
    });
    // LAPolicyDeviceOwnerAuthentication (2): Touch ID, else the password.
    let _: () = unsafe { msg_send![&context, evaluatePolicy: 2isize, localizedReason: &*reason, reply: &*reply] };
}
