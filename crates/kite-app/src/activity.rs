//! Agent activity: the tabs agents control, live. Each such tab is screencast (`host:cast<tab>`) while the
//! Activity view is open or the tab is in the background, the view lists them (`kite.activity`), and the open
//! chat's timeline goes out as `kite.timeline`. `changed()` (any thread) asks for a `sync` on the main thread,
//! which starts and stops screencasts and publishes what changed.
use crate::{agent_runner, cdp, click_preview, engine, main_thread, profiles, store_glue, tabs, tabs::TabId, timeline};
use kite_automation::{cursor, screencast, Cdp};
use serde_json::{json, Value as Json};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use zgx_script::ScriptHost;

pub const ACTIONS: &[&str] = &["toggle_activity", "focus_agent_tab"];

#[derive(Default)]
struct State {
    /// Tabs whose screencast runs, with the pacing of their acks.
    casting: HashMap<TabId, screencast::Throttle>,
    /// Tabs with a `host:cast<tab>` image.
    framed: HashSet<TabId>,
    /// What `sync` last published, to skip repeats.
    published: String,
}

thread_local! {
    /// The Activity view is open (`kite.activity_open`): it covers the pages.
    static OPEN: Cell<bool> = const { Cell::new(false) };
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// A `sync` is on its way.
static PENDING: AtomicBool = AtomicBool::new(false);

pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| agent_runner::invoke(name, &arg));
    }
    changed();
}

pub fn open() -> bool {
    OPEN.get()
}

/// A tab is being selected: the view gives way to its page (the caller lays out and publishes).
pub fn close() {
    OPEN.set(false);
}

fn set_open(open: bool) {
    OPEN.set(open);
    tabs::with(|t| t.changed());
}

/// Run `f`, an agent's doing (it opens or closes a tab, which selects one): the view stays as the user had it.
pub fn keep(f: impl FnOnce()) {
    let was = open();
    f();
    if was && !open() {
        set_open(true);
    }
}

pub fn invoke(name: &str, arg: &Json) -> bool {
    match name {
        "toggle_activity" => set_open(!open()),
        "focus_agent_tab" => {
            if let Some(tab) = arg["tab"].as_u64() {
                tabs::with(|t| {
                    t.select(tab);
                    t.focus_page();
                });
            }
        }
        _ => return false,
    }
    true
}

/// Agent tabs, their chats' status or steps changed (any thread).
pub fn changed() {
    if !PENDING.swap(true, Ordering::AcqRel) {
        main_thread::run(sync);
    }
}

