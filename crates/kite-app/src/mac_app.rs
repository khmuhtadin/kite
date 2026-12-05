//! The NSApplication subclass CEF requires (CefAppProtocol). It must be the
//! shared application before anything else touches NSApp, so zgx/winit pick
//! it up instead of creating a plain NSApplication.
use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool},
    ClassType, DefinedClass, MainThreadMarker,
};
use objc2_app_kit::{NSApp, NSApplication, NSEvent};
use objc2_foundation::NSObjectProtocol;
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
}
