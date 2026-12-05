//! macOS notifications (UNUserNotificationCenter) while Kite is not the frontmost app: an automation finished,
//! an approval waits, a subagent finished. Permission is asked once, at the first one. Clicking one brings
//! Kite forward on its chat. Off with `set_notifications` (prefs.json `notifications`, default on). Main thread.
use crate::{agent_runner, main_thread, prefs};
use block2::RcBlock;
use objc2::{define_class, msg_send, rc::Retained, runtime::{Bool, NSObject, ProtocolObject}, AllocAnyThread, MainThreadMarker};
use objc2_foundation::{NSBundle, NSError, NSObjectProtocol, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest, UNNotificationResponse, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use serde_json::json;
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "KiteNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(&self, _center: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &block2::DynBlock<dyn Fn()>) {
            if let Some(chat) = chat_of(&response.notification().request().identifier().to_string()) {
                main_thread::run(move || {
                    let mtm = MainThreadMarker::new().unwrap();
                    objc2_app_kit::NSApp(mtm).activate();
                    agent_runner::open_chat(chat);
                });
            }
            done.call(());
        }
    }
);

thread_local! {
    static CENTER: Cell<Option<&'static UNUserNotificationCenter>> = const { Cell::new(None) };
}

pub fn enabled() -> bool {
    prefs::get("notifications").as_bool().unwrap_or(true)
}

pub fn set_enabled(on: bool) {
    prefs::set("notifications", json!(on));
    publish();
}

/// `kite.notifications`.
pub fn publish() {
    agent_runner::set_shared("kite.notifications", json!(enabled()));
}

/// "kite-<n>-chat-<id>" -> id.
fn chat_of(identifier: &str) -> Option<i64> {
    identifier.split_once("-chat-")?.1.parse().ok()
}

/// The center, set up at the first use (delegate, permission). None outside an app bundle.
fn center() -> Option<&'static UNUserNotificationCenter> {
    if let Some(c) = CENTER.get() {
        return Some(c);
    }
    NSBundle::mainBundle().bundleIdentifier()?;
    let center: &'static UNUserNotificationCenter = unsafe { &*Retained::into_raw(UNUserNotificationCenter::currentNotificationCenter()) };
    // The center holds its delegate weakly: this one lives for the whole run.
    let delegate: &'static Delegate = unsafe { &*Retained::into_raw(msg_send![Delegate::alloc(), init]) };
    center.setDelegate(Some(ProtocolObject::from_ref(delegate)));
    let done = RcBlock::new(|granted: Bool, _err: *mut NSError| {
        if !granted.as_bool() {
            eprintln!("kite: notifications are not allowed (System Settings > Notifications)");
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound, &done);
    CENTER.set(Some(center));
    Some(center)
}

/// Post a notification unless Kite is frontmost or they are off. `chat`: clicking it opens that chat.
pub fn post(title: &str, body: &str, chat: Option<i64>) {
    let mtm = MainThreadMarker::new().unwrap();
    if !enabled() || objc2_app_kit::NSApp(mtm).isActive() {
        return;
    }
    let Some(center) = center() else { return };
    static N: AtomicU64 = AtomicU64::new(0);
    let id = format!("kite-{}-chat-{}", N.fetch_add(1, Ordering::Relaxed), chat.map_or("none".into(), |c| c.to_string()));
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(&id), &content, None);
    center.addNotificationRequest_withCompletionHandler(&request, None);
}

#[cfg(test)]
mod tests {
    #[test]
    fn chat_ids() {
        assert_eq!(super::chat_of("kite-3-chat-42"), Some(42));
        assert_eq!(super::chat_of("kite-3-chat-none"), None);
    }
}
