//! Tabs: one CEF browser per tab, each a child NSView of one container view
//! that the Luau layout places (`ui.host_view { name = "web" }`). Only the
//! active tab's view is shown.
//!
//! Sleep: a tab not shown for a while (tab_sleep.rs; default 20 minutes) closes its
//! browser and keeps its url, title, favicon and a screenshot taken as it was
//! last hidden; selecting it opens the url again. The active tab, and tabs
//! playing audio or using the camera or microphone, never sleep.
//!
//! Spaces, pins, folders, the archive, MRU order and split view live in
//! `tab_model` (pure, tested there); this file shows its result with CEF
//! views: the active tab (or every pane of its split) in the container, a
//! peek (a link ⇧-clicked) over it, and nothing while the ⌃Tab switcher is up.
//!
//! Threading: everything here runs on the main thread. CEF callbacks never
//! touch `Tabs` directly; they queue an `Ev` and post a drain to the main
//! queue, which runs from the run loop, where neither zgx nor `Tabs` is
//! borrowed. (Not `zgx::native_view::post`: zgx runs those with its frames,
//! and a locked or sleeping display draws none, which stalled tabs and CDP.)
use crate::tab_model::{self, split_rects, TabModel};
use kite_mcp::TabInfo;
use cef::*;
use objc2::rc::Retained;
use objc2_app_kit::{NSAutoresizingMaskOptions, NSEvent, NSEventModifierFlags, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use serde_json::json;
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use zgx_script::{ScriptHost, Shared, Value};

pub type TabId = u64;

/// A new tab: a blank page Kite hides, drawing its own new-tab view where the page is (ui/features/newtab.luau).
pub const NEW_TAB_URL: &str = "about:blank";
const SEARCH_URL: &str = "https://www.google.com/search?q=";
/// The background of a page that sets none (Chromium's white: dark text on Kite's dark color was unreadable).
const PAGE_BACKGROUND: u32 = 0xFF_FF_FF_FF;

pub static CONTEXT_READY: AtomicBool = AtomicBool::new(false);
/// Browsers created and not yet destroyed (quit waits for zero).
pub static LIVE_BROWSERS: AtomicUsize = AtomicUsize::new(0);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
/// What `browser_api` reads from other threads.
pub static SNAPSHOT: Mutex<Vec<TabInfo>> = Mutex::new(Vec::new());
/// The session as saved at quit (store_glue::save_session): `{model, tabs, active}`.
pub static SESSION: Mutex<serde_json::Value> = Mutex::new(serde_json::Value::Null);
/// When quitting started (the log times each step of it).
pub static QUIT_AT: Mutex<Option<std::time::Instant>> = Mutex::new(None);
/// The saved session was read back (restore): until then, saving would overwrite it with an empty one.
pub static RESTORED: AtomicBool = AtomicBool::new(false);
/// The peek's browser id (0: none), for its Esc (KiteKeyboard).
pub static PEEK: AtomicU64 = AtomicU64::new(0);
/// Points between split panes.
const SPLIT_GAP: f64 = 6.0;
/// Points between the content's edges and a peek (its top room holds the peek's header card: tabtools.luau).
const PEEK_INSET: (f64, f64) = (20.0, 74.0);
/// An extension popup's page: in from the content's left, and from its top (under the popup's header; tabtools.luau
/// `popupFrame`).
const POPUP_INSET: (f64, f64) = (12.0, 60.0);
/// Chrome's popup limits.
const POPUP_MIN: (i32, i32) = (25, 25);
const POPUP_MAX: (i32, i32) = (800, 600);

pub fn next_id() -> TabId {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

/// Events from CEF (and other threads) to the tab model.
pub enum Ev {
    Ready,
    Title(TabId, String),
    Url(TabId, String),
    FaviconUrl(TabId, String),
    /// A page's favicon: RGBA pixels and the same as PNG.
    Favicon(TabId, u32, u32, Vec<u8>, Vec<u8>),
    Progress(TabId, f64),
    Loading { tab: TabId, loading: bool, back: bool, forward: bool },
    /// A link opened in a new tab, from tab `.0` (the new tab joins its profile).
    Popup(TabId, String),
    /// A link ⇧-clicked: open it in a peek over the page.
    Peek(String),
    ClosePeek(TabId),
    /// An extension popup's page wants this size (on_auto_resize).
    PopupSize(TabId, f64, f64),
    /// The page uses the camera or microphone.
    Capturing(TabId, bool),
    /// A page took the keyboard (a click in it): a split pane becomes the active tab.
    Focused(TabId),
    /// A screenshot (JPEG) of the tab, taken as it was hidden.
    Shot(TabId, i32, Vec<u8>),
    /// Whether a tab about to sleep plays audio (it then stays awake).
    Playing(TabId, i32, bool),
    Command(&'static str),
    #[allow(dead_code)]
    Open(TabId, String),
    #[allow(dead_code)]
    Close(TabId),
    /// CEF is ready to close a browser (do_close): tear its view down.
    Detach(Retained<NSView>),
    /// A tab's browser finished closing (on_before_close), including a page-initiated close.
    BrowserClosed(TabId, i32),
    /// A browser finished closing (including standalone popup windows).
    Closed,
    /// A meeting's mini window opened or closed (popups.rs): its tab draws while it is open.
    Floating,
    Quit,
}

thread_local! {
    static TABS: RefCell<Option<Tabs>> = const { RefCell::new(None) };
    static EVENTS: RefCell<Vec<Ev>> = const { RefCell::new(Vec::new()) };
}

/// Queue an event for the tab model (main thread only).
pub fn send(ev: Ev) {
    EVENTS.with(|events| events.borrow_mut().push(ev));
    crate::engine::run_after(Duration::ZERO, drain);
}

pub fn request_quit() {
    // Settings › General › Confirm before quitting: ask first (a modal, from a zgx frame).
    if crate::browser_prefs::confirm_quit() {
        zgx::native_view::post(|| {
            if crate::browser_prefs::ask_quit() {
                send(Ev::Quit);
            }
        });
        return;
    }
    send(Ev::Quit);
}

fn drain() {
    // Inside a `with` (a nested run loop under a CEF call): try again later.
    if busy() {
        crate::engine::run_after(Duration::from_millis(1), drain);
        return;
    }
    loop {
        let batch = EVENTS.with(|events| std::mem::take(&mut *events.borrow_mut()));
        if batch.is_empty() {
            return;
        }
        for ev in batch {
            // A command runs Luau, which may call back into `with`.
            if let Ev::Command(id) = ev {
                focus_ui_for(id);
                let host = TABS.with(|tabs| tabs.borrow().as_ref().map(|t| t.host.clone()));
                if let Some(host) = host {
                    host.run_command(id);
                }
                continue;
            }
            with(|tabs| tabs.apply(ev));
        }
    }
}

/// Commands that put the keyboard in one of Kite's own fields (the omnibox, the new tab's field, the palette, the
/// composer). Run from a page (its shortcut or the menu bar), the page would keep the keys AppKit sends: the
/// window's own view takes them back first.
pub fn focus_ui_for(command: &str) {
    if !["focus_omnibox", "new_tab", "open_palette", "quick_search", "new_chat", "toggle_panel"].contains(&command) {
        return;
    }
    with(|t| t.focus_ui());
}

/// A tab is dragged over the page (Tabs::split_preview).
static SPLIT_PREVIEW: AtomicBool = AtomicBool::new(false);

/// Freeze only width, never tab visibility. The first fold starts at an endpoint. A reversal
/// starts partway through, so adding the full sidebar width again would overshoot.
#[derive(Default)]
struct SidebarFold {
    peak: Option<f64>,
    generation: u64,
}

impl SidebarFold {
    fn start(&mut self, current: f64, grow: f64) -> u64 {
        self.peak = Some(match self.peak {
            None => current + grow.max(0.0),
            Some(peak) => peak.max(current),
        });
        self.generation = self.generation.wrapping_add(1);
        self.generation
    }

    fn width(&self, current: f64) -> f64 {
        self.peak.map_or(current, |peak| peak.max(current))
    }

    fn finish(&mut self, generation: u64) -> bool {
        self.generation == generation && self.peak.take().is_some()
    }
}

/// The tab model is borrowed (a nested run loop under a CEF call).
pub fn busy() -> bool {
    TABS.with(|tabs| tabs.try_borrow_mut().is_err())
}

/// Run `f` on the tab model, if the window made one.
pub fn with<R>(f: impl FnOnce(&mut Tabs) -> R) -> Option<R> {
    TABS.with(|tabs| tabs.borrow_mut().as_mut().map(f))
}

pub fn install(tabs: Tabs) {
    TABS.with(|t| *t.borrow_mut() = Some(tabs));
}

/// What an awake tab holds; a sleeping tab has none of it.
struct Live {
    browser: Browser,
    browser_id: i32,
    capture_started: Option<Instant>,
    view: Retained<NSView>,
    /// Screenshot and audio-check replies (dropping it unregisters).
    _devtools: Registration,
}

struct Tab {
    id: TabId,
    live: Option<Live>,
    title: String,
    url: String,
    favicon: Option<String>,
    loading: bool,
    progress: f64,
    can_back: bool,
    can_forward: bool,
    /// When the tab was last shown.
    seen: Instant,
    capturing: bool,
    /// `host:shot<id>` is set (asleep, or awake and still loading).
    shot_shown: bool,
    /// Half-size sleep placeholder. The compressed JPEG is not retained after decoding.
    picture: Option<Arc<zgx::image::ImageData>>,
    /// Its hover card: `host:preview<id>` (previews.rs), taken when it was last hidden.
    preview: Option<String>,
}

impl Tab {
    /// A tab with no browser (yet).
    fn asleep(id: TabId, url: &str) -> Tab {
        Tab {
            id,
            live: None,
            title: String::new(),
            url: url.to_string(),
            favicon: None,
            loading: false,
            progress: 0.0,
            can_back: false,
            can_forward: false,
            seen: Instant::now(),
            capturing: false,
            shot_shown: false,
            picture: None,
            preview: None,
        }
    }

    /// Capture once while visible, for both preview sizes. Don't stack full-resolution screenshots if a
    /// tab switches rapidly. A lost renderer reply does not prevent later captures indefinitely.
    fn capture(&mut self) {
        if crate::private::is_locked(self.id) || kite_mcp::is_verifying(self.id) { return; }
        let Some(live) = &mut self.live else { return };
        if live.capture_started.is_some_and(|at| at.elapsed() < Duration::from_secs(5)) {
            return;
        }
        if devtools(&live.browser, SHOT_ID, "Page.captureScreenshot", json!({"format": "jpeg", "quality": 70})) {
            live.capture_started = Some(Instant::now());
            self.preview = Some(format!("host:preview{}", self.id));
        }
    }

    /// A meeting (the page uses the camera or microphone) left behind: the page's own mini window opens (Google
    /// Meet's, with its buttons), or else its largest playing video floats in a picture-in-picture window (`on`).
    /// Back in the tab, the window closes.
    fn float_meeting(&self, on: bool) {
        if (on && !self.capturing) || crate::private::is_locked(self.id) || kite_mcp::is_verifying(self.id) { return; }
        let Some(live) = &self.live else { return };
        // `userGesture`: a page may only ask for picture-in-picture after a click.
        let (id, code) = if on { (PIP_ID, PIP_ENTER_JS) } else { (PIP_QUIET_ID, PIP_EXIT_JS) };
        devtools(&live.browser, id, "Runtime.evaluate", json!({"expression": code, "userGesture": true, "returnByValue": true, "awaitPromise": true}));
    }

    fn discard_images(&mut self, host: &ScriptHost) {
        if let Some(live) = &mut self.live {
            live.capture_started = None;
        }
        self.picture = None;
        self.preview = None;
        self.shot_shown = false;
        self.favicon = None;
        for key in ["shot", "preview", "cast", "fav"] {
            host.image(&format!("{key}{}", self.id), None);
        }
    }

    fn set_url(&mut self, url: String) {
        // Another site: its icon comes with its own favicon event.
        if host(&self.url) != host(&url) {
            self.favicon = None;
        }
        self.url = url;
    }
}

/// The sidebar, switcher and hover cards share this snapshot. Keep the row in its
/// usual place but never use a locked page's title, URL fallback or image handles.
fn tab_row(t: &Tab, model: &TabModel, active: Option<TabId>, locked: bool, shielded: bool) -> serde_json::Value {
    let (agent_chat, agent_done) = crate::orchestra::tab_owner(t.id);
    let place = model.place(t.id);
    let title = if locked {
        "Locked private tab"
    } else if shielded {
        "Private input"
    } else if t.url == NEW_TAB_URL {
        "New Tab"
    } else if t.title.is_empty() {
        &t.url
    } else {
        &t.title
    };
    json!({
        "id": t.id,
        "title": title,
        "url": if locked { String::new() } else if shielded { crate::secure_target::display_origin(&t.url) } else { t.url.clone() },
        "favicon": t.favicon.as_ref().filter(|_| !locked),
        "loading": !locked && t.loading,
        "progress": if locked { 0.0 } else { t.progress },
        "active": Some(t.id) == active,
        "can_back": !locked && t.can_back,
        "can_forward": !locked && t.can_forward,
        "sleeping": t.live.is_none(),
        "screenshot": (!locked && t.shot_shown).then(|| format!("host:shot{}", t.id)),
        "agent_chat": agent_chat,
        "agent_done": agent_done,
        "agent_group": crate::orchestra::tab_group(t.id),
        "space": place.map(|p| p.space),
        "pinned": place.is_some_and(|p| p.pinned),
        "folder": place.and_then(|p| p.folder),
        "bookmark": place.and_then(|p| p.bookmark),
        "visible": model.visible(t.id),
        "folded": !model.unfolded(t.id),
        "used": place.map(|p| p.used),
        "preview": t.preview.as_ref().filter(|_| !locked && Some(t.id) != active),
        "profile": crate::profiles::of_tab(t.id),
        "badge": if locked || shielded { None } else { crate::sidebar::badge(&t.title) },
    })
}

fn persistable(id: TabId) -> bool {
    !crate::private::is_private(id) && !crate::secure_target::protected(id)
}

/// The model can also contain URLs (pinned homes). Project only the public tabs
/// into the saved model without changing the open window or its live pins.
fn session_snapshot(model: &TabModel, public: &[TabInfo], closed: &[crate::closed::Closed]) -> serde_json::Value {
    let keep: std::collections::HashSet<_> = public.iter().map(|t| t.id).collect();
    let mut saved = std::borrow::Cow::Borrowed(model);
    if model.places.iter().any(|p| !keep.contains(&p.id)) {
        let copy = saved.to_mut();
        copy.places.retain(|p| keep.contains(&p.id));
        copy.mru.retain(|id| keep.contains(id));
        if model.split.iter().any(|id| !keep.contains(id)) {
            // Same as removing the omitted panes on restore. A public-only split
            // keeps its custom ratios even when other private tabs are open.
            let panes: Vec<_> = model.split.iter().copied().filter(|id| keep.contains(id)).collect();
            copy.set_split(&panes);
        }
    }
    let active = public.iter().find(|t| t.active).map(|t| t.id);
    let tabs: Vec<_> = public.iter().map(|t| json!({"id": t.id, "url": t.url, "title": t.title, "profile": t.profile})).collect();
    json!({"model": saved.as_ref(), "tabs": tabs, "active": active, "closed": closed})
}

/// A tab an agent controls: its chat, whether that chat finished, and whether the tab has a page (is awake)
/// and is on screen.
pub struct AgentTab {
    pub id: TabId,
    pub chat: i64,
    pub done: bool,
    pub awake: bool,
    pub shown: bool,
}

pub struct Tabs {
    tabs: Vec<Tab>,
    active: Option<TabId>,
    fold: SidebarFold,
    container: Retained<NSView>,
    host: ScriptHost,
    state: Shared,
    window: zgx_desktop::WindowHandle,
    quitting: bool,
    /// Spaces, pins, folders, archive, MRU, split (tab_model.rs).
    pub model: TabModel,
    /// The page a link ⇧-clicked opened over the active one.
    peek: Option<Tab>,
    /// Some: the peek is an extension's popup, this size (points): a small card by the top left, sized to its page
    /// as Chrome sizes popups (CEF's auto-resize, `on_auto_resize`).
    popup: Option<(f64, f64)>,
    /// The popup's extension, for its header.
    popup_name: String,
    /// ⌃Tab: the tabs in MRU order and the one picked so far.
    switcher: Option<(Vec<TabId>, usize)>,
    /// tidy_tabs is asking the agent.
    pub tidying: bool,
    /// Recently closed tabs, newest first (closed.rs).
    pub closed: Vec<crate::closed::Closed>,
}

impl Tabs {
    pub fn new(container: Retained<NSView>, host: ScriptHost, window: zgx_desktop::WindowHandle) -> Self {
        let state = host.shared("kite.tabs", Value::from_json("[]").unwrap());
        host.shared("kite.live", true);
        Self {
            tabs: Vec::new(),
            active: None,
            fold: SidebarFold::default(),
            container,
            host,
            state,
            window,
            quitting: false,
            model: TabModel::default(),
            peek: None,
            popup: None,
            popup_name: String::new(),
            switcher: None,
            tidying: false,
            closed: Vec::new(),
        }
    }

    fn apply(&mut self, ev: Ev) {
        match ev {
            Ev::Ready => {
                if self.tabs.is_empty() {
                    self.restore(crate::store_glue::saved_session());
                }
            }
            Ev::Title(id, title) => {
                self.update(id, |t| t.title = title);
                // The visit was recorded at load end, maybe before its title came.
                if let Some(t) = self.tabs.iter().find(|t| t.id == id && !t.loading && !crate::private::is_private(t.id) && !kite_mcp::is_verifying(t.id)) {
                    crate::store_glue::visit_title(&t.url, &t.title);
                }
            }
            Ev::Url(id, url) => {
                self.update(id, |t| t.set_url(url));
                // To or from a new tab: its page shows or hides.
                self.layout();
            }
            Ev::FaviconUrl(id, url) => {
                if crate::private::is_locked(id) || kite_mcp::is_verifying(id) { return; }
                if let Some(live) = self.tabs.iter().find(|t| t.id == id).and_then(|t| t.live.as_ref()) {
                    let mut callback = FaviconDownload::new(id);
                    let Some(host) = live.browser.host() else { return };
                    host.download_image(
                        Some(&CefString::from(url.as_str())),
                        1,
                        32,
                        0,
                        Some(&mut callback),
                    );
                }
            }
            Ev::Favicon(id, w, h, pixels, png) => {
                if crate::private::is_locked(id) || kite_mcp::is_verifying(id) { return; }
                // A late download must not recreate an image for a closed tab.
                if !self.tabs.iter().any(|t| t.id == id && t.live.is_some()) {
                    return;
                }
                // A bookmarked site's icon is kept (sidebar.rs), not a private tab's.
                if let Some(t) = self.tabs.iter().find(|t| t.id == id && !crate::private::is_private(t.id)) {
                    crate::sidebar::site_icon(&crate::pages::site(&t.url), &png);
                }
                let Ok(image) = zgx::image::ImageData::new(w, h, pixels) else { return };
                let name = format!("fav{id}");
                self.host.image(&name, Some(Arc::new(image)));
                self.update(id, |t| t.favicon = Some(format!("host:{name}")));
            }
            Ev::Progress(id, p) => self.update(id, |t| t.progress = p),
            Ev::Loading { tab, loading, back, forward } => {
                let host = self.host.clone();
                self.update(tab, |t| {
                    t.loading = loading;
                    t.can_back = back;
                    t.can_forward = forward;
                    if loading {
                        t.progress = t.progress.min(0.1);
                    }
                    // A woken tab shows its screenshot until the page is back.
                    if !loading && t.shot_shown && t.live.is_some() {
                        host.image(&format!("shot{}", t.id), None);
                        t.shot_shown = false;
                    }
                });
                if let Some(t) = self.tabs.iter().find(|t| t.id == tab && !loading && !crate::private::is_private(t.id) && !kite_mcp::is_verifying(t.id)) {
                    crate::store_glue::visit(&t.url, &t.title);
                }
                if !loading {
                    crate::sidebar::page_loaded();
                }
            }
            Ev::Popup(from, url) => {
                if crate::secure_target::protected(from) { return; }
                let id = next_id();
                crate::profiles::set_tab(id, &crate::profiles::of_tab(from));
                self.open(id, &url);
            }
            Ev::Peek(url) => self.open_peek(&url),
            Ev::ClosePeek(id) => {
                if self.peek_id() == Some(id) {
                    self.close_peek();
                }
            }
            Ev::PopupSize(id, w, h) => {
                if self.popup.is_some() && self.peek_id() == Some(id) {
                    self.popup = Some((w, h));
                    self.layout();
                    self.publish_model();
                }
            }
            Ev::Capturing(id, on) => self.update(id, |t| t.capturing = on),
            Ev::Focused(id) => {
                if crate::private::is_locked(id) { return; }
                if self.active != Some(id) && self.peek.is_none() && self.active.is_some_and(|a| self.model.split.contains(&a)) && self.model.split.contains(&id) {
                    self.select(id);
                }
            }
            Ev::Shot(id, browser_id, jpeg) => {
                if crate::private::is_locked(id) || kite_mcp::is_verifying(id) { return; }
                let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else { return };
                let Some(live) = t.live.as_mut().filter(|l| l.browser_id == browser_id) else { return };
                if live.capture_started.take().is_none() { return; }
                let Some((picture, preview)) = decode_shot(&jpeg) else { return };
                t.picture = Some(Arc::new(picture));
                self.host.image(&format!("preview{id}"), Some(Arc::new(preview)));
            }
            Ev::Playing(id, browser_id, playing) => {
                if !playing && self.tabs.iter().any(|t| t.id == id && t.live.as_ref().is_some_and(|l| l.browser_id == browser_id)) {
                    self.put_to_sleep(id);
                }
            }
            Ev::Open(id, url) => self.open(id, &url),
            Ev::Close(id) => self.close(id),
            Ev::Command(_) => unreachable!("handled in drain"),
            Ev::Detach(view) => view.removeFromSuperview(),
            Ev::BrowserClosed(id, browser_id) => {
                // A tab can already be awake in a new browser when the old one's close arrives.
                let tab = self.tabs.iter_mut().chain(&mut self.peek).find(|t| t.id == id);
                if let Some(t) = tab.filter(|t| t.live.is_some()) {
                    if t.live.as_ref().is_some_and(|l| l.browser_id != browser_id) {
                        return;
                    }
                    // The page closed itself. Drop the old handle without asking CEF to close twice.
                    t.live = None;
                    if self.peek_id() == Some(id) {
                        self.close_peek();
                    } else {
                        self.close_remembered(id);
                    }
                }
                crate::permissions::forget_tab(id);
                if !self.tabs.iter().any(|t| t.id == id) { crate::secure_target::closed(id); }
            }
            Ev::Closed => {
                if self.quitting && LIVE_BROWSERS.load(Ordering::Acquire) == 0 {
                    self.window.close();
                }
            }
            Ev::Floating => self.layout(),
            Ev::Quit => self.quit(),
        }
    }

    fn update(&mut self, id: TabId, f: impl FnOnce(&mut Tab)) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            f(tab);
            self.publish();
        } else if let Some(peek) = self.peek.as_mut().filter(|p| p.id == id) {
            f(peek);
            self.publish_model();
        }
    }

    /// Push the tabs to Luau (`kite.tabs`, sidebar order: pinned first), the
    /// cross-thread snapshot and the session saved at quit.
    pub fn publish(&self) {
        // Clear the previous popup before exposing a tab switch, redirect or new shield to Luau.
        crate::sidebar::clear_stale_site_info(&self.host, self.active.and_then(|id| self.sidebar_page(id)));
        let order = self.order();
        let list: Vec<_> = order
            .iter()
            .filter_map(|id| self.tabs.iter().find(|t| t.id == *id))
            .map(|t| tab_row(t, &self.model, self.active, crate::private::is_locked(t.id), crate::secure_target::protected(t.id)))
            .collect();
        self.state.set(Value::from_json(&serde_json::Value::Array(list).to_string()).unwrap());
        // One allowlist for agents and the saved session, including pinned places.
        let public: Vec<_> = self
            .tabs
            .iter()
            .filter(|t| persistable(t.id))
            .map(|t| TabInfo {
                id: t.id,
                url: t.url.clone(),
                title: t.title.clone(),
                active: Some(t.id) == self.active,
                profile: crate::profiles::of_tab(t.id),
            })
            .collect();
        if !self.quitting {
            *SESSION.lock().unwrap() = session_snapshot(&self.model, &public, &self.closed);
        }
        *SNAPSHOT.lock().unwrap() = public;
        crate::activity::changed();
    }

    /// The tabs agents control (activity.rs).
    pub fn agent_tabs(&self) -> Vec<AgentTab> {
        let tab = |t: &Tab| {
            let (chat, done) = crate::orchestra::tab_owner(t.id);
            Some(AgentTab { id: t.id, chat: chat?, done, awake: t.live.is_some(), shown: self.shown(t.id) })
        };
        self.tabs.iter().filter(|t| !kite_mcp::is_verifying(t.id)).filter_map(tab).collect()
    }

    /// Push everything but the tabs: spaces, folders, archive, split, peek, switcher.
    fn publish_model(&self) {
        let m = &self.model;
        let set = |key: &str, value: serde_json::Value| {
            self.host.shared(key, Value::Nil).set(Value::from_json(&value.to_string()).unwrap());
        };
        set("kite.spaces", json!(m.spaces));
        set("kite.space", json!(m.space));
        set("kite.folders", json!(m.folders));
        set("kite.archive", json!(m.archive));
        set("kite.archive_hours", json!(m.archive_hours));
        let split_shown = self.active.is_some_and(|a| m.split.contains(&a));
        set("kite.split", json!({"tabs": m.split, "ratios": m.ratios, "shown": split_shown, "gap": SPLIT_GAP}));
        // A popup's size in Kite's UI points (the app's zoom over AppKit's).
        let zoom = crate::zoom::ui();
        let backdrop = self.active.filter(|&id| !crate::private::is_locked(id))
            .and_then(|a| self.tabs.iter().find(|t| t.id == a)).and_then(|t| t.preview.clone());
        let (cw, ch) = (self.container.bounds().size.width, self.container.bounds().size.height);
        let popup = self.popup_size(cw, ch).map(|(w, h)| {
            json!({"w": w / zoom, "h": h / zoom, "content_w": cw / zoom, "content_h": ch / zoom, "backdrop": backdrop})
        });
        let peek = self.peek.as_ref().map(|p| {
            let title = if self.popup.is_some() { &self.popup_name } else if p.title.is_empty() { &p.url } else { &p.title };
            json!({"id": p.id, "url": p.url, "title": title, "loading": p.loading, "popup": popup})
        });
        set("kite.peek", json!(peek));
        let switcher = self.switcher.as_ref().map(|(tabs, index)| json!({"tabs": tabs, "index": index}));
        set("kite.switcher", json!(switcher));
        set("kite.tidying", json!(self.tidying));
        set("kite.closed", json!(self.closed));
    }

    /// After the model changed: views, `kite.tabs` and the other keys.
    pub fn changed(&mut self) {
        crate::sidebar::show_bookmarks_of(&crate::profiles::of_space(self.model.space));
        self.layout();
        self.publish();
        self.publish_model();
    }

    /// Tab ids in sidebar order: pinned ones, then the rest, each in model order.
    fn order(&self) -> Vec<TabId> {
        let places = &self.model.places;
        let pinned = places.iter().filter(|p| p.pinned);
        pinned.chain(places.iter().filter(|p| !p.pinned)).map(|p| p.id).collect()
    }

    /// The saved session (store_glue::saved_session): every tab comes back
    /// asleep, with its id, and the active one wakes.
    fn restore(&mut self, saved: serde_json::Value) {
        if let Ok(model) = serde_json::from_value::<TabModel>(saved["model"].clone()) {
            self.model = model;
            self.model.repair();
        }
        self.closed = serde_json::from_value(saved["closed"].clone()).unwrap_or_default();
        // Settings › General › On startup "Open a new tab": only pinned tabs and folders come back.
        let fresh = crate::browser_prefs::startup_new_tab();
        let mut ids = Vec::new();
        for t in saved["tabs"].as_array().into_iter().flatten() {
            let (Some(id), Some(url)) = (t["id"].as_u64(), t["url"].as_str()) else { continue };
            NEXT_ID.fetch_max(id + 1, Ordering::Relaxed);
            if fresh && !self.model.place(id).is_some_and(|p| p.pinned || p.folder.is_some()) {
                continue;
            }
            if self.model.place(id).is_none() {
                self.model.add(id, now());
            }
            crate::profiles::set_tab(id, t["profile"].as_str().unwrap_or(crate::profiles::DEFAULT));
            let mut tab = Tab::asleep(id, url);
            tab.title = t["title"].as_str().unwrap_or_default().to_string();
            self.tabs.push(tab);
            ids.push(id);
        }
        // Places of tabs that were not saved (no url) or not kept go.
        let gone: Vec<TabId> = self.model.places.iter().map(|p| p.id).filter(|id| !ids.contains(id)).collect();
        for id in gone {
            self.model.remove(id);
        }
        let active = saved["active"].as_u64().filter(|id| ids.contains(id));
        let active = active.or(self.model.mru.first().copied()).or(ids.first().copied()).filter(|_| !fresh);
        match active {
            Some(id) => self.select(id),
            None => self.open(next_id(), NEW_TAB_URL),
        }
        self.publish_model();
        RESTORED.store(true, Ordering::Release);
    }

    /// A tab with no browser yet (an import's): it wakes when selected. The caller puts it in the model.
    pub fn add_asleep(&mut self, id: TabId, url: &str, title: &str) {
        let mut tab = Tab::asleep(id, url);
        tab.title = title.to_string();
        self.tabs.push(tab);
    }

    /// Every tab's id and URL.
    pub fn urls(&self) -> Vec<(TabId, String)> {
        self.tabs.iter().filter(|t| !crate::secure_target::protected(t.id)).map(|t| (t.id, t.url.clone())).collect()
    }

    pub fn secure_active(&self, id: TabId) -> bool {
        !self.quitting && self.active == Some(id) && self.peek.is_none() && !self.model.split.contains(&id)
            && self.active_tab().is_some_and(|t| t.live.is_some() && !t.loading && !t.capturing)
    }

    /// Discard previews from before the boundary. Late replies are also ignored.
    pub fn shield(&mut self, id: TabId) {
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) {
            t.discard_images(&self.host);
        }
        self.publish();
    }

    /// Never hide the shared container: public split neighbours stay usable.
    pub fn private_lock_changed(&mut self) {
        if self.active.is_some_and(crate::private::is_locked) && self.peek.is_none() {
            self.focus_ui();
        }
        for t in self.tabs.iter_mut().filter(|t| crate::private::is_locked(t.id)) {
            t.discard_images(&self.host);
        }
        // A pending drag freezes geometry, not privacy. Recompute visibility now.
        if SPLIT_PREVIEW.load(Ordering::Relaxed) {
            self.end_split_preview();
        } else {
            self.layout();
        }
        self.publish();
        self.publish_model();
    }

    pub fn open(&mut self, id: TabId, url: &str) {
        if self.quitting {
            return;
        }
        if !CONTEXT_READY.load(Ordering::Acquire) {
            return; // Ev::Ready opens the first tab.
        }
        let Some(live) = self.create_browser(id, url) else { return };
        let mut tab = Tab::asleep(id, url);
        tab.live = Some(live);
        tab.loading = true;
        self.tabs.push(tab);
        self.model.add(id, now());
        self.select(id);
    }
    fn create_browser(&self, id: TabId, url: &str) -> Option<Live> {
        let bounds = self.container.bounds();
        let rect = Rect { x: 0, y: 0, width: bounds.size.width as i32, height: bounds.size.height as i32 };
        let info = WindowInfo { runtime_style: RuntimeStyle::ALLOY, ..Default::default() }
            .set_as_child(Retained::as_ptr(&self.container) as *mut _, &rect);
        let settings = BrowserSettings { background_color: PAGE_BACKGROUND, ..Default::default() };
        let mut client = KiteClient::new(id);
        let Some(browser) = browser_host_create_browser_sync(
            Some(&info),
            Some(&mut client),
            Some(&CefString::from(url)),
            Some(&settings),
            None,
            crate::private::request_context(id).or_else(|| crate::profiles::request_context(id)).as_mut(),
        ) else {
            eprintln!("kite: could not create a browser for {url}");
            return None;
        };
        let host = browser.host()?;
        let handle = host.window_handle() as *mut NSView;
        let Some(view) = (unsafe { Retained::retain(handle) }) else {
            crate::dialogs::close_browser(&browser);
            return None;
        };
        if crate::private::is_locked(id) {
            view.setHidden(true);
        }
        view.setAutoresizingMask(FULL_SIZE);
        view.setFrame(bounds);
        let Some(devtools) = host.add_dev_tools_message_observer(Some(&mut TabDevTools::new(id))) else {
            // Nothing would own the browser: it must close, or quit waits for it forever.
            view.setHidden(true);
            crate::dialogs::close_browser(&browser);
            return None;
        };
        // Start-up scripts only run with the Page domain on.
        self::devtools(&browser, PIP_QUIET_ID, "Page.enable", json!({}));
        self::devtools(&browser, PIP_QUIET_ID, "Page.addScriptToEvaluateOnNewDocument", json!({"source": PIP_HOOK_JS, "runImmediately": true}));
        Some(Live { browser_id: browser.identifier(), browser, capture_started: None, view, _devtools: devtools })
    }

    /// Open a sleeping tab's browser again. False if it could not.
    pub fn wake(&mut self, id: TabId) -> bool {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else { return false };
        if self.tabs[index].live.is_none() {
            let url = self.tabs[index].url.clone();
            let Some(live) = self.create_browser(id, &url) else { return false };
            // Sleep already dropped observers; do not cancel the CDP request that just woke this tab.
            let tab = &mut self.tabs[index];
            tab.live = Some(live);
            tab.loading = true;
            // Awake for a full sleep timeout, shown or not (an agent may have woken it).
            tab.seen = Instant::now();
        }
        true
    }

    pub fn select(&mut self, id: TabId) {
        if !self.wake(id) {
            return;
        }
        crate::activity::close();
        if self.model.split.contains(&id) {
            for pane in self.model.split.clone() {
                self.wake(pane);
            }
        }
        crate::secure_target::selected(id);
        let previous = self.active.replace(id);
        if let Some(old) = previous.filter(|&old| old != id) {
            crate::extension_bridge::revoke(old);
        }
        let now = Instant::now();
        for tab in &mut self.tabs {
            if tab.id == id || Some(tab.id) == previous {
                tab.seen = now;
            }
        }
        self.model.used(id, self::now());
        // The picture a sleeping tab keeps (and its hover card): taken now,
        // while it is still on screen (a hidden page has no fresh frame).
        if let Some(prev) = previous.filter(|&p| p != id && !self.shown(p)) {
            if let Some(t) = self.tabs.iter_mut().find(|t| t.id == prev) {
                t.capture();
                t.float_meeting(true);
            }
        }
        if let Some(t) = self.tabs.iter().find(|t| t.id == id) {
            t.float_meeting(false);
        }
        self.changed();
        if !crate::private::is_locked(id) && self.active_tab().is_some_and(|t| t.url == NEW_TAB_URL) {
            focus_new_tab_field();
        }
    }

    /// On screen now: the active tab, or a pane of its split.
    fn shown(&self, id: TabId) -> bool {
        Some(id) == self.active || self.active.is_some_and(|a| self.model.split.contains(&a) && self.model.split.contains(&id))
    }

    /// Show what should be: the active tab full size, or its split's panes
    /// side by side; the peek over it (hiding the page); nothing while the
    /// switcher is up.
    pub fn layout(&self) {
        if SPLIT_PREVIEW.load(Ordering::Relaxed) {
            return;
        }
        // Hold a constant viewport width during the slide, but still select/hide the
        // right browser immediately on tab changes, Home, navigation or Activity.
        let mut bounds = self.container.bounds();
        bounds.size.width = self.fold.width(bounds.size.width);
        let (w, h) = (bounds.size.width, bounds.size.height);
        let split = self.active.is_some_and(|a| self.model.split.contains(&a));
        // The container is in AppKit's points; Kite's UI (the gap it draws, the peek's bar) in zgx's, the app's zoom over them.
        let zoom = crate::zoom::ui();
        let rects = split_rects(w, &self.model.ratios, SPLIT_GAP * zoom);
        // The switcher and the Activity view are drawn where the pages are.
        let covered = self.switcher.is_some() || crate::activity::open();
        for tab in &self.tabs {
            let Some(live) = &tab.live else { continue };
            let pane = if split { self.model.split.iter().position(|&t| t == tab.id) } else { None };
            let frame = match pane {
                Some(i) => NSRect::new(NSPoint::new(rects[i].0, 0.0), NSSize::new(rects[i].1, h)),
                None => bounds,
            };
            // A new tab's blank page stays hidden: Kite draws the new-tab view there.
            let locked = crate::private::is_locked(tab.id);
            let shown = !locked && !covered && self.peek.is_none() && (pane.is_some() || Some(tab.id) == self.active) && tab.url != NEW_TAB_URL;
            let drawing = crate::activity::casting(tab.id) || crate::popups::floating(tab.id);
            show(live, frame, shown, shown || (!locked && drawing), pane.is_some());
        }
        if let Some(live) = self.peek.as_ref().and_then(|p| p.live.as_ref()) {
            let frame = match self.popup_size(w, h) {
                // By the top left, under its header.
                Some((pw, ph)) => NSRect::new(NSPoint::new(POPUP_INSET.0 * zoom, h - POPUP_INSET.1 * zoom - ph), NSSize::new(pw, ph)),
                None => {
                    let (x, y) = (PEEK_INSET.0 * zoom, PEEK_INSET.1 * zoom);
                    NSRect::new(NSPoint::new(x, x), NSSize::new((w - 2.0 * x).max(1.0), (h - x - y).max(1.0)))
                }
            };
            show(live, frame, !covered, !covered, false);
        }
    }

    /// A tab dragged over the page (`on`): the card eases a landing pane in beside the page, its container resizing
    /// each frame. The pages keep their size meanwhile (a page resized every frame lays itself out again each time:
    /// it flickers and shakes) and slide with the container; once the card has eased back, one resize.
    pub fn split_preview(&mut self, on: bool) {
        SPLIT_PREVIEW.store(on, Ordering::Relaxed);
        if on {
            self.container.setAutoresizesSubviews(false);
            return;
        }
        // Through main_thread: it waits while the tabs are borrowed (a nested run loop under a CEF call).
        crate::engine::run_after(Duration::from_millis(300), || {
            crate::main_thread::run(|| {
                if !SPLIT_PREVIEW.load(Ordering::Relaxed) {
                    with(|t| t.end_split_preview());
                }
            });
        });
    }

    /// The title row never folds. Let the parent clip the wide CEF views as it slides;
    /// resizing each page every frame causes expensive reflows and visible shaking.
    pub fn hold_pages(&mut self, grow_w: f64) {
        if SPLIT_PREVIEW.load(Ordering::Relaxed) {
            return;
        }
        let run = self.fold.start(self.container.bounds().size.width, grow_w * crate::zoom::ui());
        self.container.setAutoresizesSubviews(false);
        self.layout();
        // Allow two frames beyond the 180ms sidebar tween. Only the latest reversal
        // may release the hold; always read the final container bounds, not a target.
        crate::engine::run_after(Duration::from_millis(220), move || {
            crate::main_thread::run(move || {
                with(|t| {
                    if t.fold.finish(run) && !SPLIT_PREVIEW.load(Ordering::Relaxed) {
                        t.container.setAutoresizesSubviews(true);
                        t.layout();
                    }
                });
            });
        });
    }

    /// The pages follow the container again, laid out for it now.
    pub fn end_split_preview(&mut self) {
        SPLIT_PREVIEW.store(false, Ordering::Relaxed);
        self.container.setAutoresizesSubviews(self.fold.peak.is_none());
        self.layout();
    }

    /// Put a tab to sleep, unless it is shown, uses the camera or microphone,
    /// or plays audio (asked of the page first: Ev::Playing).
    pub fn sleep(&mut self, id: TabId) {
        if kite_mcp::is_verifying(id) { return; }
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else { return };
        let Some(live) = &tab.live else { return };
        if self.shown(id) || tab.capturing {
            return;
        }
        devtools(&live.browser, PLAYING_ID, "Runtime.evaluate", json!({"expression": PLAYING_JS, "returnByValue": true}));
    }

    /// Every awake tab not shown for the sleep timeout (tab_sleep.rs); pinned ones too unless kept awake.
    pub fn sleep_idle(&mut self) {
        let Some(after) = crate::tab_sleep::after() else { return };
        let idle: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|t| t.live.is_some() && t.seen.elapsed() >= after && self.may_sleep(t.id))
            .map(|t| t.id)
            .collect();
        for id in idle {
            self.sleep(id);
        }
    }

    fn may_sleep(&self, id: TabId) -> bool {
        !(crate::tab_sleep::keep_pinned() && self.model.place(id).is_some_and(|p| p.pinned))
    }

    /// "Sleep other tabs now": every awake tab not shown, but those that stay awake.
    pub fn sleep_others(&mut self) {
        let awake: Vec<TabId> = self.tabs.iter().filter(|t| t.live.is_some() && self.may_sleep(t.id)).map(|t| t.id).collect();
        for id in awake {
            self.sleep(id);
        }
    }

    /// "Close duplicates": the current space's unpinned tabs open on one url keep the copy used last.
    pub fn close_duplicates(&mut self) {
        let list: Vec<(TabId, String, u64)> = self
            .model
            .places
            .iter()
            .filter(|p| p.space == self.model.space && !p.pinned)
            .filter_map(|p| {
                let t = self.tabs.iter().find(|t| t.id == p.id)?;
                Some((p.id, t.url.clone(), if Some(p.id) == self.active { u64::MAX } else { p.used }))
            })
            .collect();
        let close = crate::tab_sleep::duplicates(&list);
        let n = close.len();
        for id in close {
            self.close(id);
        }
        let text = if n == 0 { "No duplicate tabs".to_string() } else { format!("Closed {n} duplicate tab{}", if n == 1 { "" } else { "s" }) };
        crate::agent_runner::notice(json!({"text": text, "kind": "success"}));
    }

    /// Agent tabs whose group finished go to sleep, and those nobody looked at close later (orchestra::release).
    /// `busy`: chats working now; `taken`: tabs the user took over.
    pub fn release_agent_tabs(&mut self, busy: &[i64], taken: &[TabId]) {
        let mut keep = taken.to_vec();
        keep.extend(self.tabs.iter().map(|t| t.id).filter(|&id| self.shown(id) || kite_mcp::is_verifying(id)));
        let (sleep, close) = crate::orchestra::release(busy, &keep, now());
        for id in sleep {
            self.sleep(id);
        }
        for id in close {
            self.close(id);
        }
    }

    fn put_to_sleep(&mut self, id: TabId) {
        if kite_mcp::is_verifying(id) { return; }
        if self.shown(id) {
            return;
        }
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else { return };
        let Some(live) = tab.live.take() else { return };
        crate::cdp::forget(id);
        crate::dialogs::forget(id);
        live.view.setHidden(true);
        crate::dialogs::close_browser(&live.browser);
        tab.loading = false;
        tab.progress = 0.0;
        if let Some(image) = &tab.picture {
            self.host.image(&format!("shot{id}"), Some(image.clone()));
            tab.shot_shown = true;
        }
        self.publish();
    }

    /// The user closed a tab: remember it in the recently closed list (private tabs never), then close it. A
    /// pinned tab only unloads (unload_pinned).
    pub fn close_remembered(&mut self, id: TabId) {
        if crate::secure_target::protected(id) { self.close(id); return; }
        if self.unload_pinned(id) {
            return;
        }
        if let Some(t) = self.tabs.iter().find(|t| t.id == id && !crate::private::is_private(t.id)) {
            let c = crate::closed::Closed { url: t.url.clone(), title: t.title.clone(), profile: crate::profiles::of_tab(id), closed: now() };
            crate::closed::push(&mut self.closed, c);
        }
        self.close(id);
    }

    /// Pinned tabs get their home address (tab_model::set_homes): the page they were pinned on.
    pub fn set_homes(&mut self) {
        let urls = self.urls();
        self.model.set_homes(|id| urls.iter().find(|(t, _)| *t == id).map(|(_, u)| u.clone()));
    }

    /// Close a pinned tab's page but keep its tile: no browser, back at its home on the next click; the focus
    /// moves to the next tab. False: not pinned.
    fn unload_pinned(&mut self, id: TabId) -> bool {
        self.set_homes();
        let Some(home) = self.model.unload(id) else { return false };
        let order: Vec<TabId> = self.order().into_iter().filter(|&t| self.model.visible(t) && t != id).collect();
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else { return false };
        if let Some(live) = tab.live.take() {
            crate::dialogs::forget(id);
            live.view.setHidden(true);
            crate::dialogs::close_browser(&live.browser);
        }
        if !home.is_empty() {
            tab.url = home;
        }
        tab.loading = false;
        tab.progress = 0.0;
        tab.picture = None;
        tab.preview = None;
        if tab.shot_shown {
            tab.shot_shown = false;
            self.host.image(&format!("shot{id}"), None);
        }
        crate::cdp::forget(id);
        self.host.image(&format!("preview{id}"), None);
        if self.active == Some(id) {
            self.active = None;
            let next = order.iter().find(|&&t| !self.model.place(t).is_some_and(|p| p.pinned)).or(order.first()).copied();
            match next {
                Some(next) => self.select(next),
                None => self.open(next_id(), NEW_TAB_URL),
            }
            return true;
        }
        self.changed();
        true
    }

    /// Reopen a recently closed tab (`index` in `kite.closed`; None: the newest) in its profile.
    pub fn reopen_closed(&mut self, index: Option<usize>) {
        let Some(c) = crate::closed::take(&mut self.closed, index) else { return };
        let id = next_id();
        crate::profiles::set_tab(id, &c.profile);
        self.open(id, &c.url);
    }

    pub fn close(&mut self, id: TabId) {
        let order: Vec<TabId> = self.order().into_iter().filter(|&t| self.model.visible(t)).collect();
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else { return };
        let tab = self.tabs.remove(index);
        crate::secure_target::invalidate(id);
        self.model.remove(id);
        crate::orchestra::forget_tab(id);
        crate::cdp::forget(id);
        crate::dialogs::forget(id);
        crate::profiles::forget_tab(id);
        if let Some(live) = &tab.live {
            live.view.setHidden(true);
            crate::dialogs::close_browser(&live.browser);
        }
        if tab.shot_shown {
            self.host.image(&format!("shot{id}"), None);
        }
        self.host.image(&format!("preview{id}"), None);
        self.host.image(&format!("fav{id}"), None);
        if self.active == Some(id) {
            self.active = None;
            // The last used tab (Settings › General › After closing a tab), else the neighbour below, else above,
            // as browsers do.
            let recent = if crate::browser_prefs::after_close_recent() { self.model.mru_visible().first().copied() } else { None };
            let next = match order.iter().position(|&t| t == id) {
                Some(at) => order.get(at + 1).or(at.checked_sub(1).and_then(|i| order.get(i))),
                None => order.iter().find(|&&t| t != id),
            };
            let next = recent.or(next.copied()).or(self.model.switch_space(self.model.space));
            if let Some(next) = next {
                self.select(next);
                return;
            }
        }
        if self.active.is_none() && !self.quitting {
            self.open(next_id(), NEW_TAB_URL);
            return;
        }
        self.changed();
    }

    // --- Spaces (the model decides, these show it) ---

    /// Show a space and select its most recent tab (a new one if it has none).
    pub fn switch_space(&mut self, space: tab_model::SpaceId) {
        if !self.model.spaces.iter().any(|s| s.id == space) {
            return;
        }
        match self.model.switch_space(space) {
            Some(id) => self.select(id),
            None => self.open(next_id(), NEW_TAB_URL),
        }
    }

    pub fn delete_space(&mut self, space: tab_model::SpaceId) {
        for id in self.model.delete_space(space) {
            self.close(id);
        }
        let space = self.model.space;
        if !self.active.is_some_and(|a| self.model.visible(a)) {
            self.switch_space(space);
        }
        self.changed();
    }

    // --- Archive ---

    /// Close unpinned tabs unused for `archive_hours` into the archive.
    pub fn archive_idle(&mut self) {
        // A private page cannot be restored as a public tab. Leave it in memory.
        for id in self.model.archive_due(now(), self.active, |id| persistable(id) && !kite_mcp::is_verifying(id)) {
            let Some(t) = self.tabs.iter().find(|t| t.id == id) else { continue };
            let (url, title) = (t.url.clone(), t.title.clone());
            self.model.archived(url, title, now());
            self.close(id);
        }
    }

    pub fn restore_archived(&mut self, index: usize) {
        if let Some(a) = self.model.unarchive(index) {
            self.open(next_id(), &a.url);
        }
    }

    // --- Split view ---

    /// Show these tabs side by side (2..=4); the first one becomes active.
    pub fn split(&mut self, tabs: &[TabId]) {
        self.model.set_split(tabs);
        match self.model.split.first() {
            Some(&first) if !self.model.split.contains(&self.active.unwrap_or(0)) => self.select(first),
            Some(_) => {
                for pane in self.model.split.clone() {
                    self.wake(pane);
                }
                self.changed();
            }
            None => self.changed(),
        }
    }

    /// ⌘\: a new tab (Kite's new-tab page, in the page's profile) to the right of `active`, and focused: the
    /// window's own view takes the keys back from the page, for the new-tab field.
    pub fn split_new_tab(&mut self, active: TabId) {
        let id = next_id();
        crate::profiles::set_tab(id, &crate::profiles::of_tab(active));
        self.open(id, NEW_TAB_URL);
        self.split(&[active, id]);
        self.focus_ui();
    }

    /// The keyboard to Kite's own view (its fields), away from a page.
    pub fn focus_ui(&self) {
        // Kite's window: the one the pages are in.
        let window = self.tabs.iter().find_map(|t| t.live.as_ref().and_then(|l| l.view.window()));
        if let Some((window, view)) = window.and_then(|w| w.contentView().map(|v| (w, v))) {
            window.makeFirstResponder(Some(&view));
        }
    }

    // --- Peek ---

    pub fn open_peek(&mut self, url: &str) {
        // The peek shares the page's cookies: the active tab's profile.
        let profile = self.active.map(crate::profiles::of_tab).unwrap_or_else(|| crate::profiles::DEFAULT.into());
        self.open_peek_in(url, &profile);
    }

    /// A peek in `profile` (an extension's popup: the default profile, where extensions load). Returns its id.
    pub fn open_peek_in(&mut self, url: &str, profile: &str) -> Option<TabId> {
        if self.quitting {
            return None;
        }
        self.close_peek();
        let id = next_id();
        crate::profiles::set_tab(id, profile);
        let Some(live) = self.create_browser(id, url) else {
            crate::profiles::forget_tab(id);
            return None;
        };
        let mut tab = Tab::asleep(id, url);
        tab.live = Some(live);
        tab.loading = true;
        self.peek = Some(tab);
        PEEK.store(id, Ordering::Release);
        self.changed();
        self.focus_page();
        Some(id)
    }

    /// An extension's popup: a peek that is a small card sized to its page (as in Chrome), not the large one.
    pub fn open_popup(&mut self, url: &str, profile: &str, name: &str) -> Option<TabId> {
        // The page under it is hidden (a page draws over Kite's own views, the popup's header too): its picture,
        // taken now while it still shows, stands in for it.
        let active = self.active;
        if let Some(t) = self.tabs.iter_mut().find(|t| Some(t.id) == active) {
            t.capture();
        }
        let id = self.open_peek_in(url, profile)?;
        if let Some(host) = self.browser(id).and_then(|b| b.host()) {
            let min = Size { width: POPUP_MIN.0, height: POPUP_MIN.1 };
            let max = Size { width: POPUP_MAX.0, height: POPUP_MAX.1 };
            host.set_auto_resize_enabled(1, Some(&min), Some(&max));
        }
        self.popup = Some((360.0, 480.0));
        self.popup_name = name.to_string();
        self.changed();
        Some(id)
    }

    /// The popup's size in content `w` x `h` (AppKit points): never past the content's edges.
    fn popup_size(&self, w: f64, h: f64) -> Option<(f64, f64)> {
        let zoom = crate::zoom::ui();
        let (x, y) = (POPUP_INSET.0 * zoom, POPUP_INSET.1 * zoom);
        self.popup.map(|(pw, ph)| (pw.min(w - 2.0 * x).max(1.0), ph.min(h - y - x).max(1.0)))
    }

    pub fn peek_id(&self) -> Option<TabId> {
        self.peek.as_ref().map(|p| p.id)
    }

    pub fn close_peek(&mut self) {
        self.popup = None;
        let Some(peek) = self.peek.take() else { return };
        crate::extension_bridge::revoke(peek.id);
        PEEK.store(0, Ordering::Release);
        crate::cdp::forget(peek.id);
        crate::dialogs::forget(peek.id);
        crate::profiles::forget_tab(peek.id);
        if let Some(live) = &peek.live {
            live.view.setHidden(true);
            crate::dialogs::close_browser(&live.browser);
        }
        self.changed();
        self.focus_page();
    }

    /// The peek becomes a tab of its own, browser and all.
    pub fn peek_to_tab(&mut self) {
        let Some(peek) = self.peek.take() else { return };
        crate::extension_bridge::revoke(peek.id);
        // A popup becomes a whole tab: its page fills it again.
        if self.popup.take().is_some() {
            if let Some(host) = peek.live.as_ref().and_then(|l| l.browser.host()) {
                host.set_auto_resize_enabled(0, None, None);
                host.was_resized();
            }
        }
        PEEK.store(0, Ordering::Release);
        let id = peek.id;
        self.tabs.push(peek);
        self.model.add(id, now());
        self.select(id);
        self.focus_page();
    }

    // --- ⌃Tab switcher ---

    /// ⌃Tab (forward) or ⌃⇧Tab: open the switcher on the next tab in MRU
    /// order, or move along it. Releasing ⌃ picks (poll_switcher).
    pub fn switch(&mut self, forward: bool) {
        match &mut self.switcher {
            Some((tabs, index)) => {
                let n = tabs.len();
                *index = if forward { (*index + 1) % n } else { (*index + n - 1) % n };
            }
            None => {
                let tabs = self.model.switcher_order();
                if tabs.len() < 2 {
                    return;
                }
                let index = if forward { 1 } else { tabs.len() - 1 };
                self.switcher = Some((tabs, index));
                poll_switcher();
            }
        }
        self.changed();
    }

    /// Close the switcher, selecting `pick`, else its current tab (`cancel`: none).
    pub fn end_switch(&mut self, pick: Option<TabId>, cancel: bool) {
        let Some((tabs, index)) = self.switcher.take() else { return };
        match pick.or(tabs.get(index).copied()) {
            Some(id) if !cancel => self.select(id),
            _ => self.changed(),
        }
    }
    /// Any awake tab's browser (sidebar.rs downloads bookmark favicons with it).
    pub fn any_browser(&self) -> Option<Browser> {
        self.tabs.iter().find_map(|t| t.live.as_ref().map(|l| l.browser.clone()))
    }

    /// A tab's browser, for CDP (cdp.rs).
    /// A tab's browser, or the peek's.
    pub fn browser(&self, id: TabId) -> Option<Browser> {
        self.tabs.iter().chain(&self.peek).find(|t| t.id == id).and_then(|t| t.live.as_ref().map(|l| l.browser.clone()))
    }

    /// Every open page's browser, the peek's too.
    pub fn browsers(&self) -> Vec<Browser> {
        self.tabs.iter().chain(&self.peek).filter_map(|t| t.live.as_ref().map(|l| l.browser.clone())).collect()
    }

    /// Sidebar actions are local user actions, not agent snapshot reads. An ordinary private
    /// tab must be unlocked. A protected tab is never a source, even after it redirects.
    pub fn sidebar_page(&self, id: TabId) -> Option<(TabId, &str, &str)> {
        if crate::private::is_locked(id) || crate::secure_target::protected(id) || kite_mcp::is_verifying(id) {
            return None;
        }
        let tab = self.tabs.iter().find(|t| t.id == id)?;
        let title = if crate::private::is_private(id) { &tab.url } else { &tab.title };
        Some((id, &tab.url, title))
    }

    fn active_tab(&self) -> Option<&Tab> {
        self.tabs.iter().find(|t| Some(t.id) == self.active)
    }

    /// The active tab's browser (the active tab is always awake).
    pub(crate) fn active_browser(&self) -> Option<&Browser> {
        self.active_tab().filter(|t| !crate::private::is_locked(t.id)).and_then(|t| t.live.as_ref()).map(|l| &l.browser)
    }

    /// Navigate the active tab to what was typed in the omnibox.
    pub fn navigate(&mut self, text: &str) {
        if self.active.is_some_and(crate::private::is_locked) { return; }
        let url = fix_url(text);
        let (Some(id), Some(browser)) = (self.active, self.active_browser()) else {
            self.open(next_id(), &url);
            return;
        };
        if let Some(frame) = browser.main_frame() {
            frame.load_url(Some(&CefString::from(url.as_str())));
        }
        self.update(id, |t| t.set_url(url));
        self.layout();
        self.focus_page();
    }

    /// Run JavaScript in the active page's main frame (no result).
    pub fn eval(&self, code: &str) {
        let Some(tab) = self.active else { return };
        if kite_mcp::is_verifying(tab) { return; }
        crate::secure_target::scripted(tab);
        if let Some(browser) = self.active_browser() {
            if let Some(frame) = browser.main_frame() {
                frame.execute_java_script(Some(&CefString::from(code)), None, 0);
            }
        }
    }

    /// Debug: ⌘<key> into the active page, as typed (debug.rs `cmdkey`).
    pub fn send_cmd_key(&self, key: char) {
        let Some(browser) = self.active_browser() else { return };
        let code = match key {
            '[' => 0xDB,
            ']' => 0xDD,
            '\\' => 0xDC,
            c => c.to_ascii_uppercase() as i32,
        };
        let event = KeyEvent {
            type_: KeyEventType::RAWKEYDOWN,
            modifiers: EVENTFLAG_COMMAND_DOWN,
            windows_key_code: code,
            character: key as u16,
            unmodified_character: key as u16,
            ..Default::default()
        };
        if let Some(host) = browser.host() {
            host.send_key_event(Some(&event));
        }
    }

    pub fn back(&self) {
        if let Some(browser) = self.active_browser() {
            browser.go_back();
        }
    }

    pub fn forward(&self) {
        if let Some(browser) = self.active_browser() {
            browser.go_forward();
        }
    }

    pub fn reload(&self) {
        if let Some(browser) = self.active_browser() {
            browser.reload();
        }
    }

    pub fn stop(&self) {
        if let Some(browser) = self.active_browser() {
            browser.stop_load();
        }
    }

    /// Give the keyboard to the active page (the peek, when one is open).
    pub fn focus_page(&self) {
        // A new tab's page is blank: the keyboard belongs to its search field, drawn by Kite.
        if self.peek.is_none() && self.active_tab().is_some_and(|t| t.url == NEW_TAB_URL || crate::private::is_locked(t.id)) {
            self.focus_ui();
            return;
        }
        let Some(live) = self.peek.as_ref().or(self.active_tab()).and_then(|t| t.live.as_ref()) else { return };
        if let Some(window) = live.view.window() {
            window.makeFirstResponder(Some(&live.view));
        }
        if let Some(host) = live.browser.host() {
            host.set_focus(1);
        }
    }

    /// Close every browser and the window; main() shuts CEF down once the
    /// browsers are gone.
    pub fn quit(&mut self) {
        if self.quitting {
            return;
        }
        self.quitting = true;
        *QUIT_AT.lock().unwrap() = Some(std::time::Instant::now());
        crate::popups::close_all();
        // The window closes once the last browser has (Ev::Closed).
        let peek = self.peek.take();
        let live: Vec<Live> = self.tabs.drain(..).chain(peek).filter_map(|t| t.live).collect();
        if live.is_empty() {
            self.window.close();
            return;
        }
        for live in live {
            crate::dialogs::close_browser(&live.browser);
        }
    }

    pub fn close_all(&mut self) {
        self.quitting = true;
        crate::popups::close_all();
        let peek = self.peek.take();
        for live in self.tabs.drain(..).chain(peek).filter_map(|t| t.live) {
            crate::dialogs::close_browser(&live.browser);
        }
    }

    pub fn active_id(&self) -> Option<TabId> {
        self.active
    }
}

