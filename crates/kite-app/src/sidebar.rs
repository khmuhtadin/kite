//! The left sidebar's own state (ui/host/contract.luau "Sidebar"): its width (`sidebar_width`), bookmarks with
//! their favicons, a tab's unread count from its title, and the page tools of the extensions popup: site info and
//! permissions, DevTools, share, a screenshot of the page and reader mode.
use crate::{agent_runner, main_thread, store_glue, tabs, tabs::TabId};
use cef::*;
use serde_json::{json, Value as Json};
use std::{
    cell::RefCell,
    collections::HashSet,
    path::{Path, PathBuf},
};
use zgx_script::{ScriptHost, Value};

pub const MIN_WIDTH: f64 = 160.0;
pub const MAX_WIDTH: f64 = 480.0;
pub const DEFAULT_WIDTH: f64 = 264.0;
/// Where new bookmarks go; it shows as the top level (Chrome's imports put everything under it too).
pub const TOP_FOLDER: &str = "Bookmarks Bar";

pub const ACTIONS: &[&str] = &[
    "set_sidebar_width",
    "set_bookmarks_height",
    "toggle_bookmark",
    "add_bookmark",
    "remove_bookmark",
    "move_bookmark",
    "rename_bookmark_folder",
    "site_info",
    "open_devtools",
    "share_page",
    "screenshot_page",
    "reader_mode",
];

thread_local! {
    /// Hosts of bookmarks; hosts whose favicon was asked for (once per launch); those registered as `host:bfav_<host>`.
    static BOOKMARKED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static PUBLISH_SOON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static ASKED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static ICONS: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// The profile whose bookmarks show: the current space's (`show_bookmarks_of`).
    static PROFILE: RefCell<String> = RefCell::new(crate::profiles::DEFAULT.to_string());
}

// --- Width ---

/// A width the sidebar can take: 160..480 points, whole; anything else is the default.
pub fn clamp_width(w: f64) -> f64 {
    if w.is_finite() { w.clamp(MIN_WIDTH, MAX_WIDTH).round() } else { DEFAULT_WIDTH }
}

/// The saved width (a number in a text file), or the default.
pub fn load_width(path: &Path) -> f64 {
    std::fs::read_to_string(path).ok().and_then(|s| s.trim().parse().ok()).map_or(DEFAULT_WIDTH, clamp_width)
}

fn width_path() -> PathBuf {
    crate::data_dir().join("sidebar_width")
}

/// The Bookmarks section's height in points; 0: as tall as its rows (up to a few). The sidebar keeps it within
/// its own height.
pub const MIN_BOOKMARKS_HEIGHT: f64 = 48.0;
pub const MAX_BOOKMARKS_HEIGHT: f64 = 2000.0;

/// A height the Bookmarks section can take: 0 (its rows' height), else 48..2000, whole.
pub fn clamp_bookmarks_height(h: f64) -> f64 {
    if h.is_finite() && h > 0.0 { h.clamp(MIN_BOOKMARKS_HEIGHT, MAX_BOOKMARKS_HEIGHT).round() } else { 0.0 }
}

/// The saved height, or 0.
pub fn load_bookmarks_height(path: &Path) -> f64 {
    std::fs::read_to_string(path).ok().and_then(|s| s.trim().parse().ok()).map_or(0.0, clamp_bookmarks_height)
}

fn bookmarks_height_path() -> PathBuf {
    crate::data_dir().join("bookmarks_height")
}

// --- Badges ---

