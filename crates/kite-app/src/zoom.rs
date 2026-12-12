//! Zoom. The whole app (⌘+ ⌘− ⌘0): Kite's UI (zgx's window zoom, set by
//! Luau from `kite.zoom.ui`) and every page with it, so a page looks the
//! same beside the chrome. Per site, on top of that (⌥⌘+ ⌥⌘− ⌥⌘0, Chrome's
//! steps): the page alone. Pages get their zoom as they start loading; both
//! are kept in `<data>/zoom.json`.
//! Publishes `kite.zoom`: { ui: number (1 = 100%), sites: { [site]: percent } }.
use cef::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{collections::BTreeMap, path::Path, sync::Mutex};

const STEPS: &[u32] = &[25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500];
/// The whole app's steps.
const APP_STEPS: &[u32] = &[67, 75, 80, 90, 100, 110, 125, 150, 175, 200];

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Zoom {
    pub ui: f64,
    /// Site -> percent; 100 is not stored.
    pub sites: BTreeMap<String, u32>,
}

impl Default for Zoom {
    fn default() -> Self {
        Zoom { ui: 1.0, sites: BTreeMap::new() }
    }
}

/// The step after `now` in `steps`: in (1), out (-1), or 100 (0); the last one at either end.
fn next(steps: &[u32], now: u32, dir: i32) -> u32 {
    match dir {
        0 => 100,
        d if d > 0 => steps.iter().copied().find(|&s| s > now).unwrap_or(now),
        _ => steps.iter().rev().copied().find(|&s| s < now).unwrap_or(now),
    }
}

impl Zoom {
    pub fn load(path: &Path) -> Zoom {
        std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) {
        let _ = std::fs::write(path, serde_json::to_vec_pretty(self).unwrap());
    }

    pub fn percent(&self, site: &str) -> u32 {
        self.sites.get(site).copied().unwrap_or(100)
    }

    /// One step of a site's page zoom in (1), out (-1), or back to 100% (0). Returns the new percent.
    pub fn step(&mut self, site: &str, dir: i32) -> u32 {
        let next = next(STEPS, self.percent(site), dir);
        if next == 100 {
            self.sites.remove(site);
        } else {
            self.sites.insert(site.to_string(), next);
        }
        next
    }

    /// One step of the whole app's zoom. Returns the new zoom (1 = 100%).
    pub fn step_app(&mut self, dir: i32) -> f64 {
        self.ui = next(APP_STEPS, (self.ui * 100.0).round() as u32, dir) as f64 / 100.0;
        self.ui
    }

    /// The zoom a site's page shows at: the app's times its own.
    pub fn page_factor(&self, site: &str) -> f64 {
        self.ui * self.percent(site) as f64 / 100.0
    }
}

static STATE: Mutex<Option<Zoom>> = Mutex::new(None);

fn file() -> std::path::PathBuf {
    crate::data_dir().join("zoom.json")
}

fn with<R>(f: impl FnOnce(&mut Zoom) -> R) -> R {
    let mut guard = STATE.lock().unwrap();
    f(guard.get_or_insert_with(|| Zoom::load(&file())))
}

/// The app's zoom (1 = 100%): native views inside the page card (split panes, the peek) are placed in it.
pub fn ui() -> f64 {
    with(|z| z.ui)
}

/// CEF's zoom level for a factor (1 = 100%; each level is 20% more).
pub fn level(factor: f64) -> f64 {
    factor.ln() / 1.2f64.ln()
}

pub fn publish() {
    let z = with(|z| z.clone());
    crate::pages::publish("kite.zoom", json!({"ui": z.ui, "sites": z.sites}));
}

/// Zoom a page that starts loading as the app and its site are zoomed.
pub fn apply(browser: &Browser, url: &str) {
    let factor = with(|z| z.page_factor(&crate::pages::site(url)));
    if let Some(host) = browser.host() {
        host.set_zoom_level(level(factor));
    }
}

/// Every open page again, after the app's zoom changed; and the panes and peek placed at it once zgx has
/// moved the page card (its next frames).
fn apply_all() {
    for browser in crate::tabs::with(|t| t.browsers()).unwrap_or_default() {
        if let Some(frame) = browser.main_frame() {
            apply(&browser, &CefString::from(&frame.url()).to_string());
        }
    }
    for ms in [50, 250] {
        crate::engine::run_after(std::time::Duration::from_millis(ms), || {
            crate::main_thread::run(|| {
                crate::tabs::with(|t| t.layout());
            });
        });
    }
}

/// ⌘+ (1), ⌘− (-1), ⌘0 (0): the whole app.
pub fn step_app(dir: i32) {
    with(|z| {
        z.step_app(dir);
        z.save(&file());
    });
    publish();
    apply_all();
}

/// ⌥⌘+ (1), ⌥⌘− (-1), ⌥⌘0 (0): the active page's site alone.
pub fn step(dir: i32) {
    let Some(browser) = crate::pages::active_browser() else { return };
    let Some(frame) = browser.main_frame() else { return };
    let site = crate::pages::site(&CefString::from(&frame.url()).to_string());
    let factor = with(|z| {
        z.step(&site, dir);
        z.save(&file());
        z.page_factor(&site)
    });
    if let Some(host) = browser.host() {
        host.set_zoom_level(level(factor));
    }
    publish();
}

/// The app's zoom (1 = 100%), within its steps' 0.67..2.
pub fn set_ui(zoom: f64) {
    with(|z| {
        z.ui = zoom.clamp(0.67, 2.0);
        z.save(&file());
    });
    publish();
    apply_all();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_and_persistence() {
        let path = std::env::temp_dir().join(format!("kite-zoom-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut z = Zoom::load(&path);
        assert_eq!(z, Zoom::default());
        assert_eq!(z.step("a.com", 1), 110);
        assert_eq!(z.step("a.com", 1), 125);
        assert_eq!(z.step("b.com", -1), 90);
        z.ui = 1.25;
        z.save(&path);
        let back = Zoom::load(&path);
        assert_eq!(back.percent("a.com"), 125);
        assert_eq!(back.percent("b.com"), 90);
        assert_eq!(back.percent("c.com"), 100);
        assert_eq!(back.ui, 1.25);
        z.step("a.com", 0);
        assert!(!z.sites.contains_key("a.com"));
        let mut max = Zoom::default();
        for _ in 0..30 {
            max.step("x", 1);
        }
        assert_eq!(max.percent("x"), 500);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn app_steps() {
        let mut z = Zoom::default();
        let ups: Vec<f64> = (0..7).map(|_| z.step_app(1)).collect();
        assert_eq!(ups, [1.1, 1.25, 1.5, 1.75, 2.0, 2.0, 2.0]);
        assert_eq!(z.step_app(0), 1.0);
        let downs: Vec<f64> = (0..6).map(|_| z.step_app(-1)).collect();
        assert_eq!(downs, [0.9, 0.8, 0.75, 0.67, 0.67, 0.67]);
        // Off the steps (set_ui): the next one each way.
        z.ui = 1.2;
        assert_eq!(z.step_app(1), 1.25);
        z.ui = 1.2;
        assert_eq!(z.step_app(-1), 1.1);
        // A page shows at the app's zoom times its site's.
        z.ui = 1.25;
        z.sites.insert("a.com".into(), 80);
        assert_eq!(z.page_factor("a.com"), 1.0);
        assert_eq!(z.page_factor("b.com"), 1.25);
    }

    #[test]
    fn levels() {
        assert_eq!(level(1.0), 0.0);
        assert!((level(1.2) - 1.0).abs() < 1e-9);
    }
}
