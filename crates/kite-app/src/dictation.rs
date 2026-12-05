//! On-device dictation for the composer: SFSpeechRecognizer (requiresOnDeviceRecognition) fed
//! from AVAudioEngine's microphone tap. Push to talk: `dictation_start`, `dictation_stop`.
//! `kite.dictation`: { state = "idle" | "listening" | "error", text, final, error? }.
use crate::{agent_runner, main_thread};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use serde_json::json;
use std::cell::RefCell;

#[link(name = "Speech", kind = "framework")]
unsafe extern "C" {}
#[link(name = "AVFAudio", kind = "framework")]
unsafe extern "C" {}

/// SFSpeechRecognizerAuthorizationStatusAuthorized.
const AUTHORIZED: isize = 3;

struct Live {
    engine: Retained<AnyObject>,
    request: Retained<AnyObject>,
    _recognizer: Retained<AnyObject>,
    _task: Retained<AnyObject>,
}

thread_local! {
    static LIVE: RefCell<Option<Live>> = const { RefCell::new(None) };
}

fn publish(state: &str, text: &str, done: bool, error: Option<String>) {
    agent_runner::set_shared("kite.dictation", json!({"state": state, "text": text, "final": done, "error": error}));
}

pub fn publish_idle() {
    publish("idle", "", false, None);
}

/// Main thread. Asks for speech permission the first time (macOS shows its prompt).
pub fn start() {
    if LIVE.with(|l| l.borrow().is_some()) {
        return;
    }
    let block = RcBlock::new(|status: isize| {
        main_thread::run(move || {
            if status == AUTHORIZED {
                if let Err(e) = begin() {
                    publish("error", "", false, Some(e));
                }
            } else {
                publish("error", "", false, Some("Speech recognition is off for Kite (System Settings > Privacy & Security > Speech Recognition)".into()));
            }
        });
    });
    let _: () = unsafe { msg_send![class!(SFSpeechRecognizer), requestAuthorization: &*block] };
}

fn begin() -> Result<(), String> {
    unsafe {
        let recognizer: Retained<AnyObject> = msg_send![class!(SFSpeechRecognizer), new];
        let available: bool = msg_send![&*recognizer, isAvailable];
        let on_device: bool = msg_send![&*recognizer, supportsOnDeviceRecognition];
        if !available || !on_device {
            return Err("On-device dictation is not available for this language on this Mac".into());
        }
        let request: Retained<AnyObject> = msg_send![class!(SFSpeechAudioBufferRecognitionRequest), new];
        let _: () = msg_send![&*request, setShouldReportPartialResults: true];
        let _: () = msg_send![&*request, setRequiresOnDeviceRecognition: true];

        let engine: Retained<AnyObject> = msg_send![class!(AVAudioEngine), new];
        let input: Retained<AnyObject> = msg_send![&*engine, inputNode];
        let format: Retained<AnyObject> = msg_send![&*input, outputFormatForBus: 0usize];
        let feed = request.clone();
        let tap = RcBlock::new(move |buffer: *mut AnyObject, _when: *mut AnyObject| {
            let _: () = msg_send![&*feed, appendAudioPCMBuffer: buffer];
        });
        let _: () = msg_send![&*input, installTapOnBus: 0usize, bufferSize: 1024u32, format: &*format, block: &*tap];
        let _: () = msg_send![&*engine, prepare];
        let started: bool = msg_send![&*engine, startAndReturnError: std::ptr::null_mut::<*mut AnyObject>()];
        if !started {
            let _: () = msg_send![&*input, removeTapOnBus: 0usize];
            return Err("Could not start the microphone (is Kite allowed to use it?)".into());
        }

        let handler = RcBlock::new(|result: *mut AnyObject, error: *mut AnyObject| {
            let (text, done) = match result.as_ref() {
                Some(r) => {
                    let t: Retained<AnyObject> = msg_send![r, bestTranscription];
                    let s: Retained<NSString> = msg_send![&*t, formattedString];
                    let done: bool = msg_send![r, isFinal];
                    (s.to_string(), done)
                }
                None => (String::new(), true),
            };
            let failed = result.is_null() && !error.is_null();
            main_thread::run(move || {
                if failed {
                    finish();
                    publish("error", "", false, Some("Dictation stopped".into()));
                } else if done {
                    finish();
                    publish("idle", &text, true, None);
                } else {
                    publish("listening", &text, false, None);
                }
            });
        });
        let task: Retained<AnyObject> = msg_send![&*recognizer, recognitionTaskWithRequest: &*request, resultHandler: &*handler];
        LIVE.with(|l| *l.borrow_mut() = Some(Live { engine, request, _recognizer: recognizer, _task: task }));
    }
    publish("listening", "", false, None);
    Ok(())
}

/// Main thread. Stops listening; the final text arrives as `kite.dictation` with `final = true`.
pub fn stop() {
    LIVE.with(|l| {
        if let Some(live) = l.borrow().as_ref() {
            unsafe {
                let _: () = msg_send![&*live.engine, stop];
                let input: Retained<AnyObject> = msg_send![&*live.engine, inputNode];
                let _: () = msg_send![&*input, removeTapOnBus: 0usize];
                let _: () = msg_send![&*live.request, endAudio];
            }
        }
    });
}

fn finish() {
    stop();
    LIVE.with(|l| l.borrow_mut().take());
}
