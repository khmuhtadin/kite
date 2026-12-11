//! Site permissions: camera, microphone, screen sharing, location, notifications, clipboard. A page asks
//! (CEF's permission handler), Kite's prompt answers (`kite.permission_prompt`, `answer_permission`), and the
//! answer is kept per site in `permissions.json` (`kite.site_permissions`, `reset_site_permission`).
//! Camera and microphone also need macOS's own consent: Kite asks for it before a site gets either.
use crate::tabs::TabId;
use cef::*;
use objc2::{class, msg_send, runtime::Bool};
use objc2_foundation::NSString;
use serde_json::{json, Value as Json};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
};

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {}

/// (kind, OnRequestMediaAccessPermission bits, OnShowPermissionPrompt bits).
const KINDS: &[(&str, u32, u32)] = &[
    ("camera", 2, 4 | 2),  // device video; camera stream, pan-tilt-zoom
    ("microphone", 1, 4096), // device audio; mic stream
    ("screen", 4 | 8, 0),  // desktop audio / video (screen sharing)
    ("location", 0, 256),
    ("notifications", 0, 32768),
    ("clipboard", 0, 16),
];

/// site -> kind -> allowed.
pub type Saved = BTreeMap<String, BTreeMap<String, bool>>;

/// The kinds `bits` asks for; None when it asks for anything Kite has no name for (CEF's default then).
fn kinds(bits: u32, media: bool) -> Option<Vec<&'static str>> {
    let mut rest = bits;
    let mut out = Vec::new();
    for (kind, m, p) in KINDS {
        let mask = if media { *m } else { *p };
        if bits & mask != 0 {
            out.push(*kind);
            rest &= !mask;
        }
    }
    (rest == 0 && !out.is_empty()).then_some(out)
}

/// A saved answer for all of `kinds` on `site`: a block of any one blocks; None when one was never answered.
pub fn decide(saved: &Saved, site: &str, kinds: &[&str]) -> Option<bool> {
    // Screen sharing asks every time (an allow is never kept: it would show the whole screen unasked).
    if kinds.contains(&"screen") {
        return None;
    }
    let answers = saved.get(site);
    let got: Vec<Option<bool>> = kinds.iter().map(|k| answers.and_then(|a| a.get(*k)).copied()).collect();
    if got.contains(&Some(false)) {
        return Some(false);
    }
    got.iter().all(|g| *g == Some(true)).then_some(true)
}

pub fn remember(saved: &mut Saved, site: &str, kinds: &[&str], allow: bool) {
    let answers = saved.entry(site.to_string()).or_default();
    for k in kinds {
        answers.insert(k.to_string(), allow);
    }
}

/// Forget one kind on `site`, or all of them (`kind` None).
pub fn reset(saved: &mut Saved, site: &str, kind: Option<&str>) {
    if let (Some(kind), Some(answers)) = (kind, saved.get_mut(site)) {
        answers.remove(kind);
        if !answers.is_empty() {
            return;
        }
    }
    saved.remove(site);
}

fn path() -> std::path::PathBuf {
    crate::data_dir().join("permissions.json")
}

