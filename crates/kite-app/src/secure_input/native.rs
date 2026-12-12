//! Modal, native-only UI. Never create a web/zgx text input or a plain NSTextField.
//! Call exclusively on the AppKit main thread. Cancel is always first/default.
use super::{Guard, Secret};
use objc2::{
    class, msg_send,
    rc::{autoreleasepool, Allocated, Retained},
    runtime::{AnyObject, Bool},
    MainThreadMarker,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::sync::Mutex;

static MODAL: Mutex<()> = Mutex::new(());

pub(super) enum Accessory<'a> {
    None,
    Input,
    Picker(&'a [String]),
}

pub(super) struct Choice {
    pub action: usize,
    pub selected: Option<usize>,
    pub secret: Option<Secret>,
}

/// A timer in the *modal* run loop dismisses this alert on expiry or revocation.
/// Do not abort another app modal (e.g. if the system is presenting authentication).
unsafe fn watch(window: &AnyObject, guard: Guard) -> Retained<AnyObject> {
    let window = window as *const AnyObject;
    let check = block2::RcBlock::new(move |_: *mut AnyObject| {
        if !guard.current() {
            let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
            let modal: *const AnyObject = msg_send![&*app, modalWindow];
            if modal == window {
                let _: () = msg_send![&*app, abortModal];
            }
        }
    });
    let timer: Retained<AnyObject> = msg_send![class!(NSTimer), timerWithTimeInterval: 0.25f64, repeats: Bool::YES, block: &*check];
    let run_loop: Retained<AnyObject> = msg_send![class!(NSRunLoop), mainRunLoop];
    let _: () = msg_send![&*run_loop, addTimer: &*timer, forMode: &*NSString::from_str("NSModalPanelRunLoopMode")];
    timer
}

pub(super) fn choose(guard: Option<&Guard>, title: &str, body: &str, actions: &[&str], accessory: Accessory<'_>) -> Option<Choice> {
    MainThreadMarker::new()?;
    let _modal = MODAL.try_lock().ok()?;
    if guard.is_some_and(|g| !g.live()) {
        return None;
    }
    // SAFETY: objects are retained for the modal's lifetime on the main thread.
    // No AppKit reference, sender or field survives this autorelease pool.
    autoreleasepool(|_| unsafe {
        let alert: Retained<AnyObject> = msg_send![class!(NSAlert), new];
        let _: () = msg_send![&*alert, setMessageText: &*NSString::from_str(title)];
        let _: () = msg_send![&*alert, setInformativeText: &*NSString::from_str(body)];
        for label in std::iter::once("Cancel").chain(actions.iter().copied()) {
            let _: Retained<AnyObject> = msg_send![&*alert, addButtonWithTitle: &*NSString::from_str(label)];
        }
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(360.0, 28.0));
        let field: Option<Retained<AnyObject>> = match accessory {
            Accessory::None => None,
            Accessory::Input => {
                let allocated: Allocated<AnyObject> = msg_send![class!(NSSecureTextField), alloc];
                let field: Retained<AnyObject> = msg_send![allocated, initWithFrame: rect];
                Some(field)
            }
            Accessory::Picker(labels) => {
                let allocated: Allocated<AnyObject> = msg_send![class!(NSPopUpButton), alloc];
                let list: Retained<AnyObject> = msg_send![allocated, initWithFrame: rect, pullsDown: Bool::NO];
                for label in labels {
                    let _: () = msg_send![&*list, addItemWithTitle: &*NSString::from_str(label)];
                }
                Some(list)
            }
        };
        if let Some(view) = field.as_deref() {
            let _: () = msg_send![&*alert, setAccessoryView: view];
        }
        let window: Retained<AnyObject> = msg_send![&*alert, window];
        let _: () = msg_send![&*window, setSharingType: 0usize];
        if let Some(view) = field.as_deref() {
            let _: () = msg_send![&*window, setInitialFirstResponder: view];
        }
        let timer = guard.map(|g| watch(&window, g.clone()));
        let answer: isize = msg_send![&*alert, runModal];
        if let Some(timer) = timer {
            let _: () = msg_send![&*timer, invalidate];
        }
        let approved = answer > 1000 && answer <= 1000 + actions.len() as isize && guard.is_none_or(Guard::live);
        let mut secret = None;
        let mut selected = None;
        if let Some(view) = field.as_deref() {
            match accessory {
                Accessory::Input => {
                    if approved {
                        let value: Retained<NSString> = msg_send![view, stringValue];
                        let entry = Secret::new(value.to_string());
                        if super::valid(&entry) {
                            secret = Some(entry);
                        }
                    }
                    let _: () = msg_send![view, setStringValue: &*NSString::from_str("")];
                }
                Accessory::Picker(labels) if approved => {
                    let idx: isize = msg_send![view, indexOfSelectedItem];
                    selected = usize::try_from(idx).ok().filter(|&i| i < labels.len());
                }
                _ => (),
            }
        }
        approved.then(|| Choice {
            action: (answer - 1001) as usize,
            selected,
            secret,
        })
    })
}