/// Unix seconds.
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

/// A page's view follows the container's size (its margins stay as they are: a view made while the container
/// was still empty would otherwise grow to a third of it, centered).
const FULL_SIZE: NSAutoresizingMaskOptions =
    NSAutoresizingMaskOptions::ViewWidthSizable.union(NSAutoresizingMaskOptions::ViewHeightSizable);

/// How far left of the content a page that draws unseen sits.
const OUT_OF_SIGHT: f64 = 10_000.0;

/// Place a browser's view and tell CEF whether it shows.
/// `drawing`: the page keeps rendering (a screencast needs it) even when not `shown`.
/// `pane`: a split pane, whose margins grow too so the panes keep their shares as the container resizes.
fn show(live: &Live, frame: NSRect, shown: bool, drawing: bool, pane: bool) {
    let flexible = NSAutoresizingMaskOptions::ViewMinXMargin
        | NSAutoresizingMaskOptions::ViewMaxXMargin
        | NSAutoresizingMaskOptions::ViewMinYMargin
        | NSAutoresizingMaskOptions::ViewMaxYMargin;
    live.view.setAutoresizingMask(if pane { FULL_SIZE | flexible } else { FULL_SIZE });
    // A hidden view stops its page drawing (Chromium follows the view), so a page that must draw is moved
    // out of the window instead: not seen, no clicks, still rendering.
    // Whole points: a fractional frame blurs the page and moves it by a pixel back and forth as the layout eases.
    let mut frame = NSRect::new(
        NSPoint::new(frame.origin.x.round(), frame.origin.y.round()),
        NSSize::new(frame.size.width.round(), frame.size.height.round()),
    );
    if drawing && !shown {
        frame.origin.x = -(frame.size.width + OUT_OF_SIGHT);
    }
    live.view.setFrame(frame);
    live.view.setHidden(!shown && !drawing);
    if let Some(host) = live.browser.host() {
        host.was_hidden(!drawing as i32);
    }
}

