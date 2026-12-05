//! Zoom: page zoom per site (⌘+ ⌘− ⌘0, Chrome's steps), applied as each page
//! starts loading, and the app UI's zoom; both kept in `<data>/zoom.json`.
//! Publishes `kite.zoom`: { ui: number (1 = 100%), sites: { [site]: percent } }.
use cef::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{collections::BTreeMap, path::Path, sync::Mutex};

const STEPS: &[u32] = &[25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500];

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

    /// One step in (1), out (-1), or back to 100% (0). Returns the new percent.
    pub fn step(&mut self, site: &str, dir: i32) -> u32 {
        let now = self.percent(site);
        let next = match dir {
            0 => 100,
            d if d > 0 => STEPS.iter().copied().find(|&s| s > now).unwrap_or(now),
            _ => STEPS.iter().rev().copied().find(|&s| s < now).unwrap_or(now),
        };
        if next == 100 {
            self.sites.remove(site);
        } else {
            self.sites.insert(site.to_string(), next);
        }
        next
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

/// CEF's zoom level for a percent (each level is 20% more).
pub fn level(percent: u32) -> f64 {
    (percent as f64 / 100.0).ln() / 1.2f64.ln()
}

pub fn publish() {
    let z = with(|z| z.clone());
    crate::pages::publish("kite.zoom", json!({"ui": z.ui, "sites": z.sites}));
}

/// Zoom a page that starts loading as its site was zoomed.
pub fn apply(browser: &Browser, url: &str) {
    let percent = with(|z| z.percent(&crate::pages::site(url)));
    if let Some(host) = browser.host() {
        host.set_zoom_level(level(percent));
    }
}

/// ⌘+ (1), ⌘− (-1), ⌘0 (0) on the active page.
pub fn step(dir: i32) {
    let Some(browser) = crate::pages::active_browser() else { return };
    let Some(frame) = browser.main_frame() else { return };
    let site = crate::pages::site(&CefString::from(&frame.url()).to_string());
    let percent = with(|z| {
        let p = z.step(&site, dir);
        z.save(&file());
        p
    });
    browser.host().unwrap().set_zoom_level(level(percent));
    publish();
}

/// The app UI's zoom (1 = 100%), within zgx's 0.25..5.
pub fn set_ui(zoom: f64) {
    with(|z| {
        z.ui = zoom.clamp(0.25, 5.0);
        z.save(&file());
    });
    publish();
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
    fn levels() {
        assert_eq!(level(100), 0.0);
        assert!((level(120) - 1.0).abs() < 1e-9);
    }
}
