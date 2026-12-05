//! On-device dictation for the composer: SFSpeechRecognizer (requiresOnDeviceRecognition) fed
//! from AVAudioEngine's microphone tap. `dictation_start`, `dictation_stop` (the composer's mic: hold to talk, or
//! click to start and click again). The first start asks macOS for Speech Recognition, then the Microphone; a stop
//! that comes while macOS still asks wins (nothing starts listening after it).
//! `kite.dictation`: { state = "idle" | "listening" | "error", text, final, error?, target }: `target` is who
//! started it (`dictation_start {target}`: "composer" | "newtab"); only that one takes the words.
use crate::{agent_runner, main_thread};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use serde_json::json;
use std::cell::{Cell, RefCell};

#[link(name = "Speech", kind = "framework")]
unsafe extern "C" {}
#[link(name = "AVFAudio", kind = "framework")]
unsafe extern "C" {}
#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {}

/// SFSpeechRecognizerAuthorizationStatusAuthorized, AVAuthorizationStatusAuthorized.
const AUTHORIZED: isize = 3;
/// AVAuthorizationStatusNotDetermined.
const NOT_ASKED: isize = 0;

struct Live {
    engine: Retained<AnyObject>,
    request: Retained<AnyObject>,
    _recognizer: Retained<AnyObject>,
    _task: Retained<AnyObject>,
}

thread_local! {
    static LIVE: RefCell<Option<Live>> = const { RefCell::new(None) };
    /// Started and not stopped yet (macOS may still be asking for permission).
    static WANTED: Cell<bool> = const { Cell::new(false) };
    /// Who started it ("composer" | "newtab").
    static TARGET: RefCell<String> = RefCell::new("composer".into());
}

fn publish(state: &str, text: &str, done: bool, error: Option<String>) {
    let target = TARGET.with(|t| t.borrow().clone());
    agent_runner::set_shared("kite.dictation", json!({"state": state, "text": text, "final": done, "error": error, "target": target}));
}

pub fn publish_idle() {
    publish("idle", "", false, None);
}

/// Main thread. Asks for speech permission the first time (macOS shows its prompt).
pub fn start(target: &str) {
    WANTED.with(|w| w.set(true));
    if LIVE.with(|l| l.borrow().is_some()) {
        return;
    }
    TARGET.with(|t| *t.borrow_mut() = target.to_string());
    publish("listening", "", false, None);
    let block = RcBlock::new(|status: isize| {
        main_thread::run(move || {
            if status == AUTHORIZED {
                with_microphone();
            } else {
                fail("Speech recognition is off for Kite (System Settings › Privacy & Security › Speech Recognition)".into());
            }
        });
    });
    let _: () = unsafe { msg_send![class!(SFSpeechRecognizer), requestAuthorization: &*block] };
}

/// Main thread, speech allowed: the microphone next (macOS asks the first time), then listen.
fn with_microphone() {
    let audio = NSString::from_str("soun"); // AVMediaTypeAudio
    let status: isize = unsafe { msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: &*audio] };
    if status == AUTHORIZED {
        listen();
    } else if status == NOT_ASKED {
        let block = RcBlock::new(|granted: objc2::runtime::Bool| {
            let granted = granted.as_bool();
            main_thread::run(move || if granted { listen() } else { fail(MIC_OFF.into()) });
        });
        let _: () = unsafe { msg_send![class!(AVCaptureDevice), requestAccessForMediaType: &*audio, completionHandler: &*block] };
    } else {
        fail(MIC_OFF.into());
    }
}

const MIC_OFF: &str = "The microphone is off for Kite (System Settings › Privacy & Security › Microphone)";

/// Main thread: start listening, unless the user already let go (or a quick second press got there first).
fn listen() {
    if LIVE.with(|l| l.borrow().is_some()) {
        return;
    }
    if !WANTED.with(|w| w.get()) {
        publish_idle();
        return;
    }
    if let Err(e) = begin() {
        fail(e);
    }
}

fn fail(e: String) {
    WANTED.with(|w| w.set(false));
    publish("error", "", false, Some(e));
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
            let failed = match error.as_ref() {
                Some(e) if result.is_null() => {
                    let d: Retained<NSString> = msg_send![e, localizedDescription];
                    Some(d.to_string())
                }
                _ => None,
            };
            main_thread::run(move || {
                if let Some(why) = failed {
                    finish();
                    publish("error", "", false, Some(why));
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

/// Main thread. Stops listening; the final text arrives as `kite.dictation` with `final = true`. Not listening
/// (macOS still asking, or an error shown): back to idle.
pub fn stop() {
    WANTED.with(|w| w.set(false));
    if LIVE.with(|l| l.borrow().is_none()) {
        publish_idle();
        return;
    }
    end_audio();
}

fn end_audio() {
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
    end_audio();
    LIVE.with(|l| l.borrow_mut().take());
}