/// While the switcher is up: once ⌃ is no longer held, it picks.
fn poll_switcher() {
    crate::engine::run_after(Duration::from_millis(40), || {
        if busy() {
            return poll_switcher();
        }
        if NSEvent::modifierFlags_class().contains(NSEventModifierFlags::Control) {
            if with(|t| t.switcher.is_some()) == Some(true) {
                poll_switcher();
            }
            return;
        }
        with(|t| t.end_switch(None, false));
    });
}

/// The host of a URL ("" when it has none).
fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or("", |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or("")
}

/// Whether the text starts with a dotted IPv4 address (a port or path may follow).
fn is_ipv4(text: &str) -> bool {
    let host = text.split(['/', '?', '#', ':']).next().unwrap_or("");
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// What was typed: a URL as is, a host gets https, anything else a search.
pub fn fix_url(text: &str) -> String {
    let text = text.trim();
    if text.contains("://") || text.starts_with("about:") || text.starts_with("data:") {
        return text.to_string();
    }
    if text.starts_with('/') {
        return format!("file://{text}");
    }
    let host_like = !text.contains(' ')
        && (text.contains('.') || text.starts_with("localhost"))
        && !text.ends_with('.');
    if host_like {
        let scheme = if text.starts_with("localhost") || is_ipv4(text) { "http" } else { "https" };
        return format!("{scheme}://{text}");
    }
    let mut query = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => query.push(byte as char),
            b' ' => query.push('+'),
            _ => query.push_str(&format!("%{byte:02X}")),
        }
    }
    format!("{SEARCH_URL}{query}")
}

