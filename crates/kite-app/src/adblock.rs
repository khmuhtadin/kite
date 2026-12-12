//! Ad and tracker blocking, on by default: Brave's `adblock` engine with
//! EasyList and EasyPrivacy, downloaded into `<data>/adblock` on first run and
//! again when older than a week. Requests are matched in CEF's resource
//! request handler (IO thread); hide rules for the page's site are injected
//! as CSS when it loads. Sites in `off.json` are not filtered.
//! Publishes `kite.adblock`: { off = { site }, blocked = { { tab, count } }, rules }.
use crate::tabs::TabId;
use adblock::{lists::ParseOptions, request::Request as AdRequest, Engine, FilterSet};
use cef::*;
use serde_json::json;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        LazyLock, Mutex, RwLock,
    },
    time::{Duration, SystemTime},
};

const LISTS: &[(&str, &str)] = &[
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    ("easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt"),
];
const REFRESH: Duration = Duration::from_secs(7 * 24 * 3600);

static ENGINE: RwLock<Option<Engine>> = RwLock::new(None);
static RULES: AtomicUsize = AtomicUsize::new(0);
static OFF: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
static BLOCKED: LazyLock<Mutex<HashMap<TabId, u32>>> = LazyLock::new(Default::default);
/// `kite.adblock` needs publishing (set from any thread, read by a main-thread timer).
static DIRTY: AtomicBool = AtomicBool::new(true);

fn dir() -> PathBuf {
    crate::data_dir().join("adblock")
}

pub fn install() {
    let off: Vec<String> = std::fs::read(dir().join("off.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    *OFF.lock().unwrap() = off.into_iter().collect();
    std::thread::spawn(load_lists);
    publish_loop();
}

/// Download stale lists, then build the engine from what is on disk.
fn load_lists() {
    let dir = dir();
    std::fs::create_dir_all(&dir).unwrap();
    let mut text = String::new();
    for (name, url) in LISTS {
        let path = dir.join(name);
        let age = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
        if age.is_none_or(|a| a > REFRESH) {
            match download(url) {
                Ok(body) => std::fs::write(&path, body).unwrap(),
                Err(e) => eprintln!("kite: adblock: {url}: {e:#}"),
            }
        }
        if let Ok(list) = std::fs::read_to_string(&path) {
            text.push_str(&list);
            text.push('\n');
        }
    }
    let rules = text.lines().filter(|l| !l.is_empty() && !l.starts_with('!')).count();
    *ENGINE.write().unwrap() = Some(engine(&text));
    RULES.store(rules, Ordering::Relaxed);
    DIRTY.store(true, Ordering::Relaxed);
    eprintln!("kite: adblock: {rules} rules");
}

fn download(url: &str) -> anyhow::Result<String> {
    Ok(ureq::get(url).call()?.body_mut().with_config().limit(20 << 20).read_to_string()?)
}

pub fn engine(list: &str) -> Engine {
    let mut set = FilterSet::new(false);
    set.add_filter_list(list.to_string(), ParseOptions::default());
    Engine::new_with_filter_set(set)
}

/// Whether `url`, loaded as `kind` (adblock's names: script, image, xhr, ...) by
/// the page at `page`, is an ad or tracker.
pub fn blocks(engine: &Engine, url: &str, page: &str, kind: &str) -> bool {
    match AdRequest::new(url, page, kind, "GET") {
        Ok(request) => engine.check_network_request(&request).should_block(),
        Err(_) => false,
    }
}

/// adblock's request type for a CEF resource type; None: never blocked.
fn kind(t: ResourceType) -> Option<&'static str> {
    Some(match t {
        t if t == ResourceType::SUB_FRAME => "sub_frame",
        t if t == ResourceType::STYLESHEET => "stylesheet",
        t if t == ResourceType::SCRIPT => "script",
        t if t == ResourceType::IMAGE || t == ResourceType::FAVICON => "image",
        t if t == ResourceType::FONT_RESOURCE => "font",
        t if t == ResourceType::MEDIA => "media",
        t if t == ResourceType::XHR => "xhr",
        t if t == ResourceType::PING || t == ResourceType::CSP_REPORT => "ping",
        t if t == ResourceType::OBJECT => "object",
        t if t == ResourceType::SUB_RESOURCE || t == ResourceType::PREFETCH => "other",
        _ => return None,
    })
}

/// CSS hiding the ad elements the lists name for `url`'s site.
pub fn cosmetic_css(url: &str) -> Option<String> {
    if !url.starts_with("http") || !crate::privacy::block_ads() || OFF.lock().unwrap().contains(&crate::pages::site(url)) {
        return None;
    }
    let guard = ENGINE.read().unwrap();
    let resources = guard.as_ref()?.url_cosmetic_resources(url);
    if resources.hide_selectors.is_empty() {
        return None;
    }
    let selectors: Vec<&str> = resources.hide_selectors.iter().map(String::as_str).collect();
    Some(format!("{}{{display:none!important}}", selectors.join(",")))
}

pub fn toggle_site(site: &str) {
    let mut off = OFF.lock().unwrap();
    if !off.remove(site) {
        off.insert(site.to_string());
    }
    let mut list: Vec<&String> = off.iter().collect();
    list.sort();
    std::fs::create_dir_all(dir()).unwrap();
    std::fs::write(dir().join("off.json"), serde_json::to_vec(&list).unwrap()).unwrap();
    DIRTY.store(true, Ordering::Relaxed);
}

/// Publishes `kite.adblock` when it changed, twice a second (main thread).
fn publish_loop() {
    crate::engine::run_after(Duration::from_millis(500), || {
        if DIRTY.swap(false, Ordering::Relaxed) {
            let mut off: Vec<String> = OFF.lock().unwrap().iter().cloned().collect();
            off.sort();
            let blocked: Vec<_> =
                BLOCKED.lock().unwrap().iter().map(|(tab, count)| json!({"tab": tab, "count": count})).collect();
            crate::pages::publish("kite.adblock", json!({"off": off, "blocked": blocked, "rules": RULES.load(Ordering::Relaxed)}));
        }
        publish_loop();
    });
}

// --- CEF: the request handler (tabs.rs's client hands it out per tab). ---

wrap_request_handler! {
    pub struct KiteRequests {
        tab: TabId,
    }

    impl RequestHandler {
        fn on_before_browse(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _user_gesture: i32,
            _is_redirect: i32,
        ) -> i32 {
            if frame.is_some_and(|f| f.is_main() == 1) && crate::secure_target::protected(self.tab) {
                let url = request.map(|r| CefString::from(&r.url()).to_string()).unwrap_or_default();
                return i32::from(!crate::secure_target::navigating(self.tab, &url));
            }
            0
        }

        fn resource_request_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _is_navigation: i32,
            _is_download: i32,
            _request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut i32>,
        ) -> Option<ResourceRequestHandler> {
            Some(KiteResources::new(self.tab))
        }

        fn on_render_process_terminated(&self, browser: Option<&mut Browser>, status: TerminationStatus, error_code: i32, _error_string: Option<&CefString>) {
            if let Some(browser) = browser {
                crate::pages::renderer_crashed(self.tab, browser.identifier(), status, error_code);
            }
        }

        // IO thread. Kite's own sign-in sheet (dialogs.rs), not CEF's window.
        fn auth_credentials(
            &self,
            _browser: Option<&mut Browser>,
            origin_url: Option<&CefString>,
            _is_proxy: i32,
            host: Option<&CefString>,
            _port: i32,
            realm: Option<&CefString>,
            _scheme: Option<&CefString>,
            callback: Option<&mut AuthCallback>,
        ) -> i32 {
            let Some(callback) = callback else { return 0 };
            let text = |s: Option<&CefString>| s.map(|s| s.to_string()).unwrap_or_default();
            crate::dialogs::ask_auth(self.tab, text(host), text(realm), text(origin_url), callback.clone());
            1
        }
    }
}

