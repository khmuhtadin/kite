//! CEF process setup: command line switches that keep Chromium light, and the
//! external message pump driven from the main run loop (zgx/winit owns the
//! loop, CEF only gets `do_message_loop_work` calls when it asks for them).
use cef::*;
use std::{cell::Cell, ffi::c_void};

/// Chromium features Kite never uses. Each one costs memory, CPU or network.
/// AperitifHelpers would launch children as `Kite Helper (Aperitif …)`;
/// Kite bundles the classic helpers CEF documents ((GPU), (Renderer), …).
/// FedCm: a page asking for its sign-in dialog ("Continue with Google" on many sign-up pages) crashes the browser
/// process, since Kite's pages have no Chrome window to show it in. Without it, those pages use their other sign-in.
const DISABLED_FEATURES: &str = "OptimizationGuideModelDownloading,OptimizationHintsFetching,\
OptimizationTargetPrediction,OptimizationHints,OnDeviceModelPerformanceParams,Translate,\
MediaRouter,DialMediaRouteProvider,AutofillServerCommunication,InterestFeedContentSuggestions,\
CertificateTransparencyComponentUpdater,SafeBrowsingDownloadProtection,PrivacySandboxSettings4,\
SpareRendererForSitePerProcess,BackForwardCache,\
AperitifHelpers,FedCm,\
DisableLoadExtensionCommandLineSwitch";

/// Switches for the browser process (inherited by the helpers where relevant).
const SWITCHES: &[(&str, Option<&str>)] = &[
    ("disable-background-networking", None),
    ("disable-component-update", None),
    ("disable-domain-reliability", None),
    ("disable-client-side-phishing-detection", None),
    ("disable-breakpad", None),
    ("disable-sync", None),
    ("disable-default-apps", None),
    ("no-pings", None),
    ("no-default-browser-check", None),
    ("no-first-run", None),
    ("metrics-recording-only", None),
    ("process-per-site", None),
    ("renderer-process-limit", Some("6")),
    // Sites' sign-in (HTTP authentication) goes to Kite's request handler (dialogs.rs), not Chrome's own window,
    // which crashes when its tab closes under it.
    ("disable-chrome-login-prompt", None),
    ("disable-features", Some(DISABLED_FEATURES)),
];

wrap_app! {
    pub struct KiteApp;

    impl App {
        fn on_before_command_line_processing(
            &self,
            process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            let browser_process = process_type.map_or(true, |t| t.to_string().is_empty());
            let Some(command_line) = command_line else { return };
            if !browser_process {
                return;
            }
            // Debug only: the GPU process's layers in this process, so the
            // debug driver's own-window snapshots include page content.
            if std::env::var_os("KITE_IN_PROCESS_GPU").is_some() {
                command_line.append_switch(Some(&CefString::from("in-process-gpu")));
            }
            // A throwaway data folder (tests, import trials): no Keychain item, so a test build never raises
            // the "Kite Safe Storage" password prompt (pages wait for its answer).
            if std::env::var_os("KITE_DATA_DIR").is_some() {
                command_line.append_switch(Some(&CefString::from("use-mock-keychain")));
            }
            for (name, value) in SWITCHES {
                let name = CefString::from(*name);
                match value {
                    Some(value) => command_line
                        .append_switch_with_value(Some(&name), Some(&CefString::from(*value))),
                    None => command_line.append_switch(Some(&name)),
                }
            }
            // Chrome extensions (extensions.rs): unpacked folders, into every profile.
            let dirs = crate::extensions::load_switch();
            command_line.append_switch_with_value(Some(&CefString::from("load-extension")), Some(&CefString::from(dirs.as_str())));
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(KiteBrowserProcessHandler::new())
        }
    }
}

wrap_browser_process_handler! {
    struct KiteBrowserProcessHandler;

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            start_standing_timer();
            crate::extensions::apply(crate::profiles::DEFAULT);
            crate::tabs::context_ready();
            crate::sidebar::cef_ready();
        }

        // Called from any thread: hop to the main queue.
        fn on_schedule_message_pump_work(&self, delay_ms: i64) {
            schedule_pump(delay_ms);
        }
    }
}