// --- CEF handlers. Each carries its tab's id and only queues events. ---

wrap_client! {
    pub struct KiteClient {
        tab: TabId,
    }

    impl Client {
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(KiteDisplay::new(self.tab))
        }
        fn load_handler(&self) -> Option<LoadHandler> {
            Some(KiteLoad::new(self.tab))
        }
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(KiteLifeSpan::new(self.tab))
        }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            Some(KiteKeyboard::new(self.tab))
        }
        fn focus_handler(&self) -> Option<FocusHandler> {
            Some(KiteFocus::new(self.tab))
        }
        fn request_handler(&self) -> Option<RequestHandler> {
            Some(crate::pages::request_handler(self.tab))
        }
        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(crate::pages::download_handler(self.tab))
        }
        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(crate::pages::jsdialog_handler(self.tab))
        }
        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(crate::pages::context_menu_handler(self.tab))
        }
        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(crate::permissions::KitePermissions::new(self.tab))
        }
    }
}

wrap_display_handler! {
    struct KiteDisplay {
        tab: TabId,
    }

    impl DisplayHandler {
        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            send(Ev::Title(self.tab, title.map(|t| t.to_string()).unwrap_or_default()));
        }

        fn on_address_change(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>) {
            if frame.is_some_and(|f| f.is_main() == 1) {
                let url = url.map(|u| u.to_string()).unwrap_or_default();
                crate::secure_target::navigating(self.tab, &url);
                send(Ev::Url(self.tab, url));
            }
        }

        fn on_favicon_urlchange(&self, _browser: Option<&mut Browser>, icon_urls: Option<&mut CefStringList>) {
            let Some(list) = icon_urls else { return };
            // The first icon URL (pages list their best first).
            let raw: *mut cef::sys::_cef_string_list_t = list.into();
            let url = unsafe {
                let mut value = std::mem::zeroed();
                (cef::sys::cef_string_list_size(raw) > 0 && cef::sys::cef_string_list_value(raw, 0, &mut value) > 0)
                    .then(|| CefString::from(std::ptr::from_ref(&value)).to_string())
            };
            if let Some(url) = url {
                send(Ev::FaviconUrl(self.tab, url));
            }
        }

        fn on_auto_resize(&self, _browser: Option<&mut Browser>, new_size: Option<&Size>) -> i32 {
            if let Some(size) = new_size {
                send(Ev::PopupSize(self.tab, size.width as f64, size.height as f64));
            }
            1
        }

        fn on_loading_progress_change(&self, _browser: Option<&mut Browser>, progress: f64) {
            send(Ev::Progress(self.tab, progress));
        }

        fn on_media_access_change(&self, _browser: Option<&mut Browser>, has_video_access: i32, has_audio_access: i32) {
            send(Ev::Capturing(self.tab, has_video_access == 1 || has_audio_access == 1));
        }
    }
}