wrap_resource_request_handler! {
    struct KiteResources {
        tab: TabId,
    }

    impl ResourceRequestHandler {
        // IO thread.
        fn on_before_resource_load(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            let Some(request) = request else { return ReturnValue::CONTINUE };
            if crate::privacy::gpc() {
                request.set_header_by_name(Some(&CefString::from("Sec-GPC")), Some(&CefString::from("1")), 1);
            }
            let t = request.resource_type();
            if t == ResourceType::MAIN_FRAME {
                // A new page: its count starts over.
                if BLOCKED.lock().unwrap().remove(&self.tab).is_some() {
                    DIRTY.store(true, Ordering::Relaxed);
                }
                return ReturnValue::CONTINUE;
            }
            let Some(kind) = kind(t) else { return ReturnValue::CONTINUE };
            if !crate::privacy::block_ads() {
                return ReturnValue::CONTINUE;
            }
            let page = browser
                .and_then(|b| b.main_frame())
                .map(|f| CefString::from(&f.url()).to_string())
                .unwrap_or_default();
            if !page.starts_with("http") || OFF.lock().unwrap().contains(&crate::pages::site(&page)) {
                return ReturnValue::CONTINUE;
            }
            let url = CefString::from(&request.url()).to_string();
            let blocked = ENGINE.read().unwrap().as_ref().is_some_and(|e| blocks(e, &url, &page, kind));
            if !blocked {
                return ReturnValue::CONTINUE;
            }
            *BLOCKED.lock().unwrap().entry(self.tab).or_default() += 1;
            DIRTY.store(true, Ordering::Relaxed);
            ReturnValue::CANCEL
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "\
! a comment
||ads.example.com^
/banner/*$image
@@||ads.example.com/allowed.js
example.org##.sponsored
";

    #[test]
    fn matches_network_rules() {
        let e = engine(LIST);
        let page = "https://news.example.org/";
        assert!(blocks(&e, "https://ads.example.com/x.js", page, "script"));
        assert!(blocks(&e, "https://cdn.example.net/banner/1.png", page, "image"));
        assert!(!blocks(&e, "https://cdn.example.net/banner/1.js", page, "script"));
        assert!(!blocks(&e, "https://ads.example.com/allowed.js", page, "script"));
        assert!(!blocks(&e, "https://news.example.org/app.js", page, "script"));
    }

    #[test]
    fn hide_rules_for_the_site() {
        let e = engine(LIST);
        assert!(e.url_cosmetic_resources("https://example.org/a").hide_selectors.contains(".sponsored"));
        assert!(e.url_cosmetic_resources("https://other.com/").hide_selectors.is_empty());
    }
}
