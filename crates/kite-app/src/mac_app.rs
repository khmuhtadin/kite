//! The NSApplication subclass CEF requires (CefAppProtocol). It must be the
//! shared application before anything else touches NSApp, so zgx/winit pick
//! it up instead of creating a plain NSApplication. It also takes the URLs
//! macOS sends a running Kite (`open -a Kite <url>`, links from other apps).
use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use objc2::{
    class, define_class, msg_send, sel,
    rc::Retained,
    runtime::{AnyObject, Bool},
    ClassType, DefinedClass, MainThreadMarker,
};
use objc2_app_kit::{NSApp, NSApplication, NSEvent};
use objc2_foundation::{NSObjectProtocol, NSString, NSURL};
use std::cell::Cell;

#[derive(Default)]
pub struct Ivars {
    handling_send_event: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSApplication))]
    #[ivars = Ivars]
    pub struct KiteApplication;

    impl KiteApplication {
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            let was = self.ivars().handling_send_event.replace(true);
            let _: () = unsafe { msg_send![super(self), sendEvent: event] };
            self.ivars().handling_send_event.set(was);
        }

        // Cmd+Q and the Dock's Quit: Chromium must leave the run loop in
        // order, so quitting closes the window and the browsers first.
        #[unsafe(method(terminate:))]
        fn terminate(&self, _sender: Option<&AnyObject>) {
            crate::tabs::request_quit();
        }

        // NSApplication sets its own Apple event handlers while it finishes launching; ours go in after them.
        #[unsafe(method(kiteWillFinishLaunching:))]
        fn will_finish_launching(&self, _note: &AnyObject) {
            register_open_events();
        }

        // A 'GURL' (one URL) or 'odoc' (a list) Apple event.
        #[unsafe(method(handleOpenEvent:withReplyEvent:))]
        fn handle_open_event(&self, event: &AnyObject, _reply: &AnyObject) {
            let id: u32 = unsafe { msg_send![event, eventID] };
            let direct: *mut AnyObject = unsafe { msg_send![event, paramDescriptorForKeyword: KEY_DIRECT_OBJECT] };
            let Some(direct) = (unsafe { direct.as_ref() }) else { return };
            let count: isize = unsafe { msg_send![direct, numberOfItems] };
            // A list's items are 1-based; a single URL has 0 items.
            let items: Vec<*mut AnyObject> = if count == 0 {
                vec![direct as *const AnyObject as *mut AnyObject]
            } else {
                (1..=count).map(|i| unsafe { msg_send![direct, descriptorAtIndex: i] }).collect()
            };
            for item in items {
                // A file ('odoc') as a file:// URL; a 'GURL' is plain text (which fileURLValue would read as a path).
                let text: *mut NSString = if id == OPEN_DOCUMENTS {
                    let file: *mut NSURL = unsafe { msg_send![item, fileURLValue] };
                    match unsafe { file.as_ref() } {
                        Some(file) => unsafe { msg_send![file, absoluteString] },
                        None => std::ptr::null_mut(),
                    }
                } else {
                    unsafe { msg_send![item, stringValue] }
                };
                if let Some(text) = unsafe { text.as_ref() } {
                    open_url(text.to_string());
                }
            }
        }
    }

    unsafe impl CrAppControlProtocol for KiteApplication {
        #[unsafe(method(setHandlingSendEvent:))]
        unsafe fn set_handling_send_event(&self, value: Bool) {
            self.ivars().handling_send_event.set(value.as_bool());
        }
    }

    unsafe impl CrAppProtocol for KiteApplication {
        #[unsafe(method(isHandlingSendEvent))]
        unsafe fn is_handling_send_event(&self) -> Bool {
            Bool::new(self.ivars().handling_send_event.get())
        }
    }

    unsafe impl CefAppProtocol for KiteApplication {}
);

/// Make KiteApplication the shared application. Call first thing in main.
pub fn install() {
    let mtm = MainThreadMarker::new().expect("main thread");
    let _: Retained<KiteApplication> = unsafe { msg_send![KiteApplication::class(), sharedApplication] };
    assert!(NSApp(mtm).isKindOfClass(KiteApplication::class()));
    let app = NSApp(mtm);
    let center: *mut AnyObject = unsafe { msg_send![class!(NSNotificationCenter), defaultCenter] };
    let name = NSString::from_str("NSApplicationWillFinishLaunchingNotification");
    let _: () = unsafe { msg_send![center, addObserver: &*app, selector: sel!(kiteWillFinishLaunching:), name: &*name, object: &*app] };
}

fn register_open_events() {
    let app = NSApp(MainThreadMarker::new().unwrap());
    let events: *mut AnyObject = unsafe { msg_send![class!(NSAppleEventManager), sharedAppleEventManager] };
    for (class, id) in [(GURL, GURL), (CORE_EVENT_CLASS, OPEN_DOCUMENTS)] {
        let _: () = unsafe {
            msg_send![events, setEventHandler: &*app, andSelector: sel!(handleOpenEvent:withReplyEvent:), forEventClass: class, andEventID: id]
        };
    }
}

const GURL: u32 = u32::from_be_bytes(*b"GURL");
const CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
const OPEN_DOCUMENTS: u32 = u32::from_be_bytes(*b"odoc");
const KEY_DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

/// Open `url` as a tab; at launch the tabs come later, so it waits for them.
fn open_url(url: String) {
    let url = crate::tabs::fix_url(&url);
    if crate::tabs::with(|t| t.open(crate::tabs::next_id(), &url)).is_none() {
        crate::engine::run_after(std::time::Duration::from_millis(500), move || crate::main_thread::run(move || open_url(url)));
    }
}
