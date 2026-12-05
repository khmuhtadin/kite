//! CEF process setup: command line switches that keep Chromium light, and the
//! external message pump driven from the main run loop (zgx/winit owns the
//! loop, CEF only gets `do_message_loop_work` calls when it asks for them).
use cef::*;
use std::ffi::c_void;

/// Chromium features Kite never uses. Each one costs memory, CPU or network.
const DISABLED_FEATURES: &str = "OptimizationGuideModelDownloading,OptimizationHintsFetching,\
OptimizationTargetPrediction,OptimizationHints,OnDeviceModelPerformanceParams,Translate,\
MediaRouter,DialMediaRouteProvider,AutofillServerCommunication,InterestFeedContentSuggestions,\
CertificateTransparencyComponentUpdater,SafeBrowsingDownloadProtection,PrivacySandboxSettings4,\
SpareRendererForSitePerProcess,BackForwardCache";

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
    // Ad-hoc signed builds change identity on every build; the real keychain
    // would prompt each time. Revisit when the app is properly signed.
    ("use-mock-keychain", None),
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
            for (name, value) in SWITCHES {
                let name = CefString::from(*name);
                match value {
                    Some(value) => command_line
                        .append_switch_with_value(Some(&name), Some(&CefString::from(*value))),
                    None => command_line.append_switch(Some(&name)),
                }
            }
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
            crate::tabs::context_ready();
        }

        // Called from any thread: hop to the main queue.
        fn on_schedule_message_pump_work(&self, delay_ms: i64) {
            schedule_pump(delay_ms.max(0) as u64);
        }
    }
}

// libdispatch, to run the pump on the main thread after a delay.
#[repr(C)]
struct DispatchQueue {
    _private: [u8; 0],
}
unsafe extern "C" {
    static _dispatch_main_q: DispatchQueue;
    fn dispatch_time(when: u64, delta: i64) -> u64;
    fn dispatch_after_f(
        when: u64,
        queue: *const DispatchQueue,
        context: *mut c_void,
        work: extern "C" fn(*mut c_void),
    );
}

extern "C" fn pump(_: *mut c_void) {
    do_message_loop_work();
}

pub fn schedule_pump(delay_ms: u64) {
    unsafe {
        let when = dispatch_time(0, (delay_ms * 1_000_000) as i64);
        dispatch_after_f(when, &raw const _dispatch_main_q, std::ptr::null_mut(), pump);
    }
}
