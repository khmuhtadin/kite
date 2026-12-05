//! Boosts: the user's CSS and JS for a site, in `<data>/boosts/<site>.css` and
//! `<site>.js` (`<site>.off` while turned off), injected when its pages load
//! (pages.rs `on_load_end`). Agents save them through kite-mcp's `boost_save`,
//! which kite-perm always asks about.
//! Publishes `kite.boosts`: { { host, css, js, enabled } }.
use serde_json::json;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq)]
pub struct Boost {
    pub host: String,
    pub css: String,
    pub js: String,
    pub enabled: bool,
}

pub fn dir() -> PathBuf {
    crate::data_dir().join("boosts")
}

/// A site name that is safe as a file name: letters, digits, `.`, `-`, `:`.
fn valid(host: &str) -> bool {
    !host.is_empty()
        && !host.starts_with('.')
        && !host.contains("..")
        && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
}

fn normalize(host: &str) -> String {
    host.trim().trim_start_matches("www.").to_lowercase()
}

pub fn lookup(dir: &Path, host: &str) -> Option<Boost> {
    let host = normalize(host);
    if !valid(&host) {
        return None;
    }
    let css = std::fs::read_to_string(dir.join(format!("{host}.css"))).unwrap_or_default();
    let js = std::fs::read_to_string(dir.join(format!("{host}.js"))).unwrap_or_default();
    if css.is_empty() && js.is_empty() {
        return None;
    }
    let enabled = !dir.join(format!("{host}.off")).exists();
    Some(Boost { host, css, js, enabled })
}

/// Save a site's boost; an empty part removes that file.
pub fn save(dir: &Path, host: &str, css: &str, js: &str) -> anyhow::Result<()> {
    let host = normalize(host);
    anyhow::ensure!(valid(&host), "not a site name: {host:?}");
    std::fs::create_dir_all(dir)?;
    for (ext, text) in [("css", css), ("js", js)] {
        let path = dir.join(format!("{host}.{ext}"));
        if text.is_empty() {
            let _ = std::fs::remove_file(path);
        } else {
            std::fs::write(path, text)?;
        }
    }
    Ok(())
}

pub fn remove(dir: &Path, host: &str) {
    let host = normalize(host);
    if valid(&host) {
        for ext in ["css", "js", "off"] {
            let _ = std::fs::remove_file(dir.join(format!("{host}.{ext}")));
        }
    }
}

pub fn toggle(dir: &Path, host: &str) {
    let host = normalize(host);
    if !valid(&host) {
        return;
    }
    let off = dir.join(format!("{host}.off"));
    if off.exists() {
        let _ = std::fs::remove_file(off);
    } else {
        let _ = std::fs::write(off, "");
    }
}

pub fn list(dir: &Path) -> Vec<Boost> {
    let mut hosts: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.strip_suffix(".css").or_else(|| name.strip_suffix(".js")).map(str::to_string)
        })
        .collect();
    hosts.sort();
    hosts.dedup();
    hosts.iter().filter_map(|h| lookup(dir, h)).collect()
}

/// JS adding (or replacing) a `<style id=...>` with `css`.
pub fn style_js(id: &str, css: &str) -> String {
    format!(
        "(()=>{{let s=document.getElementById({id:?});if(!s){{s=document.createElement('style');s.id={id:?};\
         (document.head||document.documentElement).appendChild(s)}}s.textContent={css};}})();",
        css = serde_json::to_string(css).unwrap()
    )
}

/// The JS that applies a boost to the loaded page.
pub fn script(b: &Boost) -> String {
    let mut js = String::new();
    if !b.css.is_empty() {
        js.push_str(&style_js("kite-boost", &b.css));
    }
    if !b.js.is_empty() {
        js.push_str(&format!("try{{{}\n}}catch(e){{console.error('kite boost',e)}};", b.js));
    }
    js
}

pub fn publish() {
    let list: Vec<_> = list(&dir())
        .into_iter()
        .map(|b| json!({"host": b.host, "css": b.css, "js": b.js, "enabled": b.enabled}))
        .collect();
    crate::pages::publish("kite.boosts", json!(list));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kite-boosts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn save_lookup_toggle_remove() {
        let dir = temp("cycle");
        assert_eq!(lookup(&dir, "example.com"), None);
        save(&dir, "www.Example.com", "body{color:red}", "").unwrap();
        let b = lookup(&dir, "example.com").unwrap();
        assert_eq!((b.host.as_str(), b.css.as_str(), b.js.as_str(), b.enabled), ("example.com", "body{color:red}", "", true));
        assert_eq!(lookup(&dir, "www.example.com").unwrap().host, "example.com");
        assert_eq!(lookup(&dir, "other.com"), None);
        toggle(&dir, "example.com");
        assert!(!lookup(&dir, "example.com").unwrap().enabled);
        toggle(&dir, "example.com");
        assert!(lookup(&dir, "example.com").unwrap().enabled);
        save(&dir, "news.ycombinator.com", "", "console.log(1)").unwrap();
        assert_eq!(list(&dir).len(), 2);
        remove(&dir, "example.com");
        assert_eq!(lookup(&dir, "example.com"), None);
        assert_eq!(list(&dir).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn host_names_cannot_escape_the_folder() {
        let dir = temp("escape");
        assert!(save(&dir, "../evil", "x", "").is_err());
        assert!(save(&dir, "a/b", "x", "").is_err());
        assert!(save(&dir, "", "x", "").is_err());
        assert_eq!(lookup(&dir, "../../etc/passwd"), None);
    }

    #[test]
    fn script_injects_css_and_js() {
        let b = Boost { host: "a.com".into(), css: "p{}".into(), js: "go()".into(), enabled: true };
        let js = script(&b);
        assert!(js.contains("\"p{}\"") && js.contains("go()") && js.contains("kite-boost"));
    }
}