fn load() -> Saved {
    std::fs::read_to_string(path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save(saved: &Saved) {
    if let Err(e) = std::fs::write(path(), serde_json::to_string_pretty(saved).unwrap()) {
        eprintln!("kite: permissions.json: {e}");
    }
    publish_saved(saved);
}

/// `kite.site_permissions`: { {site, kind, allow} }.
fn publish_saved(saved: &Saved) {
    let list: Vec<Json> = saved
        .iter()
        .flat_map(|(site, answers)| answers.iter().map(move |(kind, allow)| json!({"site": site, "kind": kind, "allow": allow})))
        .collect();
    crate::pages::publish("kite.site_permissions", Json::Array(list));
}

// ---------------------------------------------------------------- asking

enum Reply {
    /// getUserMedia / getDisplayMedia: all the requested bits, or none.
    Media(MediaAccessCallback, u32),
    /// Everything else; `prompt` is CEF's id, for its dismissal.
    Prompt(PermissionPromptCallback, u64),
}

impl Reply {
    fn send(self, allow: bool) {
        match self {
            Reply::Media(callback, bits) => callback.cont(if allow { bits } else { 0 }),
            Reply::Prompt(callback, _) => {
                callback.cont(if allow { PermissionRequestResult::ACCEPT } else { PermissionRequestResult::DENY })
            }
        }
    }
}

struct Pending {
    id: u64,
    tab: TabId,
    site: String,
    kinds: Vec<&'static str>,
    reply: Reply,
}

thread_local! {
    static PENDING: RefCell<Vec<Pending>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<u64> = const { Cell::new(1) };
    static OPENED: Cell<bool> = const { Cell::new(false) };
    /// macOS consent requests in flight: what to do with the answer.
    static WAITING: RefCell<HashMap<u64, Box<dyn FnOnce(bool)>>> = RefCell::new(HashMap::new());
}

fn next_id() -> u64 {
    NEXT.with(|n| n.replace(n.get() + 1))
}

/// At launch: the saved answers and no prompt.
pub fn install() {
    publish_saved(&load());
    publish_pending();
}

/// `kite.permission_prompt`: { {id, tab, site, kinds} }, the open questions.
fn publish_pending() {
    let list: Vec<Json> = PENDING.with(|p| {
        p.borrow().iter().map(|q| json!({"id": q.id, "tab": q.tab, "site": q.site, "kinds": q.kinds})).collect()
    });
    crate::pages::publish("kite.permission_prompt", Json::Array(list));
}

/// A page asks (main thread). A saved answer is used at once, else the prompt shows.
fn ask(tab: TabId, origin: &str, kinds: Vec<&'static str>, reply: Reply) {
    let site = crate::pages::site(origin);
    eprintln!("kite: permission: {site} asks for {kinds:?}");
    // file:, data: and opaque origins have no site to ask for or remember.
    if site.is_empty() {
        return reply.send(false);
    }
    match decide(&load(), &site, &kinds) {
        Some(allow) => grant(reply, kinds, allow),
        None => {
            // One question per tab: a newer one replaces the older (refused, after the borrow: CEF calls back).
            let old = PENDING.with(|p| {
                let mut p = p.borrow_mut();
                let old = p.iter().position(|q| q.tab == tab).map(|i| p.remove(i));
                p.push(Pending { id: next_id(), tab, site, kinds, reply });
                old
            });
            if let Some(old) = old {
                old.reply.send(false);
            }
            publish_pending();
        }
    }
}

/// `answer_permission` {id, allow, remember?}: remember (default true) keeps it for the site.
pub fn answer(id: u64, allow: bool, keep: bool) {
    let Some(q) = PENDING.with(|p| {
        let mut p = p.borrow_mut();
        p.iter().position(|q| q.id == id).map(|i| p.remove(i))
    }) else {
        return;
    };
    publish_pending();
    if keep && !q.kinds.contains(&"screen") {
        let mut saved = load();
        remember(&mut saved, &q.site, &q.kinds, allow);
        save(&saved);
    }
    grant(q.reply, q.kinds, allow);
}

/// `reset_site_permission` {site, kind?}.
pub fn reset_site(site: &str, kind: Option<&str>) {
    let mut saved = load();
    reset(&mut saved, site, kind);
    save(&saved);
}

/// Answer the page; an allow of camera or microphone first needs macOS's consent.
fn grant(reply: Reply, kinds: Vec<&'static str>, allow: bool) {
    if !allow {
        return reply.send(false);
    }
    let devices: Vec<&'static str> = kinds.into_iter().filter(|k| *k == "camera" || *k == "microphone").collect();
    consent(devices, Box::new(move |ok| reply.send(ok)));
}

/// AVCaptureDevice's authorization for each device, asked when macOS never did (its own prompt).
fn consent(mut devices: Vec<&'static str>, done: Box<dyn FnOnce(bool)>) {
    let Some(kind) = devices.pop() else { return done(true) };
    let media = NSString::from_str(if kind == "camera" { "vide" } else { "soun" });
    let status: isize = unsafe { msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: &*media] };
    eprintln!("kite: permission: macOS {kind} status {status}");
    match status {
        3 => consent(devices, done), // authorized
        0 => {
            // Not determined: macOS asks now; its answer arrives on another thread.
            let id = next_id();
            WAITING.with(|w| {
                w.borrow_mut().insert(id, Box::new(move |ok| if ok { consent(devices, done) } else { refused(kind, done) }))
            });
            let block = block2::RcBlock::new(move |granted: Bool| {
                let granted = granted.as_bool();
                crate::main_thread::run(move || {
                    if let Some(next) = WAITING.with(|w| w.borrow_mut().remove(&id)) {
                        next(granted);
                    }
                });
            });
            let _: () = unsafe { msg_send![class!(AVCaptureDevice), requestAccessForMediaType: &*media, completionHandler: &*block] };
        }
        _ => refused(kind, done), // denied or restricted
    }
}

/// macOS keeps the device from Kite: say where to turn it on.
fn refused(kind: &str, done: Box<dyn FnOnce(bool)>) {
    let (name, pane) = if kind == "camera" { ("camera", "Privacy_Camera") } else { ("microphone", "Privacy_Microphone") };
    let text = format!("macOS keeps the {name} from Kite. Turn Kite on in System Settings › Privacy & Security, then reload the page.");
    crate::agent_runner::notice(json!({"text": text, "kind": "error"}));
    // The pane opens once per launch: a page asking again and again doesn't keep popping it.
    if !OPENED.with(|o| o.replace(true)) {
        let _ = std::process::Command::new("open")
            .arg(format!("x-apple.systempreferences:com.apple.preference.security?{pane}"))
            .spawn();
    }
    done(false);
}

/// The tab navigated or closed: its open question is refused and goes away.
pub fn forget_tab(tab: TabId) {
    let gone: Vec<Pending> = PENDING.with(|p| {
        let mut p = p.borrow_mut();
        let (gone, kept) = p.drain(..).partition(|q| q.tab == tab);
        *p = kept;
        gone
    });
    if gone.is_empty() {
        return;
    }
    for q in gone {
        q.reply.send(false);
    }
    publish_pending();
}

/// CEF dismissed a prompt (navigation, tab closed): drop it unanswered.
fn dismissed(prompt: u64) {
    let removed = PENDING.with(|p| {
        let mut p = p.borrow_mut();
        let before = p.len();
        p.retain(|q| !matches!(q.reply, Reply::Prompt(_, id) if id == prompt));
        before != p.len()
    });
    if removed {
        publish_pending();
    }
}

wrap_permission_handler! {
    pub struct KitePermissions {
        tab: TabId,
    }

    impl PermissionHandler {
        fn on_request_media_access_permission(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> i32 {
            let (Some(callback), Some(kinds)) = (callback, kinds(requested_permissions, true)) else { return 0 };
            let origin = requesting_origin.map(|o| o.to_string()).unwrap_or_default();
            ask(self.tab, &origin, kinds, Reply::Media(callback.clone(), requested_permissions));
            1
        }

        fn on_show_permission_prompt(
            &self,
            _browser: Option<&mut Browser>,
            prompt_id: u64,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> i32 {
            let (Some(callback), Some(kinds)) = (callback, kinds(requested_permissions, false)) else { return 0 };
            let origin = requesting_origin.map(|o| o.to_string()).unwrap_or_default();
            ask(self.tab, &origin, kinds, Reply::Prompt(callback.clone(), prompt_id));
            1
        }

        fn on_dismiss_permission_prompt(&self, _browser: Option<&mut Browser>, prompt_id: u64, _result: PermissionRequestResult) {
            dismissed(prompt_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_from_bits() {
        assert_eq!(kinds(1 | 2, true), Some(vec!["camera", "microphone"]));
        assert_eq!(kinds(4096 | 4, false), Some(vec!["camera", "microphone"]));
        assert_eq!(kinds(8, true), Some(vec!["screen"]));
        assert_eq!(kinds(256, false), Some(vec!["location"]));
        assert_eq!(kinds(16384, false), None, "multiple downloads: CEF's default");
        assert_eq!(kinds(256 | 16384, false), None, "anything unnamed: CEF's default");
        assert_eq!(kinds(0, true), None);
    }

    #[test]
    fn answers_are_remembered_per_site() {
        let mut saved = Saved::new();
        let both = ["camera", "microphone"];
        assert_eq!(decide(&saved, "meet.google.com", &both), None);
        remember(&mut saved, "meet.google.com", &both, true);
        assert_eq!(decide(&saved, "meet.google.com", &both), Some(true));
        assert_eq!(decide(&saved, "meet.google.com", &["camera"]), Some(true));
        assert_eq!(decide(&saved, "zoom.us", &both), None, "another site asks again");
        assert_eq!(decide(&saved, "meet.google.com", &["camera", "location"]), None, "a new kind asks");
        remember(&mut saved, "meet.google.com", &["location"], false);
        assert_eq!(decide(&saved, "meet.google.com", &["camera", "location"]), Some(false), "one block blocks");

        reset(&mut saved, "meet.google.com", Some("location"));
        assert_eq!(decide(&saved, "meet.google.com", &["location"]), None);
        assert_eq!(decide(&saved, "meet.google.com", &both), Some(true), "the others stay");
        reset(&mut saved, "meet.google.com", None);
        assert!(saved.is_empty());
        remember(&mut saved, "meet.google.com", &["screen"], true);
        assert_eq!(decide(&saved, "meet.google.com", &["screen"]), None, "screen sharing always asks");
        reset(&mut saved, "meet.google.com", None);
        reset(&mut saved, "nowhere.com", Some("camera"));
        assert!(saved.is_empty());
    }

    #[test]
    fn saved_file_round_trips() {
        let mut saved = Saved::new();
        remember(&mut saved, "meet.google.com", &["camera"], true);
        let text = serde_json::to_string(&saved).unwrap();
        assert_eq!(text, r#"{"meet.google.com":{"camera":true}}"#);
        assert_eq!(serde_json::from_str::<Saved>(&text).unwrap(), saved);
    }
}