/// The unread count a page puts in its title: "(12) Inbox", "Inbox (3) - me@x.com - Gmail", "(99+) Feed".
/// More than 99 is "99+"; zero is none.
pub fn badge(title: &str) -> Option<String> {
    let mut rest = title;
    while let Some(open) = rest.find('(') {
        rest = &rest[open + 1..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        let after = &rest[digits.len()..];
        let plus = after.starts_with('+');
        let after = if plus { &after[1..] } else { after };
        // Three digits at most: "(2021)" is a year, not a count.
        if !digits.is_empty() && digits.len() <= 3 && after.starts_with(')') {
            let n: u32 = digits.parse().ok()?;
            return match n {
                0 => None,
                n if n > 99 || (plus && n == 99) => Some("99+".into()),
                n if plus => Some(format!("{n}+")),
                n => Some(n.to_string()),
            };
        }
    }
    None
}

// --- Bookmarks ---

/// The current space's profile is `profile`: its bookmarks show (tabs.rs, as the space or its profile changes).
pub fn show_bookmarks_of(profile: &str) {
    if PROFILE.with(|p| *p.borrow() != profile) {
        PROFILE.with(|p| *p.borrow_mut() = profile.to_string());
        // Not now: the caller holds the tabs, and publishing reads them (a favicon fetch needs a browser).
        main_thread::run(publish_bookmarks);
    }
}

fn profile() -> String {
    PROFILE.with(|p| p.borrow().clone())
}

/// `kite.bookmarks`: the current space's profile's bookmarks, by folder then position, with its favicon once Kite
/// has it.
pub fn publish_bookmarks() {
    let profile = profile();
    let list = store_glue::with(|s| s.list_bookmarks(None)).unwrap_or_default();
    let mut out = Vec::new();
    for b in list.into_iter().filter(|b| b.profile == profile) {
        let host = crate::pages::site(&b.url);
        if b.url.starts_with("http") && !host.is_empty() {
            BOOKMARKED.with(|m| m.borrow_mut().insert(host.clone()));
            if ASKED.with(|a| a.borrow_mut().insert(host.clone())) {
                fetch_favicon(&host, b.url.starts_with("https://"));
            }
        }
        let icon = ICONS.with(|i| i.borrow().contains(&host)).then(|| format!("host:bfav_{host}"));
        out.push(json!({"id": b.id, "url": b.url, "title": if b.title.is_empty() { &b.url } else { &b.title }, "folder": b.folder, "icon": icon, "profile": b.profile}));
    }
    agent_runner::set_shared("kite.bookmarks", Json::Array(out));
}

/// Publish the bookmarks once, shortly (many favicons arriving together publish once).
fn publish_bookmarks_soon() {
    if PUBLISH_SOON.with(|p| p.replace(true)) {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(300));
        main_thread::run(|| {
            PUBLISH_SOON.with(|p| p.set(false));
            publish_bookmarks();
        });
    });
}

fn favicon_dir() -> PathBuf {
    crate::data_dir().join("Favicons")
}

/// A site's favicon: `Favicons/<host>.png` (kept from a visit), else the site's own /favicon.ico, downloaded by an
/// awake tab (CEF decodes .ico). No third-party favicon service: only the site itself learns of it.
fn fetch_favicon(host: &str, https: bool) {
    if let Ok(png) = std::fs::read(favicon_dir().join(format!("{host}.png"))) {
        if register_png(&format!("bfav_{host}"), &png) {
            ICONS.with(|i| i.borrow_mut().insert(host.to_string()));
        }
        return;
    }
    let Some(browser_host) = tabs::with(|t| t.any_browser()).flatten().and_then(|b| b.host()) else {
        // No page yet: asked again once one shows its own favicon.
        ASKED.with(|a| a.borrow_mut().remove(host));
        return;
    };
    let url = format!("{}://{host}/favicon.ico", if https { "https" } else { "http" });
    let mut callback = BookmarkIcon::new(host.to_string());
    browser_host.download_image(Some(&CefString::from(url.as_str())), 1, 32, 0, Some(&mut callback));
}

wrap_download_image_callback! {
    struct BookmarkIcon {
        host: String,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(&self, _url: Option<&CefString>, _status: i32, image: Option<&mut Image>) {
            let png = image.map(|i| png_bytes(i)).unwrap_or_default();
            let host = self.host.clone();
            main_thread::run(move || site_icon(&host, &png));
        }
    }
}

/// A CEF image as PNG bytes (empty when it has none).
pub fn png_bytes(image: &Image) -> Vec<u8> {
    // CEF refuses the call without somewhere to write the size.
    let (mut w, mut h) = (0, 0);
    let Some(data) = image.as_png(1.0, 1, Some(&mut w), Some(&mut h)) else { return Vec::new() };
    let mut bytes = vec![0u8; data.size()];
    data.data(Some(&mut bytes), 0);
    bytes
}

/// A favicon for `host` (a page's own, or its /favicon.ico): kept and shown when a bookmark is on that site
/// (main thread). A page's icon replaces the kept one at each visit.
pub fn site_icon(host: &str, png: &[u8]) {
    if !png.is_empty() && BOOKMARKED.with(|m| m.borrow().contains(host)) && register_png(&format!("bfav_{host}"), png) {
        let _ = std::fs::create_dir_all(favicon_dir());
        let _ = std::fs::write(favicon_dir().join(format!("{host}.png")), png);
        if ICONS.with(|i| i.borrow_mut().insert(host.to_string())) {
            publish_bookmarks_soon();
        }
    }
}

