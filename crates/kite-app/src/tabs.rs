//! Tabs: one CEF browser per tab, each a child NSView of one container view
//! that the Luau layout places (`ui.host_view { name = "web" }`). Only the
//! active tab's view is shown.
//!
//! Sleep: a tab not shown for `KITE_TAB_SLEEP_MINUTES` (default 20) closes its
//! browser and keeps its url, title, favicon and a screenshot taken as it was
//! last hidden; selecting it opens the url again. The active tab, and tabs
//! playing audio or using the camera or microphone, never sleep.
//!
//! Threading: everything here runs on the main thread. CEF callbacks never
//! touch `Tabs` directly; they queue an `Ev` and post a drain to the main
//! queue, which runs from the run loop, where neither zgx nor `Tabs` is
//! borrowed. (Not `zgx::native_view::post`: zgx runs those with its frames,
//! and a locked or sleeping display draws none, which stalled tabs and CDP.)
use kite_mcp::TabInfo;
use cef::*;
use objc2::rc::Retained;
use objc2_app_kit::{NSAutoresizingMaskOptions, NSView};
use serde_json::json;
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use zgx_script::{ScriptHost, Shared, Value};

pub type TabId = u64;

pub const NEW_TAB_URL: &str = "https://www.google.com/";
const SEARCH_URL: &str = "https://www.google.com/search?q=";
/// The page background before content paints (matches tokens.luau `bg.page`).
const PAGE_BACKGROUND: u32 = 0xFF_19_14_11;

pub static CONTEXT_READY: AtomicBool = AtomicBool::new(false);
/// Browsers created and not yet destroyed (quit waits for zero).
pub static LIVE_BROWSERS: AtomicUsize = AtomicUsize::new(0);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
/// What `browser_api` reads from other threads.
pub static SNAPSHOT: Mutex<Vec<TabInfo>> = Mutex::new(Vec::new());