// The pump, after cefclient's MainMessageLoopExternalPump: work runs on the
// main queue and never re-entrantly (a nested run loop inside CEF would call
// us again: that call is repeated once the outer one returns). Delayed work
// waits at most 33 ms. As in cefclient, a standing 30 Hz timer also does the
// work, in case a schedule request is lost (pages stalled without it).
const MAX_DELAY_MS: i64 = 1000 / 30;

#[repr(C)]
struct DispatchQueue {
    _private: [u8; 0],
}
unsafe extern "C" {
    static _dispatch_main_q: DispatchQueue;
    fn dispatch_time(when: u64, delta: i64) -> u64;
    fn dispatch_async_f(queue: *const DispatchQueue, context: *mut c_void, work: extern "C" fn(*mut c_void));
    fn dispatch_after_f(when: u64, queue: *const DispatchQueue, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    static REENTERED: Cell<bool> = const { Cell::new(false) };
    /// The timer that counts; older ones fire and do nothing (no cancel in libdispatch).
    static TIMER: Cell<usize> = const { Cell::new(0) };
    static TIMER_PENDING: Cell<bool> = const { Cell::new(false) };
    /// Set before CEF shuts down: the standing timer stops.
    static STOPPED: Cell<bool> = const { Cell::new(false) };
}

fn start_standing_timer() {
    extern "C" fn tick(_: *mut c_void) {
        if STOPPED.get() {
            return;
        }
        do_work();
        unsafe {
            let when = dispatch_time(0, MAX_DELAY_MS * 1_000_000);
            dispatch_after_f(when, &raw const _dispatch_main_q, std::ptr::null_mut(), tick);
        }
    }
    tick(std::ptr::null_mut());
}

/// Before `shutdown()`: no more pump work from timers.
pub fn stop_pump() {
    STOPPED.set(true);
}

/// Run `f` on the main thread after `delay` (libdispatch: fires with the
/// display asleep too, unlike zgx timers).
pub fn run_after(delay: std::time::Duration, f: impl FnOnce() + 'static) {
    extern "C" fn call(context: *mut c_void) {
        let f = unsafe { Box::from_raw(context as *mut Box<dyn FnOnce()>) };
        f();
    }
    let f: Box<Box<dyn FnOnce()>> = Box::new(Box::new(f));
    unsafe {
        let when = dispatch_time(0, delay.as_nanos() as i64);
        dispatch_after_f(when, &raw const _dispatch_main_q, Box::into_raw(f) as *mut c_void, call);
    }
}

/// From any thread: hand the request to the main thread.
pub fn schedule_pump(delay_ms: i64) {
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, delay_ms as isize as *mut c_void, scheduled) };
}

extern "C" fn scheduled(context: *mut c_void) {
    if STOPPED.get() {
        return;
    }
    on_schedule(context as isize as i64);
}

fn on_schedule(delay_ms: i64) {
    let timer = TIMER.get() + 1; // kills any pending timer
    TIMER.set(timer);
    TIMER_PENDING.set(false);
    if delay_ms <= 0 {
        do_work();
        return;
    }
    TIMER_PENDING.set(true);
    let delay = delay_ms.min(MAX_DELAY_MS);
    unsafe {
        let when = dispatch_time(0, delay * 1_000_000);
        dispatch_after_f(when, &raw const _dispatch_main_q, timer as *mut c_void, fired);
    }
}

extern "C" fn fired(context: *mut c_void) {
    if context as usize == TIMER.get() && !STOPPED.get() {
        TIMER_PENDING.set(false);
        do_work();
    }
}

fn do_work() {
    if ACTIVE.get() {
        REENTERED.set(true);
        return;
    }
    ACTIVE.set(true);
    REENTERED.set(false);
    do_message_loop_work();
    ACTIVE.set(false);
    if REENTERED.get() {
        schedule_pump(0);
    }
}