/// A page finished loading: bookmark favicons not asked for yet (no tab was awake then) are asked for now.
pub fn page_loaded() {
    if ASKED.with(|a| a.borrow().len()) < BOOKMARKED.with(|m| m.borrow().len()) {
        publish_bookmarks_soon();
    }
}

/// Decode a PNG (CEF's decoder) and register it with the script host as `host:<name>` (main thread).
pub fn register_png(name: &str, png: &[u8]) -> bool {
    if !CEF_READY.load(std::sync::atomic::Ordering::Acquire) {
        return false;
    }
    let Some(image) = image_create() else { return false };
    if image.add_png(1.0, Some(png)) == 0 {
        return false;
    }
    let (mut w, mut h) = (0, 0);
    let Some(bitmap) = image.as_bitmap(1.0, ColorType::RGBA_8888, AlphaType::POSTMULTIPLIED, Some(&mut w), Some(&mut h)) else {
        return false;
    };
    let mut pixels = vec![0u8; bitmap.size()];
    bitmap.data(Some(&mut pixels), 0);
    let Ok(data) = zgx::image::ImageData::new(w as u32, h as u32, pixels) else { return false };
    let Some(host) = crate::pages::host() else { return false };
    host.image(name, Some(std::sync::Arc::new(data)));
    true
}

/// Never infer permission from a missing snapshot entry: private and shielded tabs
/// are both absent. Read the active ID and its permitted metadata together.
fn active_page() -> Option<(TabId, String, String)> {
    tabs::with(|t| {
        let (id, url, title) = t.sidebar_page(t.active_id()?)?;
        Some((id, url.to_owned(), title.to_owned()))
    }).flatten()
}

/// A tab drop is resolved at dispatch, never from a stale drag payload. Keep
/// explicit URL bookmarks separate; an invalid tab must not fall back to one.
fn bookmark_source(arg: &Json) -> Option<(String, String)> {
    if let Some(tab) = arg.get("tab") {
        let id = tab.as_u64()?;
        return tabs::with(|t| {
            let (_, url, title) = t.sidebar_page(id)?;
            Some((url.to_owned(), if title.is_empty() { url } else { title }.to_owned()))
        }).flatten();
    }
    let url = arg["url"].as_str()?;
    let title = arg["title"].as_str().filter(|title| !title.is_empty()).unwrap_or(url);
    Some((url.to_owned(), title.to_owned()))
}

// --- Site info ---

/// "secure" (https), "insecure" (http), or "local" (Kite's own pages, files, extensions).
pub fn security(url: &str) -> &'static str {
    if url.starts_with("https://") {
        "secure"
    } else if url.starts_with("http://") {
        "insecure"
    } else {
        "local"
    }
}

/// The site-info popup may already be open when protection begins. Invalidate
/// it synchronously on every change of eligibility, tab or URL, before the tab
/// model publishes. Do not keep a second copy of the URL in a sidebar cache.
pub fn clear_stale_site_info(host: &ScriptHost, page: Option<(TabId, &str, &str)>) {
    let info = host.shared("kite.site_info", Value::Nil);
    let stale = info.signal().with_untracked(|value| stale_site_info(value, page));
    if stale {
        info.set(Value::Nil);
    }
}

fn stale_site_info(value: &Value, page: Option<(TabId, &str, &str)>) -> bool {
    !matches!(value, Value::Nil) && !page.is_some_and(|(id, url, _)| {
        matches!(value.field("tab"), Some(Value::Num(n)) if *n == id as f64)
            && matches!(value.field("url"), Some(Value::Str(s)) if s.as_ref() == url)
    })
}

/// Fail closed on missing state and recheck after CEF: redirects and selection
/// changes can race the queued address event or a nested run loop.
fn current_site_info() -> Option<Json> {
    let (id, url, _) = active_page()?;
    let browser = tabs::with(|t| t.browser(id)).flatten()?;
    let devtools = browser.host()?.has_dev_tools() == 1;
    let frame_url = CefString::from(&browser.main_frame()?.url()).to_string();
    let (current, current_url, _) = active_page()?;
    if current != id || current_url != url || frame_url != url {
        return None;
    }
    Some(json!({
        "tab": id,
        "url": url,
        "host": crate::pages::site(&url),
        "security": security(&url),
        "devtools": devtools,
    }))
}

fn publish_site_info() {
    agent_runner::set_shared("kite.site_info", current_site_info().unwrap_or(Json::Null));
}

// --- Page tools ---