pub fn next_id() -> TabId {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

/// Events from CEF (and other threads) to the tab model.
pub enum Ev {
    Ready,
    Title(TabId, String),
    Url(TabId, String),
    FaviconUrl(TabId, String),
    Favicon(TabId, u32, u32, Vec<u8>),
    Progress(TabId, f64),
    Loading { tab: TabId, loading: bool, back: bool, forward: bool },
    Popup(String),
    /// The page uses the camera or microphone.
    Capturing(TabId, bool),
    /// A screenshot (JPEG) of the tab, taken as it was hidden.
    Shot(TabId, Vec<u8>),
    /// Whether a tab about to sleep plays audio (it then stays awake).
    Playing(TabId, bool),
    Command(&'static str),
    #[allow(dead_code)]
    Open(TabId, String),
    #[allow(dead_code)]
    Close(TabId),
    /// CEF is ready to close a browser (do_close): tear its view down.
    Detach(Retained<NSView>),
    /// A browser finished closing (on_before_close).
    Closed,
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
    /// The JPEG taken as the tab was last hidden.
    shot: Option<Vec<u8>>,
    /// `host:shot<id>` is set (asleep, or awake and still loading).
    shot_shown: bool,
}

impl Tab {
    fn set_url(&mut self, url: String) {
        // Another site: its icon comes with its own favicon event.
        if host(&self.url) != host(&url) {
            self.favicon = None;
        }
        self.url = url;
    }
}

pub struct Tabs {
    tabs: Vec<Tab>,
    active: Option<TabId>,
    container: Retained<NSView>,
    host: ScriptHost,
    state: Shared,
    window: zgx_desktop::WindowHandle,
    quitting: bool,
}

impl Tabs {
    pub fn new(container: Retained<NSView>, host: ScriptHost, window: zgx_desktop::WindowHandle) -> Self {
        let state = host.shared("kite.tabs", Value::from_json("[]").unwrap());
        host.shared("kite.live", true);
        Self { tabs: Vec::new(), active: None, container, host, state, window, quitting: false }
    }

    fn apply(&mut self, ev: Ev) {
        match ev {
            Ev::Ready => {
                if self.tabs.is_empty() {
                    let (urls, active) = crate::store_glue::saved_session();
                    let ids: Vec<TabId> = urls.iter().map(|url| {
                        let id = next_id();
                        self.open(id, url);
                        id
                    }).collect();
                    match ids.get(active).or(ids.first()) {
                        Some(&id) => self.select(id),
                        None => self.open(next_id(), NEW_TAB_URL),
                    }
                }
            }
            Ev::Title(id, title) => self.update(id, |t| t.title = title),
            Ev::Url(id, url) => self.update(id, |t| t.set_url(url)),
            Ev::FaviconUrl(id, url) => {
                if let Some(live) = self.tabs.iter().find(|t| t.id == id).and_then(|t| t.live.as_ref()) {
                    let mut callback = FaviconDownload::new(id);
                    live.browser.host().unwrap().download_image(
                        Some(&CefString::from(url.as_str())),
                        1,
                        32,
                        0,
                        Some(&mut callback),
                    );
                }
            }
            Ev::Favicon(id, w, h, pixels) => {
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
                if let Some(t) = self.tabs.iter().find(|t| t.id == tab && !loading && !crate::private::is_private(t.id)) {
                    crate::store_glue::visit(&t.url, &t.title);
                }
            }
            Ev::Popup(url) => self.open(next_id(), &url),
            Ev::Capturing(id, on) => self.update(id, |t| t.capturing = on),
            Ev::Shot(id, jpeg) => self.update(id, |t| t.shot = Some(jpeg)),
            Ev::Playing(id, playing) => {
                if !playing {
                    self.put_to_sleep(id);
                }
            }
            Ev::Open(id, url) => self.open(id, &url),
            Ev::Close(id) => self.close(id),
            Ev::Command(_) => unreachable!("handled in drain"),
            Ev::Detach(view) => view.removeFromSuperview(),
            Ev::Closed => {
                if self.quitting && LIVE_BROWSERS.load(Ordering::Acquire) == 0 {
                    self.window.close();
                }
            }
            Ev::Quit => self.quit(),
        }
    }

    fn update(&mut self, id: TabId, f: impl FnOnce(&mut Tab)) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            f(tab);
            self.publish();
        }
    }

    /// Push the model to Luau (`kite.tabs`) and the cross-thread snapshot.
    pub fn publish(&self) {
        let list: Vec<_> = self
            .tabs
            .iter()
            .map(|t| {
                let (agent_chat, agent_done) = crate::orchestra::tab_owner(t.id);
                json!({
                    "id": t.id,
                    "title": if t.title.is_empty() { t.url.clone() } else { t.title.clone() },
                    "url": t.url,
                    "favicon": t.favicon,
                    "loading": t.loading,
                    "progress": t.progress,
                    "active": Some(t.id) == self.active,
                    "can_back": t.can_back,
                    "can_forward": t.can_forward,
                    "sleeping": t.live.is_none(),
                    "screenshot": t.shot_shown.then(|| format!("host:shot{}", t.id)),
                    "agent_chat": agent_chat,
                    "agent_done": agent_done,
                })
            })
            .collect();
        self.state.set(Value::from_json(&serde_json::Value::Array(list).to_string()).unwrap());
        // Private tabs never reach agents (nor the saved session).
        *SNAPSHOT.lock().unwrap() = self
            .tabs
            .iter()
            .filter(|t| !crate::private::is_private(t.id))
            .map(|t| TabInfo { id: t.id, url: t.url.clone(), title: t.title.clone(), active: Some(t.id) == self.active })
            .collect();
    }

    pub fn open(&mut self, id: TabId, url: &str) {
        if self.quitting {
            return;
        }
        if !CONTEXT_READY.load(Ordering::Acquire) {
            return; // Ev::Ready opens the first tab.
        }
        let Some(live) = self.create_browser(id, url) else { return };
        self.tabs.push(Tab {
            id,
            live: Some(live),
            title: String::new(),
            url: url.to_string(),
            favicon: None,
            loading: true,
            progress: 0.0,
            can_back: false,
            can_forward: false,
            seen: Instant::now(),
            capturing: false,
            shot: None,
            shot_shown: false,
        });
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
            crate::private::request_context(id).as_mut(),
        ) else {
            eprintln!("kite: could not create a browser for {url}");
            return None;
        };
        let handle = browser.host().unwrap().window_handle() as *mut NSView;
        let view = unsafe { Retained::retain(handle) }.expect("browser view");
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        view.setFrame(bounds);
        let devtools = browser.host().unwrap().add_dev_tools_message_observer(Some(&mut TabDevTools::new(id)))?;
        Some(Live { browser, view, _devtools: devtools })
    }

    pub fn select(&mut self, id: TabId) {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else { return };
        if self.tabs[index].live.is_none() {
            let url = self.tabs[index].url.clone();
            let Some(live) = self.create_browser(id, &url) else { return };
            crate::cdp::forget(id);
            let tab = &mut self.tabs[index];
            tab.live = Some(live);
            tab.loading = true;
        }
        let previous = self.active.replace(id);
        let now = Instant::now();
        for tab in &mut self.tabs {
            let shown = tab.id == id;
            if shown || Some(tab.id) == previous {
                tab.seen = now;
            }
            let Some(live) = &tab.live else { continue };
            // The picture a sleeping tab keeps: taken now, while it is still
            // on screen (a hidden page has no fresh frame).
            if !shown && Some(tab.id) == previous && previous != Some(id) {
                devtools(&live.browser, SHOT_ID, "Page.captureScreenshot", json!({"format": "jpeg", "quality": 70}));
            }
            live.view.setHidden(!shown);
            live.browser.host().unwrap().was_hidden(!shown as i32);
        }
        self.publish();
    }

    /// Put a tab to sleep, unless it is shown, uses the camera or microphone,
    /// or plays audio (asked of the page first: Ev::Playing).
    pub fn sleep(&mut self, id: TabId) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else { return };
        let Some(live) = &tab.live else { return };
        if Some(id) == self.active || tab.capturing {
            return;
        }
        devtools(&live.browser, PLAYING_ID, "Runtime.evaluate", json!({"expression": PLAYING_JS, "returnByValue": true}));
    }

    /// Every awake tab not shown for the sleep timeout.
    pub fn sleep_idle(&mut self) {
        let idle: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|t| t.live.is_some() && t.seen.elapsed() >= sleep_after())
            .map(|t| t.id)
            .collect();
        for id in idle {
            self.sleep(id);
        }
    }

    fn put_to_sleep(&mut self, id: TabId) {
        if Some(id) == self.active {
            return;
        }
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else { return };
        let Some(live) = tab.live.take() else { return };
        crate::cdp::forget(id);
        live.view.setHidden(true);
        live.browser.host().unwrap().close_browser(1);
        tab.loading = false;
        tab.progress = 0.0;
        if let Some(image) = tab.shot.as_deref().and_then(decode_shot) {
            self.host.image(&format!("shot{id}"), Some(Arc::new(image)));
            tab.shot_shown = true;
        }
        self.publish();
    }

    pub fn close(&mut self, id: TabId) {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else { return };
        let tab = self.tabs.remove(index);
        crate::cdp::forget(id);
        if let Some(live) = &tab.live {
            live.view.setHidden(true);
            live.browser.host().unwrap().close_browser(1);
        }
        if tab.shot_shown {
            self.host.image(&format!("shot{id}"), None);
        }
        if self.active == Some(id) {
            self.active = None;
            // The neighbour below, else above, as browsers do.
            if let Some(next) = self.tabs.get(index).or_else(|| self.tabs.last()).map(|t| t.id) {
                self.select(next);
                return;
            }
        }
        if self.tabs.is_empty() && !self.quitting {
            self.open(next_id(), NEW_TAB_URL);
            return;
        }
        self.publish();
    }

    /// A tab's browser, for CDP (cdp.rs).
    pub fn browser(&self, id: TabId) -> Option<Browser> {
        self.tabs.iter().find(|t| t.id == id).and_then(|t| t.live.as_ref().map(|l| l.browser.clone()))
    }

    fn active_tab(&self) -> Option<&Tab> {
        self.tabs.iter().find(|t| Some(t.id) == self.active)
    }

    /// The active tab's browser (the active tab is always awake).
    fn active_browser(&self) -> Option<&Browser> {
        self.active_tab().and_then(|t| t.live.as_ref()).map(|l| &l.browser)
    }

    /// Navigate the active tab to what was typed in the omnibox.
    pub fn navigate(&mut self, text: &str) {
        let url = fix_url(text);
        let (Some(id), Some(browser)) = (self.active, self.active_browser()) else {
            self.open(next_id(), &url);
            return;
        };
        browser.main_frame().unwrap().load_url(Some(&CefString::from(url.as_str())));
        self.update(id, |t| t.set_url(url));
        self.focus_page();
    }

    /// Run JavaScript in the active page's main frame (no result).
    pub fn eval(&self, code: &str) {
        if let Some(browser) = self.active_browser() {
            let frame = browser.main_frame().unwrap();
            frame.execute_java_script(Some(&CefString::from(code)), None, 0);
        }
    }

    /// Debug: ⌘<key> into the active page, as typed (debug.rs `cmdkey`).
    pub fn send_cmd_key(&self, key: char) {
        let Some(browser) = self.active_browser() else { return };
        let code = match key {
            '[' => 0xDB,
            ']' => 0xDD,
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
        browser.host().unwrap().send_key_event(Some(&event));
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

    /// Give the keyboard to the active page.
    pub fn focus_page(&self) {
        let Some(live) = self.active_tab().and_then(|t| t.live.as_ref()) else { return };
        if let Some(window) = live.view.window() {
            window.makeFirstResponder(Some(&live.view));
        }
        live.browser.host().unwrap().set_focus(1);
    }

    /// Close every browser and the window; main() shuts CEF down once the
    /// browsers are gone.
    pub fn quit(&mut self) {
        if self.quitting {
            return;
        }
        self.quitting = true;
        // The window closes once the last browser has (Ev::Closed).
        let live: Vec<Live> = self.tabs.drain(..).filter_map(|t| t.live).collect();
        if live.is_empty() {
            self.window.close();
            return;
        }
        for live in live {
            live.browser.host().unwrap().close_browser(1);
        }
    }

    pub fn close_all(&mut self) {
        self.quitting = true;
        for live in self.tabs.drain(..).filter_map(|t| t.live) {
            live.browser.host().unwrap().close_browser(1);
        }
    }

    pub fn active_id(&self) -> Option<TabId> {
        self.active
    }
}

/// The host of a URL ("" when it has none).
fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or("", |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or("")
}

/// What was typed: a URL as is, a host gets https, anything else a search.
pub fn fix_url(text: &str) -> String {
    let text = text.trim();
    if text.contains("://") || text.starts_with("about:") || text.starts_with("data:") {
        return text.to_string();
    }
    let host_like = !text.contains(' ')
        && (text.contains('.') || text.starts_with("localhost"))
        && !text.ends_with('.');
    if host_like {
        let scheme = if text.starts_with("localhost") || text.starts_with("127.") { "http" } else { "https" };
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
            Some(KiteKeyboard::new())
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
                send(Ev::Url(self.tab, url.map(|u| u.to_string()).unwrap_or_default()));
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

        fn on_loading_progress_change(&self, _browser: Option<&mut Browser>, progress: f64) {
            send(Ev::Progress(self.tab, progress));
        }

        fn on_media_access_change(&self, _browser: Option<&mut Browser>, has_video_access: i32, has_audio_access: i32) {
            send(Ev::Capturing(self.tab, has_video_access == 1 || has_audio_access == 1));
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
            _target_disposition: WindowOpenDisposition,
            _user_gesture: i32,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut i32>,
        ) -> i32 {
            if let Some(url) = target_url {
                // A private tab's popups stay private.
                if crate::private::is_private(self.tab) {
                    let url = url.to_string();
                    crate::main_thread::run(move || crate::private::open(&url));
                } else {
                    send(Ev::Popup(url.to_string()));
                }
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

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            LIVE_BROWSERS.fetch_sub(1, Ordering::AcqRel);
            send(Ev::Closed);
        }
    }
}

/// Cmd-key events reach the page first; the browser's own shortcuts are
/// taken here, before the page sees them, and run as the Luau command.
const EVENTFLAG_SHIFT_DOWN: u32 = 1 << 1;
const EVENTFLAG_COMMAND_DOWN: u32 = 1 << 7;

fn shortcut(event: &KeyEvent) -> Option<&'static str> {
    if event.type_ != KeyEventType::RAWKEYDOWN || event.modifiers & EVENTFLAG_COMMAND_DOWN == 0 {
        return None;
    }
    if event.modifiers & EVENTFLAG_SHIFT_DOWN != 0 {
        return match event.windows_key_code {
            0x4E => Some("new_private_tab"), // N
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
        0xBB => Some("zoom_in"),       // =
        0xBD => Some("zoom_out"),      // -
        0x30 => Some("zoom_reset"),    // 0
        _ => None,
    }
}

wrap_keyboard_handler! {
    struct KiteKeyboard;

    impl KeyboardHandler {
        fn on_pre_key_event(
            &self,
            _browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: *mut u8,
            _is_keyboard_shortcut: Option<&mut i32>,
        ) -> i32 {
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
            if w > 0 && h > 0 {
                send(Ev::Favicon(self.tab, w as u32, h as u32, pixels));
            }
        }
    }
}

// --- Tab sleep. ---

/// DevTools message ids of ours: far above the ones cdp.rs counts up from 1.
const SHOT_ID: i32 = 1 << 30;
const PLAYING_ID: i32 = SHOT_ID + 1;
/// Audible media in the page (not in cross-origin frames: CEF has no
/// "tab is audible" signal).
const PLAYING_JS: &str =
    "[...document.querySelectorAll('audio,video')].some(m => !m.paused && !m.muted && m.volume > 0)";

fn sleep_after() -> Duration {
    let minutes = std::env::var("KITE_TAB_SLEEP_MINUTES").ok().and_then(|m| m.parse().ok()).unwrap_or(20);
    Duration::from_secs(minutes * 60)
}

/// Checks for idle tabs once a minute, from now on.
pub fn start_sleep_timer() {
    crate::engine::run_after(Duration::from_secs(60), || {
        with(|t| t.sleep_idle());
        start_sleep_timer();
    });
}

fn devtools(browser: &Browser, id: i32, method: &str, params: serde_json::Value) {
    let message = json!({"id": id, "method": method, "params": params}).to_string();
    browser.host().unwrap().send_dev_tools_message(Some(message.as_bytes()));
}

/// The screenshot at half its size (a Retina capture is 4 bytes x 2560 x
/// 1640: a quarter of that is plenty for a placeholder).
fn decode_shot(jpeg: &[u8]) -> Option<zgx::image::ImageData> {
    let image = image_create()?;
    image.add_jpeg(1.0, Some(jpeg));
    let (mut w, mut h) = (0, 0);
    let bitmap = image.as_bitmap(1.0, ColorType::RGBA_8888, AlphaType::OPAQUE, Some(&mut w), Some(&mut h))?;
    let mut full = vec![0u8; bitmap.size()];
    bitmap.data(Some(&mut full), 0);
    let (w, h) = (w as usize, h as usize);
    let (hw, hh) = (w / 2, h / 2);
    let mut half = vec![0u8; hw * hh * 4];
    for y in 0..hh {
        for x in 0..hw {
            for c in 0..4 {
                let at = |dx: usize, dy: usize| full[((2 * y + dy) * w + 2 * x + dx) * 4 + c] as u32;
                half[(y * hw + x) * 4 + c] = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4) as u8;
            }
        }
    }
    zgx::image::ImageData::new(hw as u32, hh as u32, half).ok()
}

wrap_dev_tools_message_observer! {
    struct TabDevTools {
        tab: TabId,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(&self, _browser: Option<&mut Browser>, message_id: i32, success: i32, result: Option<&[u8]>) {
            if message_id != SHOT_ID && message_id != PLAYING_ID {
                return;
            }
            let result: serde_json::Value = result.and_then(|r| serde_json::from_slice(r).ok()).unwrap_or_default();
            if message_id == PLAYING_ID {
                // No answer (a crashed page, say) counts as silent.
                send(Ev::Playing(self.tab, success == 1 && result["result"]["value"] == true));
                return;
            }
            let Some(data) = result["data"].as_str() else { return };
            let Some(bytes) = base64_decode(Some(&CefString::from(data))) else { return };
            let mut jpeg = vec![0u8; bytes.size()];
            bytes.data(Some(&mut jpeg), 0);
            send(Ev::Shot(self.tab, jpeg));
        }
    }
}

/// The browser process's context is up: the first tab can open.
pub fn context_ready() {
    CONTEXT_READY.store(true, Ordering::Release);
    send(Ev::Ready);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_text_becomes_a_url() {
        assert_eq!(fix_url("https://a.b/c"), "https://a.b/c");
        assert_eq!(fix_url("example.com"), "https://example.com");
        assert_eq!(fix_url("localhost:3000"), "http://localhost:3000");
        assert_eq!(fix_url("kite browser"), "https://www.google.com/search?q=kite+browser");
        assert_eq!(fix_url("a&b"), "https://www.google.com/search?q=a%26b");
    }

    #[test]
    fn hosts() {
        assert_eq!(host("https://en.wikipedia.org/wiki/Kite"), "en.wikipedia.org");
        assert_eq!(host("https://example.com?q=1"), "example.com");
        assert_eq!(host("about:blank"), "");
    }
}