wrap_focus_handler! {
    struct KiteFocus {
        tab: TabId,
    }

    impl FocusHandler {
        fn on_got_focus(&self, _browser: Option<&mut Browser>) {
            send(Ev::Focused(self.tab));
        }
    }
}

wrap_load_handler! {
    struct KiteLoad {
        tab: TabId,
    }

    impl LoadHandler {
        fn on_loading_state_change(&self, _browser: Option<&mut Browser>, is_loading: i32, can_go_back: i32, can_go_forward: i32) {
            send(Ev::Loading { tab: self.tab, loading: is_loading == 1, back: can_go_back == 1, forward: can_go_forward == 1 });
        }

        fn on_load_start(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, _transition_type: TransitionType) {
            if let (Some(browser), Some(frame)) = (browser, frame) {
                crate::pages::on_load_start(self.tab, browser, frame);
            }
        }

        fn on_load_end(&self, browser: Option<&mut Browser>, frame: Option<&mut Frame>, _http_status_code: i32) {
            if let (Some(browser), Some(frame)) = (browser, frame) {
                crate::pages::on_load_end(self.tab, browser, frame);
            }
        }

        fn on_load_error(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, error_code: Errorcode, error_text: Option<&CefString>, failed_url: Option<&CefString>) {
            if let Some(frame) = frame {
                let text = error_text.map(|t| t.to_string()).unwrap_or_default();
                let url = failed_url.map(|u| u.to_string()).unwrap_or_default();
                crate::pages::on_load_error(self.tab, frame, error_code, &text, &url);
            }
        }
    }
}