fn open_devtools() {
    let Some(tab) = tabs::with(|t| t.active_id()).flatten() else { return };
    if kite_mcp::is_verifying(tab) { return; }
    crate::secure_target::scripted(tab);
    let Some(browser) = crate::pages::active_browser() else { return };
    let Some(host) = browser.host() else { return };
    // A window of its own (no parent): Chrome style, as CEF makes it.
    host.show_dev_tools(Some(&WindowInfo::default()), None, Some(&BrowserSettings::default()), None);
    publish_site_info();
}

/// macOS's share menu for the active page's URL, by the window's top left (where the popup was).
fn share_page() {
    use objc2::{rc::Retained, runtime::AnyObject, AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApp, NSSharingServicePicker};
    use objc2_foundation::{NSArray, NSPoint, NSRect, NSRectEdge, NSSize, NSString, NSURL};
    let Some((_, url, _)) = active_page() else { return };
    let Some(link) = NSURL::URLWithString(&NSString::from_str(&url)) else { return };
    let mtm = MainThreadMarker::new().unwrap();
    let Some(view) = NSApp(mtm).keyWindow().and_then(|w| w.contentView()) else { return };
    let item: Retained<AnyObject> = link.into();
    let items = NSArray::from_retained_slice(&[item]);
    let picker = unsafe { NSSharingServicePicker::initWithItems(NSSharingServicePicker::alloc(), &items) };
    let h = view.bounds().size.height;
    let y = if view.isFlipped() { 60.0 } else { h - 60.0 };
    picker.showRelativeToRect_ofView_preferredEdge(NSRect::new(NSPoint::new(120.0, y), NSSize::new(1.0, 1.0)), &view, NSRectEdge::MaxX);
}

/// The visible page as a PNG in ~/Downloads, then a notice.
fn screenshot_page() {
    let Some((tab, _, title)) = active_page() else { return };
    std::thread::spawn(move || {
        use base64::Engine;
        use kite_automation::Cdp;
        let shot = crate::cdp::TabCdp { tab }.send("Page.captureScreenshot", json!({"format": "png"}));
        let notice = match shot.ok().and_then(|v| base64::engine::general_purpose::STANDARD.decode(v["data"].as_str()?).ok()) {
            Some(png) => {
                let dir = PathBuf::from(std::env::var("HOME").unwrap()).join("Downloads");
                let name: String = title.chars().filter(|c| !"/:\\".contains(*c)).take(60).collect();
                let path = crate::downloads::unique_path(&dir, &format!("{} screenshot.png", name.trim()));
                match std::fs::write(&path, png) {
                    Ok(()) => json!({"text": format!("Saved {} in Downloads", path.file_name().unwrap().to_string_lossy()), "kind": "success"}),
                    Err(e) => json!({"text": format!("Could not save the screenshot: {e}"), "kind": "error"}),
                }
            }
            None => json!({"text": "Could not take a screenshot of this page", "kind": "error"}),
        };
        main_thread::run(move || agent_runner::notice(notice));
    });
}

/// Reader mode: the page's main text alone, set for reading; run again (or reload) for the page.
const READER_JS: &str = r#"(() => {
  if (window.__kiteReader) { location.reload(); return; }
  window.__kiteReader = true;
  const score = el => [...el.querySelectorAll('p')].reduce((n, p) => n + p.innerText.length, 0);
  let best = document.querySelector('article') || document.querySelector('main');
  if (!best || score(best) < 400) {
    best = document.body;
    for (const el of document.querySelectorAll('div, section')) if (score(el) > score(best) * 0.6 && el.querySelectorAll('p').length > 2 && el !== document.body) best = el;
  }
  const body = best.cloneNode(true);
  body.querySelectorAll('script, style, nav, aside, form, iframe, button, footer, header, noscript, [role=navigation], [aria-hidden=true]').forEach(e => e.remove());
  const title = document.title;
  document.head.querySelectorAll('style, link[rel=stylesheet]').forEach(e => e.remove());
  document.body.removeAttribute('style');
  document.body.innerHTML = '';
  const style = document.createElement('style');
  style.textContent = `html{background:#f7f3ec}body{margin:0;font:19px/1.65 Georgia,serif;color:#2a2520}
    .kr{max-width:680px;margin:0 auto;padding:56px 24px 96px}.kr h1.kt{font-size:34px;line-height:1.2;margin:0 0 28px}
    .kr img,.kr video,.kr figure{max-width:100%;height:auto}.kr a{color:#b2541a}.kr *{max-width:100%;float:none!important;position:static!important}
    @media (prefers-color-scheme: dark){html{background:#1d1b19}body{color:#e8e2d8}.kr a{color:#f0965a}}`;
  document.head.appendChild(style);
  const wrap = document.createElement('div');
  wrap.className = 'kr';
  const h = document.createElement('h1');
  h.className = 'kt';
  h.textContent = title;
  wrap.append(h, body);
  document.body.appendChild(wrap);
  scrollTo(0, 0);
})()"#;