fn sync() {
    PENDING.store(false, Ordering::Release);
    let open = open();
    let agent_tabs = tabs::with(|t| t.agent_tabs()).unwrap_or_default();

    // The visible page needs no screencast; a sleeping one has no page.
    // A finished agent's tab only while the view is open. The full-screen chat's Live pane pictures them all.
    let live = open || crate::fullscreen::on();
    let wanted: HashSet<TabId> =
        agent_tabs.iter().filter(|t| t.awake && (live || (!t.shown && !t.done))).map(|t| t.id).collect();
    let (start, stop, gone) = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let stop: Vec<TabId> = s.casting.keys().filter(|t| !wanted.contains(t)).copied().collect();
        let start: Vec<TabId> = wanted.iter().filter(|t| !s.casting.contains_key(t)).copied().collect();
        // Handed off or closed: its picture goes.
        let gone: Vec<TabId> = s.framed.iter().filter(|t| !agent_tabs.iter().any(|a| a.id == **t)).copied().collect();
        s.casting.retain(|t, _| wanted.contains(t));
        s.casting.extend(start.iter().map(|t| (*t, screencast::Throttle::default())));
        s.framed.retain(|t| !gone.contains(t));
        (start, stop, gone)
    });
    // A hidden page draws no frames: tabs.rs keeps the cast ones drawing (`casting`).
    if !start.is_empty() || !stop.is_empty() {
        tabs::with(|t| t.layout());
    }
    for tab in stop {
        cdp::post(tab, "Page.stopScreencast", json!({}));
    }
    for tab in start {
        cdp::TabCdp { tab }.subscribe(screencast::FRAME, Box::new(move |params| on_frame(tab, params)));
        cdp::post(tab, "Page.startScreencast", screencast::params());
    }
    for tab in gone {
        agent_runner::set_image(&format!("cast{tab}"), None);
    }

    let list: Vec<Json> = agent_tabs
        .iter()
        .filter_map(|t| {
            let chat = store_glue::with(|s| s.chat(t.chat))?;
            let steps: Vec<timeline::Step> = timeline::with(|tl| tl.steps(t.chat).iter().rev().take(4).rev().cloned().collect());
            let status = match agent_runner::status_of(t.chat) {
                "idle" if t.done => "done",
                status => status,
            };
            let framed = STATE.with(|s| s.borrow().framed.contains(&t.id));
            Some(json!({
                "tab": t.id,
                "chat": t.chat,
                "title": chat.title,
                "agent": chat.agent,
                "profile": profiles::of_tab(t.id),
                "step": steps.last().map(timeline::line),
                "status": status,
                "frame": framed.then(|| format!("host:cast{}", t.id)),
                "steps": steps.iter().map(|s| json!({"id": s.id, "tool": s.tool, "summary": s.summary, "at": s.at})).collect::<Vec<_>>(),
            }))
        })
        .collect();
    let steps = agent_runner::open_id().map_or(json!([]), |chat| timeline::with(|t| t.json(chat)));
    let all = json!([open, list, steps]);
    let text = all.to_string();
    if STATE.with(|s| std::mem::replace(&mut s.borrow_mut().published, text.clone())) != text {
        agent_runner::set_shared("kite.activity_open", all[0].clone());
        agent_runner::set_shared("kite.activity", all[1].clone());
        agent_runner::set_shared("kite.timeline", all[2].clone());
    }
}

/// The tab is screencast: its page must keep drawing while hidden (main thread).
pub fn casting(tab: TabId) -> bool {
    STATE.with(|s| s.borrow().casting.contains_key(&tab))
}

/// A page finished loading: a screencast started before a new tab's first page drew nothing, so it starts again
/// (main thread).
pub fn page_loaded(tab: TabId) {
    if casting(tab) {
        cdp::post(tab, "Page.startScreencast", screencast::params());
    }
}

/// The tab's browser went (closed, asleep) and with it its screencast (main thread, from `cdp::forget`).
pub fn forget(tab: TabId) {
    STATE.with(|s| s.borrow_mut().casting.remove(&tab));
}

/// A screencast frame (main thread, under a CEF callback): show it, and ask for the next one in a while.
fn on_frame(tab: TabId, params: &Json) {
    if kite_mcp::is_verifying(tab) { return; }
    let Some((jpeg, session)) = screencast::frame(params) else { return };
    let delay = STATE.with(|s| s.borrow_mut().casting.get_mut(&tab).map(|t| t.delay(Instant::now())));
    // A frame of a screencast that was stopped meanwhile.
    let Some(delay) = delay else { return };
    // A saved login was just filled in: the frame could show it (a "show password" page, a field's last letter).
    let shown = !crate::vault::just_filled(tab);
    if let Some(image) = click_preview::decode(&jpeg).filter(|_| shown) {
        // On the run loop: zgx may be borrowed under this callback.
        engine::run_after(Duration::ZERO, move || {
            if kite_mcp::is_verifying(tab) { return; }
            if let Some(host) = crate::pages::host() {
                host.image(&format!("cast{tab}"), Some(Arc::new(image)));
            }
            if STATE.with(|s| s.borrow_mut().framed.insert(tab)) {
                changed();
            }
        });
    }
    engine::run_after(delay, move || {
        main_thread::run(move || cdp::post(tab, "Page.screencastFrameAck", json!({"sessionId": session})));
    });
}

/// The agent no longer uses the tab (handed off, taken over, its turn done): its cursor goes (any thread).
pub fn drop_cursor(tab: TabId) {
    main_thread::run(move || cdp::post(tab, "Runtime.evaluate", json!({"expression": cursor::REMOVE_JS})));
}