wrap_life_span_handler! {
    struct KiteLifeSpan {
        tab: TabId,
    }

    impl LifeSpanHandler {
        // Popups and target=_blank open as tabs of ours, never new windows.
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: i32,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            _user_gesture: i32,
            _popup_features: Option<&PopupFeatures>,
            window_info: Option<&mut WindowInfo>,
            client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut i32>,
        ) -> i32 {
            if crate::secure_target::protected(self.tab) { return 1; }
            match target_url {
                // A script popup (sign-in windows): CEF opens it in a window of its own and the
                // page keeps `window.opener` (popups.rs).
                // It shares the opener's cookies, so a private tab's stay in memory.
                Some(_) if target_disposition == WindowOpenDisposition::NEW_POPUP => {
                    if let (Some(info), Some(client)) = (window_info, client) {
                        info.runtime_style = RuntimeStyle::ALLOY;
                        *client = Some(crate::popups::PopupClient::new(None));
                        return 0;
                    }
                }
                // A meeting's own mini window (Document picture-in-picture, see `float_meeting`): Chrome's
                // always-on-top window, as CEF makes it.
                _ if target_disposition == WindowOpenDisposition::NEW_PICTURE_IN_PICTURE => {
                    if let Some(client) = client {
                        *client = Some(crate::popups::PopupClient::new(Some(self.tab)));
                        return 0;
                    }
                }
                // A private tab's popups stay private.
                Some(url) if crate::private::is_private(self.tab) => {
                    let url = url.to_string();
                    crate::main_thread::run(move || crate::private::open(&url));
                }
                // ⇧-click: a peek over the page, not a tab.
                Some(url) if target_disposition == WindowOpenDisposition::NEW_WINDOW => send(Ev::Peek(url.to_string())),
                Some(url) => send(Ev::Popup(self.tab, url.to_string())),
                None => {}
            }
            1
        }

        fn on_after_created(&self, _browser: Option<&mut Browser>) {
            LIVE_BROWSERS.fetch_add(1, Ordering::AcqRel);
        }

        // A windowed browser's default close also closes its NSWindow, which
        // is the whole app's window here: keep the window and finish the close
        // by tearing the browser's view down (CEF then calls on_before_close).
        fn do_close(&self, browser: Option<&mut Browser>) -> i32 {
            let handle = browser.and_then(|b| b.host()).map(|h| h.window_handle() as *mut NSView);
            if let Some(view) = handle.and_then(|v| unsafe { Retained::retain(v) }) {
                send(Ev::Detach(view));
            }
            1
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                crate::dialogs::closed(browser);
                let id = browser.identifier();
                crate::pages::browser_closed(id);
                send(Ev::BrowserClosed(self.tab, id));
            }
            LIVE_BROWSERS.fetch_sub(1, Ordering::AcqRel);
            send(Ev::Closed);
        }
    }
}