// --- Actions ---

pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| invoke(name, &arg));
    }
    agent_runner::set_shared("kite.sidebar_width", json!(load_width(&width_path())));
    agent_runner::set_shared("kite.bookmarks_height", json!(load_bookmarks_height(&bookmarks_height_path())));
}

/// CEF's image decoder crashes the process before `on_context_initialized`.
pub static CEF_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// CEF is up (its image decoder too): bookmarks with their favicons, and extensions with their icons.
pub fn cef_ready() {
    CEF_READY.store(true, std::sync::atomic::Ordering::Release);
    publish_bookmarks();
    crate::extensions::publish();
}

pub fn invoke(name: &str, arg: &Value) {
    let a: Json = serde_json::from_str(&arg.to_json()).unwrap_or(Json::Null);
    let s = |k: &str| a[k].as_str().unwrap_or_default().to_string();
    match name {
        "set_sidebar_width" => {
            let w = a.as_f64().map_or(DEFAULT_WIDTH, clamp_width);
            if let Err(e) = std::fs::write(width_path(), w.to_string()) {
                eprintln!("kite: sidebar_width: {e}");
            }
            agent_runner::set_shared("kite.sidebar_width", json!(w));
        }
        "set_bookmarks_height" => {
            let h = a.as_f64().map_or(0.0, clamp_bookmarks_height);
            if let Err(e) = std::fs::write(bookmarks_height_path(), h.to_string()) {
                eprintln!("kite: bookmarks_height: {e}");
            }
            agent_runner::set_shared("kite.bookmarks_height", json!(h));
        }
        "toggle_bookmark" => {
            let Some((_, url, title)) = active_page() else { return };
            if !url.starts_with("http") {
                return;
            }
            let ids = store_glue::with(|st| st.bookmarks_of(&url, &profile())).unwrap_or_default();
            if ids.is_empty() {
                store_glue::with(|st| st.add_bookmark(&url, &title, TOP_FOLDER, &profile()));
            } else {
                for id in ids {
                    store_glue::with(|st| st.remove_bookmark(id));
                }
            }
            publish_bookmarks();
        }
        "add_bookmark" => {
            let Some((url, title)) = bookmark_source(&a) else { return };
            if url.is_empty() {
                return;
            }
            let folder = a["folder"].as_str().unwrap_or(TOP_FOLDER).to_string();
            match a["index"].as_u64() {
                Some(index) => store_glue::with_mut(|st| st.add_bookmark_at(&url, &title, &folder, &profile(), index as usize)),
                None => store_glue::with(|st| st.add_bookmark(&url, &title, &folder, &profile())),
            };
            publish_bookmarks();
        }
        "remove_bookmark" => {
            if let Some(id) = a.as_i64() {
                store_glue::with(|st| st.remove_bookmark(id));
                publish_bookmarks();
            }
        }
        "move_bookmark" => {
            let Some(id) = a["id"].as_i64() else { return };
            let folder = a["folder"].as_str().unwrap_or(TOP_FOLDER).to_string();
            let index = a["index"].as_u64().unwrap_or(u64::MAX) as usize;
            store_glue::with_mut(|st| st.move_bookmark(id, &folder, index));
            publish_bookmarks();
        }
        "rename_bookmark_folder" => {
            let (from, to) = (s("from"), s("to"));
            if !from.is_empty() && !to.trim().is_empty() && !to.contains('/') {
                // The last part of the path is renamed: "Bar/Dev" to "Work" is "Bar/Work".
                let to = match from.rsplit_once('/') {
                    Some((parent, _)) => format!("{parent}/{}", to.trim()),
                    None => to.trim().to_string(),
                };
                store_glue::with(|st| st.rename_bookmark_folder(&from, &to, &profile()));
                publish_bookmarks();
            }
        }
        "site_info" => publish_site_info(),
        "open_devtools" => open_devtools(),
        "share_page" => share_page(),
        "screenshot_page" => screenshot_page(),
        "reader_mode" => {
            tabs::with(|t| t.eval(READER_JS));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges_from_titles() {
        assert_eq!(badge("(12) Inbox"), Some("12".into()));
        assert_eq!(badge("Inbox (3) - me@x.com - Gmail"), Some("3".into()));
        assert_eq!(badge("(1,234) Feed"), None, "not a plain count");
        assert_eq!(badge("(250) Notifications"), Some("99+".into()));
        assert_eq!(badge("(99+) Feed"), Some("99+".into()));
        assert_eq!(badge("(9+) Feed"), Some("9+".into()));
        assert_eq!(badge("(0) Inbox"), None);
        assert_eq!(badge("Rust (programming language)"), None);
        assert_eq!(badge("Notes (draft) (4)"), Some("4".into()), "the first count, after other brackets");
        assert_eq!(badge("Plain title"), None);
        assert_eq!(badge("Dune (2021) - IMDb"), None, "a year is not a count");
    }

    #[test]
    fn bookmarks_height_is_clamped_and_kept() {
        assert_eq!(clamp_bookmarks_height(0.0), 0.0, "0: as tall as its rows");
        assert_eq!(clamp_bookmarks_height(-5.0), 0.0);
        assert_eq!(clamp_bookmarks_height(f64::NAN), 0.0);
        assert_eq!(clamp_bookmarks_height(20.0), MIN_BOOKMARKS_HEIGHT);
        assert_eq!(clamp_bookmarks_height(180.6), 181.0);
        assert_eq!(clamp_bookmarks_height(1e9), MAX_BOOKMARKS_HEIGHT);
        let dir = std::env::temp_dir().join(format!("kite-bookmarks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bookmarks_height");
        assert_eq!(load_bookmarks_height(&path), 0.0, "no file: its rows' height");
        std::fs::write(&path, "240").unwrap();
        assert_eq!(load_bookmarks_height(&path), 240.0);
        std::fs::write(&path, "10").unwrap();
        assert_eq!(load_bookmarks_height(&path), MIN_BOOKMARKS_HEIGHT);
        std::fs::write(&path, "tall").unwrap();
        assert_eq!(load_bookmarks_height(&path), 0.0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn width_is_clamped_and_kept() {
        assert_eq!(clamp_width(100.0), MIN_WIDTH);
        assert_eq!(clamp_width(120.0), 160.0, "narrower collapses it instead (ui/features/sidebar.luau)");
        assert_eq!(clamp_width(200.0), 200.0);
        assert_eq!(clamp_width(900.0), MAX_WIDTH);
        assert_eq!(clamp_width(301.4), 301.0);
        assert_eq!(clamp_width(f64::NAN), DEFAULT_WIDTH);
        let dir = std::env::temp_dir().join(format!("kite-sidebar-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sidebar_width");
        assert_eq!(load_width(&path), DEFAULT_WIDTH, "no file: the default");
        std::fs::write(&path, "320").unwrap();
        assert_eq!(load_width(&path), 320.0);
        std::fs::write(&path, "9000").unwrap();
        assert_eq!(load_width(&path), MAX_WIDTH);
        std::fs::write(&path, "wide").unwrap();
        assert_eq!(load_width(&path), DEFAULT_WIDTH);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn site_info_expires_on_shield_redirect_switch_or_close() {
        let url = "https://fixture.invalid/account?synthetic=before";
        let info = Value::from_json(&json!({"tab": 19, "url": url}).to_string()).unwrap();
        assert!(!stale_site_info(&info, Some((19, url, "same page"))));
        assert!(stale_site_info(&info, None), "shielded or closed");
        assert!(stale_site_info(&info, Some((19, "https://fixture.invalid/redirect", ""))));
        assert!(stale_site_info(&info, Some((20, url, ""))));
        assert!(!stale_site_info(&Value::Nil, None));
    }

    #[test]
    fn dropped_tab_never_falls_back_to_a_supplied_url() {
        let url = "https://fixture.invalid/private?synthetic=never-save";
        assert_eq!(bookmark_source(&json!({"tab": 42, "url": url})), None);
        assert_eq!(bookmark_source(&json!({"tab": "bad", "url": url})), None);
        assert_eq!(bookmark_source(&json!({"url": url})), Some((url.into(), url.into())));
    }

    #[test]
    fn security_from_scheme() {
        assert_eq!(security("https://a.com"), "secure");
        assert_eq!(security("http://a.com"), "insecure");
        assert_eq!(security("chrome-extension://abc/popup.html"), "local");
    }
}