/// Cmd-key events reach the page first; the browser's own shortcuts are
/// taken here, before the page sees them, and run as the Luau command.
const EVENTFLAG_SHIFT_DOWN: u32 = 1 << 1;
const EVENTFLAG_ALT_DOWN: u32 = 1 << 3;
const EVENTFLAG_CONTROL_DOWN: u32 = 1 << 2;
const EVENTFLAG_COMMAND_DOWN: u32 = 1 << 7;
const SPACE_COMMANDS: [&str; 9] =
    ["space_1", "space_2", "space_3", "space_4", "space_5", "space_6", "space_7", "space_8", "space_9"];

fn shortcut(event: &KeyEvent) -> Option<&'static str> {
    if event.type_ != KeyEventType::RAWKEYDOWN {
        return None;
    }
    // ⌃Tab / ⌃⇧Tab (the switcher), ⌃1–9 (spaces).
    if event.modifiers & EVENTFLAG_CONTROL_DOWN != 0 && event.modifiers & EVENTFLAG_COMMAND_DOWN == 0 {
        let shift = event.modifiers & EVENTFLAG_SHIFT_DOWN != 0;
        return match event.windows_key_code {
            0x09 if shift => Some("switch_tab_back"),
            0x09 => Some("switch_tab"),
            k @ 0x31..=0x39 if !shift => Some(SPACE_COMMANDS[(k - 0x31) as usize]),
            _ => None,
        };
    }
    if event.modifiers & EVENTFLAG_COMMAND_DOWN == 0 {
        return None;
    }
    // ⌥⌘+ ⌥⌘− ⌥⌘0: the page's own zoom (its site's).
    if event.modifiers & EVENTFLAG_ALT_DOWN != 0 {
        return match event.windows_key_code {
            0xBB => Some("page_zoom_in"),
            0xBD => Some("page_zoom_out"),
            0x30 => Some("page_zoom_reset"),
            _ => None,
        };
    }
    if event.modifiers & EVENTFLAG_SHIFT_DOWN != 0 {
        return match event.windows_key_code {
            0x4E => Some("new_private_tab"), // N
            0xDC => Some("split_new_tab"),   // \
            0x43 => Some("copy_clean_link"), // C
            0xBB => Some("zoom_in"),         // + (shift =)
            _ => None,
        };
    }
    // Windows virtual key codes, as CEF reports them on every platform.
    match event.windows_key_code {
        0x54 => Some("new_tab"),       // T
        0x57 => Some("close_tab"),     // W
        0x4C => Some("focus_omnibox"), // L
        0x52 => Some("reload"),        // R
        0xDB => Some("back"),          // [
        0xDD => Some("forward"),       // ]
        0x53 => Some("toggle_sidebar"), // S
        0x44 => Some("bookmark_page"),  // D
        0xBB => Some("zoom_in"),       // =
        0xBD => Some("zoom_out"),      // -
        0x30 => Some("zoom_reset"),    // 0
        _ => None,
    }
}

wrap_keyboard_handler! {
    struct KiteKeyboard {
        tab: TabId,
    }

    impl KeyboardHandler {
        fn on_pre_key_event(
            &self,
            _browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: *mut u8,
            _is_keyboard_shortcut: Option<&mut i32>,
        ) -> i32 {
            // Esc in a peek closes it.
            if let Some(e) = event {
                if e.type_ == KeyEventType::RAWKEYDOWN && e.windows_key_code == 0x1B && PEEK.load(Ordering::Acquire) == self.tab {
                    send(Ev::ClosePeek(self.tab));
                    return 1;
                }
            }
            match event.and_then(shortcut) {
                Some(command) => {
                    send(Ev::Command(command));
                    1
                }
                None => 0,
            }
        }
    }
}

wrap_download_image_callback! {
    struct FaviconDownload {
        tab: TabId,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(&self, _image_url: Option<&CefString>, _http_status_code: i32, image: Option<&mut Image>) {
            let Some(image) = image else { return };
            let (mut w, mut h) = (0, 0);
            let Some(bitmap) = image.as_bitmap(1.0, ColorType::RGBA_8888, AlphaType::POSTMULTIPLIED, Some(&mut w), Some(&mut h)) else {
                return;
            };
            let mut pixels = vec![0u8; bitmap.size()];
            bitmap.data(Some(&mut pixels), 0);
            let png = crate::sidebar::png_bytes(image);
            if w > 0 && h > 0 {
                send(Ev::Favicon(self.tab, w as u32, h as u32, pixels, png));
            }
        }
    }
}

// --- Tab sleep. ---

/// DevTools message ids of ours: far above the ones cdp.rs counts up from 1.
const SHOT_ID: i32 = 1 << 30;
const PLAYING_ID: i32 = SHOT_ID + 1;
/// Leaving a meeting's tab; its answer is the size the page asked for its mini window.
const PIP_ID: i32 = SHOT_ID + 2;
/// The rest of picture-in-picture: no answer read.
const PIP_QUIET_ID: i32 = SHOT_ID + 3;
/// In every page, from its start: keeps the handler a meeting site gives the browser for "the user left this tab,
/// open your mini window" (Chrome calls it by itself; CEF never does).
const PIP_HOOK_JS: &str = "(() => {
  const session = navigator.mediaSession, set = session.setActionHandler.bind(session);
  session.setActionHandler = (action, handler) => {
    if (action === 'enterpictureinpicture') session.kiteFloat = handler;
    return set(action, handler);
  };
  const pip = window.documentPictureInPicture;
  if (!pip) return;
  const request = pip.requestWindow.bind(pip);
  pip.requestWindow = options => {
    session.kiteFloatSize = [options?.width, options?.height];
    return request(options);
  };
})()";
/// The page's own mini window (the answer: the size it asked for, which CEF does not pass on), or else its largest
/// playing video (not in frames) in picture-in-picture.
const PIP_ENTER_JS: &str = "(async () => {
  // Google Meet's handler does nothing until its page is hidden.
  if (!document.hidden) await new Promise(done => document.addEventListener('visibilitychange', done, { once: true }));
  const session = navigator.mediaSession;
  if (session.kiteFloat) {
    session.kiteFloatSize = null;
    session.kiteFloat({ action: 'enterpictureinpicture' });
    // Meet asks for its window a moment later.
    for (let i = 0; i < 10 && !session.kiteFloatSize; i++) await new Promise(done => setTimeout(done, 200));
    return session.kiteFloatSize;
  }
  const playing = [...document.querySelectorAll('video')].filter(v => !v.paused && v.videoWidth);
  const video = playing.sort((a, b) => b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight)[0];
  if (!video || document.pictureInPictureElement) return;
  video.disablePictureInPicture = false;
  video.requestPictureInPicture();
})()";
const PIP_EXIT_JS: &str = "(() => {
  window.documentPictureInPicture?.window?.close();
  if (document.pictureInPictureElement) document.exitPictureInPicture();
})()";
/// Audible media in the page (not in cross-origin frames: CEF has no
/// "tab is audible" signal).
const PLAYING_JS: &str =
    "[...document.querySelectorAll('audio,video')].some(m => !m.paused && !m.muted && m.volume > 0)";

/// Checks for idle tabs once a minute, from now on.
pub fn start_sleep_timer() {
    crate::engine::run_after(Duration::from_secs(60), || crate::main_thread::run(|| {
        let busy = crate::agent_runner::busy_chats();
        let taken = crate::agent_runner::taken_over_tabs();
        with(|t| {
            t.sleep_idle();
            t.archive_idle();
            t.release_agent_tabs(&busy, &taken);
        });
        start_sleep_timer();
    }));
}

fn devtools(browser: &Browser, id: i32, method: &str, params: serde_json::Value) -> bool {
    let Some(host) = browser.host() else { return false };
    let message = json!({"id": id, "method": method, "params": params}).to_string();
    host.send_dev_tools_message(Some(message.as_bytes())) != 0
}

fn decode_shot(jpeg: &[u8]) -> Option<(zgx::image::ImageData, zgx::image::ImageData)> {
    let image = image_create()?;
    if jpeg.is_empty() || image.add_jpeg(1.0, Some(jpeg)) == 0 {
        return None;
    }
    let (mut w, mut h) = (0, 0);
    let bitmap = image.as_bitmap(1.0, ColorType::RGBA_8888, AlphaType::OPAQUE, Some(&mut w), Some(&mut h))?;
    let mut full = vec![0u8; bitmap.size()];
    if bitmap.data(Some(&mut full), 0) != full.len() {
        return None;
    }
    let (half, small) = crate::previews::scaled(&full, w, h)?;
    let image = |p: crate::previews::Pixels| zgx::image::ImageData::new(p.width, p.height, p.rgba).ok();
    Some((image(half)?, image(small)?))
}

wrap_dev_tools_message_observer! {
    struct TabDevTools {
        tab: TabId,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(&self, browser: Option<&mut Browser>, message_id: i32, success: i32, result: Option<&[u8]>) {
            if kite_mcp::is_verifying(self.tab) { return; }
            let Some(browser_id) = browser.map(|b| b.identifier()) else { return };
            if message_id != SHOT_ID && message_id != PLAYING_ID && message_id != PIP_ID {
                return;
            }
            let result: serde_json::Value = result.and_then(|r| serde_json::from_slice(r).ok()).unwrap_or_default();
            if message_id == PIP_ID {
                let size = &result["result"]["value"];
                if let (Some(w), Some(h)) = (size[0].as_f64(), size[1].as_f64()) {
                    crate::popups::float_size(w, h);
                }
                return;
            }
            if message_id == PLAYING_ID {
                // No answer (a crashed page, say) counts as silent.
                send(Ev::Playing(self.tab, browser_id, success == 1 && result["result"]["value"] == true));
                return;
            }
            let jpeg = result["data"].as_str().and_then(|data| base64_decode(Some(&CefString::from(data)))).map(|bytes| {
                let mut jpeg = vec![0u8; bytes.size()];
                bytes.data(Some(&mut jpeg), 0);
                jpeg
            });
            send(Ev::Shot(self.tab, browser_id, jpeg.unwrap_or_default()));
        }
    }
}

/// The browser process's context is up: the first tab can open.
pub fn context_ready() {
    crate::profiles::load_all(|| {
        CONTEXT_READY.store(true, Ordering::Release);
        send(Ev::Ready);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_rows_omit_page_metadata_even_with_cached_images_and_no_title() {
        let mut model = TabModel::default();
        model.add(41, 1);
        model.add(42, 2);
        model.set_split(&[41, 42]);
        let mut t = Tab::asleep(42, "https://private.invalid/synthetic");
        t.title = "(7) synthetic".into();
        t.favicon = Some("host:fav42".into());
        t.preview = Some("host:preview42".into());
        t.shot_shown = true;
        for active in [Some(41), Some(42)] {
            let row = tab_row(&t, &model, active, true, false);
            assert_eq!(row["title"], "Locked private tab");
            assert_eq!(row["url"], "");
            assert_eq!(row["active"], active == Some(42));
            for key in ["preview", "screenshot", "favicon", "badge"] {
                assert!(row[key].is_null(), "{key}");
            }
            assert!(!row.to_string().contains("synthetic"));
        }
        let revealed = tab_row(&t, &model, Some(41), false, false);
        assert_eq!(revealed["title"], "(7) synthetic");
        assert_eq!(revealed["preview"], "host:preview42");
        t.title.clear();
        assert!(!tab_row(&t, &model, Some(41), true, false).to_string().contains("synthetic"));
        assert_eq!(tab_row(&t, &model, Some(41), false, false)["title"], t.url);
    }

    #[test]
    fn session_omits_private_pins_and_preserves_public_split_neighbours() {
        let mut model = TabModel::default();
        for id in [21, 22, 23, 24] {
            model.add(id, 1);
            model.used(id, 2);
        }
        model.pin(21, true);
        model.pin(22, true);
        model.set_homes(|id| Some(format!("https://pin{id}.invalid/")));
        model.set_split(&[21, 22, 23, 24]);
        model.archived("https://past.invalid/".into(), "Existing".into(), 3);
        let live = model.clone();
        let mut public = [21, 23].map(|id| TabInfo {
            id, active: false, title: format!("Public {id}"), url: format!("https://tab{id}.invalid/"), profile: "default".into(),
        });
        let session = session_snapshot(&model, &public, &[]);
        assert!(session["active"].is_null());
        assert!(!session.to_string().contains("pin22"));
        assert_eq!(session["tabs"].as_array().unwrap().len(), 2);
        let saved: TabModel = serde_json::from_value(session["model"].clone()).unwrap();
        assert_eq!(saved.split, vec![21, 23]);
        assert_eq!(saved.ratios, vec![0.5, 0.5]);
        assert_eq!(saved.mru, vec![23, 21]);
        assert_eq!(saved.place(21).unwrap().home.as_deref(), Some("https://pin21.invalid/"));
        assert!(saved.place(22).is_none() && saved.place(24).is_none());
        assert_eq!(saved.archive, live.archive);
        assert_eq!(model, live, "keep private pins available in this window");

        model.set_split(&[21, 23]);
        model.ratios = vec![0.3, 0.7];
        public[1].active = true;
        let session = session_snapshot(&model, &public, &[]);
        assert_eq!(session["active"], 23);
        assert_eq!(session["model"]["ratios"], json!([0.3, 0.7]));
        let only_one = session_snapshot(&model, &public[..1], &[]);
        assert_eq!(only_one["model"]["split"], json!([]));
        assert_eq!(only_one["model"]["ratios"], json!([]));
        model.remove(22);
        model.remove(24);
        assert_eq!(session_snapshot(&model, &public, &[])["model"], json!(model));
    }

    #[test]
    fn sidebar_reversals_hold_one_peak_and_release_only_on_latest_timer() {
        for (initial, growth) in [(700.0, 256.0), (956.0, 0.0)] {
            let mut fold = SidebarFold::default();
            assert_eq!(fold.width(initial), initial);
            let mut run = fold.start(initial, growth);
            for (width, more) in [(800.0, 0.0), (771.0, 256.0), (918.0, 0.0), (745.0, 256.0)] {
                let stale = run;
                run = fold.start(width, more);
                assert!(!fold.finish(stale));
                assert_eq!(fold.width(width), 956.0);
            }
            assert!(fold.finish(run));
            assert!(!fold.finish(run));
            assert_eq!(fold.width(700.0), 700.0);
        }
    }

    #[test]
    fn page_shortcuts() {
        let key = |code: i32| KeyEvent { type_: KeyEventType::RAWKEYDOWN, modifiers: EVENTFLAG_COMMAND_DOWN, windows_key_code: code, ..Default::default() };
        assert_eq!(shortcut(&key(0xDC)), None, "⌘\\ is the page's");
        let shifted = KeyEvent { modifiers: EVENTFLAG_COMMAND_DOWN | EVENTFLAG_SHIFT_DOWN, ..key(0xDC) };
        assert_eq!(shortcut(&shifted), Some("split_new_tab"), "⇧⌘\\");
        assert_eq!(shortcut(&key(0x54)), Some("new_tab"));
        assert_eq!(shortcut(&KeyEvent { modifiers: EVENTFLAG_COMMAND_DOWN | EVENTFLAG_SHIFT_DOWN, ..key(0x43) }), Some("copy_clean_link"));
        assert_eq!(shortcut(&key(0x43)), None, "⌘C is the page's own copy");
    }

    #[test]
    fn typed_text_becomes_a_url() {
        assert_eq!(fix_url("https://a.b/c"), "https://a.b/c");
        assert_eq!(fix_url("example.com"), "https://example.com");
        assert_eq!(fix_url("localhost:3000"), "http://localhost:3000");
        assert_eq!(fix_url("kite browser"), "https://www.google.com/search?q=kite+browser");
        assert_eq!(fix_url("192.168.1.1:8080/x"), "http://192.168.1.1:8080/x");
        assert_eq!(fix_url("1.2.3.4.5"), "https://1.2.3.4.5");
        assert_eq!(fix_url("/tmp/a b.html"), "file:///tmp/a b.html");
        assert_eq!(fix_url("file:///tmp/a.html"), "file:///tmp/a.html");
        assert_eq!(fix_url("about:blank"), "about:blank");
        assert_eq!(fix_url("café.com"), "https://café.com");
        assert_eq!(fix_url("a&b"), "https://www.google.com/search?q=a%26b");
    }

    #[test]
    fn hosts() {
        assert_eq!(host("https://en.wikipedia.org/wiki/Kite"), "en.wikipedia.org");
        assert_eq!(host("https://example.com?q=1"), "example.com");
        assert_eq!(host("about:blank"), "");
    }
}

/// A new tab's search field takes the keyboard: now, and again once its blank page's browser exists (CEF gives a
/// new browser the focus when it is created, which would take the keys back).
pub fn focus_new_tab_field() {
    crate::engine::run_after(std::time::Duration::from_millis(0), focus_if_new_tab);
    for ms in [150, 500] {
        crate::engine::run_after(std::time::Duration::from_millis(ms), focus_if_new_tab);
    }
}

fn focus_if_new_tab() {
    if busy() {
        return;
    }
    with(|t| {
        if t.peek.is_none() && t.active_tab().is_some_and(|tab| tab.url == NEW_TAB_URL) {
            t.focus_ui();
        }
    });
}
