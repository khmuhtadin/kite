//! Chrome extensions, as far as CEF 158 goes (ui/host/contract.luau "Extensions").
//!
//! CEF 158 has no extension API of its own: `CefRequestContext::LoadExtension` and `CefExtension` went with the
//! Alloy runtime (no `cef_extension.h`, no `load_extension` in cef_request_context.h). Kite runs Chrome's runtime,
//! which carries Chrome's whole extension system, so extensions load the way Chromium loads unpacked ones: the
//! `--load-extension=<dir>,<dir>` switch at launch (engine.rs), into the default profile. Kite's tabs are Alloy
//! style (child views of Kite's window), and Chrome's extension UI (toolbar button, popup bubble, chrome.tabs
//! for these tabs) only exists for Chrome style browsers, so Kite shows an extension's popup page in a peek over
//! the page itself. Changes apply at the next launch: Chromium reads the switch once.
//!
//! Each extension is an unpacked folder in `Extensions/` (enabled) or `Extensions/Disabled/` under Kite's data
//! folder. Importing copies another Chromium browser's installed ones (`<profile>/Extensions/<id>/<version>/`,
//! already unpacked; Chrome's `_metadata` signatures are left out, since an unpacked extension may not have them).
use crate::{agent_runner, main_thread};
use serde_json::{json, Value as Json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use zgx_script::{ScriptHost, Value};

pub const ACTIONS: &[&str] = &["extension_open", "extension_toggle", "extension_remove", "extensions_import", "extensions_reveal"];

pub fn dir() -> PathBuf {
    crate::data_dir().join("Extensions")
}

pub fn disabled_dir() -> PathBuf {
    dir().join("Disabled")
}

/// An unpacked extension on disk.
#[derive(Debug, PartialEq)]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub version: String,
    pub path: PathBuf,
    /// Relative to the folder.
    pub icon: Option<String>,
    pub popup: Option<String>,
    pub options: Option<String>,
    pub manifest_version: u64,
}

/// Chrome's id: the first 16 bytes of SHA-256 of the manifest's `key` (decoded), else of the folder's path,
/// written in the letters a-p.
pub fn extension_id(key: Option<&str>, path: &Path) -> String {
    use base64::Engine;
    let bytes = match key.and_then(|k| base64::engine::general_purpose::STANDARD.decode(k).ok()) {
        Some(k) => k,
        None => path.to_string_lossy().as_bytes().to_vec(),
    };
    Sha256::digest(&bytes)[..16].iter().flat_map(|b| [b >> 4, b & 15]).map(|n| (b'a' + n) as char).collect()
}

/// `__MSG_name__` from `_locales/<default_locale>/messages.json` (keys are case-insensitive).
fn message(dir: &Path, manifest: &Json, text: &str) -> String {
    let Some(key) = text.strip_prefix("__MSG_").and_then(|t| t.strip_suffix("__")) else { return text.to_string() };
    let locale = manifest["default_locale"].as_str().unwrap_or("en");
    let file = dir.join("_locales").join(locale).join("messages.json");
    let messages: Json = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Json::Null);
    messages
        .as_object()
        .and_then(|m| m.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)))
        .and_then(|(_, v)| v["message"].as_str())
        .unwrap_or(key)
        .to_string()
}

/// The largest PNG of a `{size: path}` map (or a lone path).
fn largest_icon(icons: &Json) -> Option<String> {
    if let Some(path) = icons.as_str() {
        return Some(path.to_string());
    }
    icons
        .as_object()?
        .iter()
        .filter(|(_, p)| p.as_str().is_some_and(|p| p.ends_with(".png")))
        .max_by_key(|(size, _)| size.parse::<u32>().unwrap_or(0))
        .and_then(|(_, p)| p.as_str())
        .map(|p| p.trim_start_matches('/').to_string())
}

/// Read a folder's manifest.json.
pub fn read(path: &Path) -> Option<Extension> {
    let manifest: Json = serde_json::from_slice(&std::fs::read(path.join("manifest.json")).ok()?).ok()?;
    let action = if manifest["action"].is_object() { &manifest["action"] } else { &manifest["browser_action"] };
    let page = |v: &Json| v.as_str().filter(|s| !s.is_empty()).map(|s| s.trim_start_matches('/').to_string());
    Some(Extension {
        id: extension_id(manifest["key"].as_str(), path),
        name: message(path, &manifest, manifest["name"].as_str().unwrap_or("Extension")),
        version: manifest["version"].as_str().unwrap_or_default().to_string(),
        path: path.to_path_buf(),
        icon: largest_icon(&manifest["icons"]).or_else(|| largest_icon(&action["default_icon"])),
        popup: page(&action["default_popup"]),
        options: page(&manifest["options_ui"]["page"]).or_else(|| page(&manifest["options_page"])),
        manifest_version: manifest["manifest_version"].as_u64().unwrap_or(0),
    })
}

/// The extensions in a folder (each subfolder with a manifest), by name.
fn list_in(dir: &Path) -> Vec<Extension> {
    let mut list: Vec<Extension> =
        std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| read(&e.path())).collect();
    list.sort_by_key(|e| e.name.to_lowercase());
    list
}

/// The `--load-extension` value: every enabled extension's folder, comma separated; None without any. Chromium
/// writes `_metadata` into a loaded extension, and an unpacked folder with it (or a Manifest V2 one) fails with a
/// modal alert that stops the launch: the folder goes, V2 extensions are left out.
pub fn load_switch() -> Option<String> {
    let list: Vec<Extension> = list_in(&dir()).into_iter().filter(|e| e.manifest_version >= 3).collect();
    for e in &list {
        let _ = std::fs::remove_dir_all(e.path.join("_metadata"));
    }
    let dirs: Vec<String> = list.iter().map(|e| e.path.to_string_lossy().into_owned()).collect();
    (!dirs.is_empty()).then(|| dirs.join(","))
}

/// `kite.extensions`, icons registered as `host:ext_<id>` (main thread).
pub fn publish() {
    let mut out = Vec::new();
    for (enabled, list) in [(true, list_in(&dir())), (false, list_in(&disabled_dir()))] {
        for e in list {
            let icon = e.icon.as_ref().filter(|i| !i.contains("..")).and_then(|i| std::fs::read(e.path.join(i)).ok()).filter(|png| {
                crate::sidebar::register_png(&format!("ext_{}", e.id), png)
            });
            let page = |p: &Option<String>| p.as_ref().map(|p| format!("chrome-extension://{}/{p}", e.id));
            out.push(json!({
                "id": e.id,
                "name": e.name,
                "version": e.version,
                "icon": icon.map(|_| format!("host:ext_{}", e.id)),
                "popup": page(&e.popup),
                "options": page(&e.options),
                "enabled": enabled,
            }));
        }
    }
    agent_runner::set_shared("kite.extensions", Json::Array(out));
}

fn find(id: &str) -> Option<(Extension, bool)> {
    list_in(&dir())
        .into_iter()
        .map(|e| (e, true))
        .chain(list_in(&disabled_dir()).into_iter().map(|e| (e, false)))
        .find(|(e, _)| e.id == id)
}

/// A version folder's name as numbers ("10.2.1_0" → [10, 2, 1, 0]), so 10.0 sorts after 9.0.
fn version_key(dir: &Path) -> Vec<u64> {
    dir.file_name().unwrap_or_default().to_string_lossy().split(['.', '_']).map(|p| p.parse().unwrap_or(0)).collect()
}

/// Copy a folder, without Chrome's `_metadata` and without symlinks.
fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        let kind = entry.file_type()?;
        if name == "_metadata" || kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            copy_dir(&entry.path(), &to.join(&name))?;
        } else {
            std::fs::copy(entry.path(), to.join(&name))?;
        }
    }
    Ok(())
}

/// Copy a browser's installed extensions (every profile) into `into`, each as `<id>/`; ones there already
/// are skipped. Returns how many were copied.
pub fn import_from(profiles: &[PathBuf], into: &Path, skip: impl Fn(&str) -> bool) -> anyhow::Result<usize> {
    let mut n = 0;
    for profile in profiles {
        for entry in std::fs::read_dir(profile.join("Extensions")).into_iter().flatten().flatten() {
            let id = entry.file_name().to_string_lossy().into_owned();
            if id.starts_with('.') || into.join(&id).exists() || skip(&id) {
                continue;
            }
            // The newest version folder.
            let mut versions: Vec<PathBuf> = std::fs::read_dir(entry.path()).into_iter().flatten().flatten().map(|v| v.path()).filter(|v| v.join("manifest.json").exists()).collect();
            versions.sort_by_key(|v| version_key(v));
            let Some(source) = versions.pop() else { continue };
            // Manifest V2 extensions no longer run in Chromium.
            if read(&source).is_none_or(|e| e.manifest_version < 3) {
                continue;
            }
            // A copy that fails halfway goes: it would load broken at every launch.
            if let Err(e) = copy_dir(&source, &into.join(&id)) {
                let _ = std::fs::remove_dir_all(into.join(&id));
                return Err(e.into());
            }
            n += 1;
        }
    }
    Ok(n)
}

pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| invoke(name, &arg));
    }
}

fn restart_notice(text: String) {
    agent_runner::notice(json!({"text": text, "kind": "success"}));
}

pub fn invoke(name: &str, arg: &Value) {
    let a: Json = serde_json::from_str(&arg.to_json()).unwrap_or(Json::Null);
    let id = a.as_str().unwrap_or_default();
    match name {
        // Its popup in a peek over the page, else its options page in a tab.
        "extension_open" => {
            let Some((e, enabled)) = find(id) else { return };
            if !enabled {
                return restart_notice(format!("{} is off: turn it on in Manage, then restart Kite", e.name));
            }
            if let Some(popup) = e.popup {
                // Extensions live in the default profile only.
                crate::tabs::with(|t| t.open_peek_in(&format!("chrome-extension://{}/{popup}", e.id), crate::profiles::DEFAULT));
            } else if let Some(options) = e.options {
                crate::tabs::with(|t| t.open(crate::tabs::next_id(), &format!("chrome-extension://{}/{options}", e.id)));
            } else {
                agent_runner::notice(json!({"text": format!("{} has no popup: it works on the pages it is made for", e.name), "kind": "info"}));
            }
        }
        "extension_toggle" => {
            let Some((e, enabled)) = find(id) else { return };
            let to = if enabled { disabled_dir() } else { dir() };
            let _ = std::fs::create_dir_all(&to);
            let folder = e.path.file_name().unwrap();
            if let Err(err) = std::fs::rename(&e.path, to.join(folder)) {
                return agent_runner::notice(json!({"text": format!("Could not move {}: {err}", e.name), "kind": "error"}));
            }
            publish();
            restart_notice(format!("{} is {} after Kite restarts", e.name, if enabled { "off" } else { "on" }));
        }
        "extension_remove" => {
            let Some((e, _)) = find(id) else { return };
            if let Err(err) = std::fs::remove_dir_all(&e.path) {
                return agent_runner::notice(json!({"text": format!("Could not remove {}: {err}", e.name), "kind": "error"}));
            }
            publish();
            restart_notice(format!("Removed {}. It unloads when Kite restarts", e.name));
        }
        "extensions_import" => {
            let from = a["from"].as_str().unwrap_or_default().to_string();
            let Some((_, browser, _)) = crate::library::BROWSERS.iter().find(|b| b.0 == from) else { return };
            let browser = browser.to_string();
            let profiles = crate::library::profiles(&from);
            std::thread::spawn(move || {
                let disabled = disabled_dir();
                let result = import_from(&profiles, &dir(), |id| disabled.join(id).exists());
                main_thread::run(move || {
                    publish();
                    match result {
                        Ok(0) => agent_runner::notice(json!({"text": format!("No new extensions in {browser}"), "kind": "info"})),
                        Ok(n) => restart_notice(format!("Imported {n} extensions from {browser}. Restart Kite to load them")),
                        Err(e) => agent_runner::notice(json!({"text": format!("Import from {browser} failed: {e:#}"), "kind": "error"})),
                    }
                });
            });
        }
        "extensions_reveal" => {
            let _ = std::fs::create_dir_all(dir());
            let _ = std::process::Command::new("open").arg(dir()).spawn();
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BITWARDEN_KEY: &str = "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAmqKbvreshyXRuN2gikeR1idqR6KL0Di89JZcMyD4bjJRZVmQO7aznSGSALIHzSAUGYocUYBNDOP5QAhImxXyQ1qG8+goXs93v9GzrNJETdVuCEhqBggC4/DFabryJZDiKvZ2Jl0DM7MsWdoybZPwrj70V3aJ/nVNOMkf868scNTMliwitCqqjT5baTANsG0DkZWQExD4lSXzSZHH9MEO8q0iZ7RRlNuGRBAkZgNV8FwZRsPKm/rwQ9dy3VpgLcmLp5GiMt+kAEncqKAkuRYnhVXXBsKqIyYTMjHSLkLnpfFySyOPLBdS617i/PGNiP/MT6Xy6z//v5NozUgaAZ4gJQIDAQAB";

    #[test]
    fn ids_as_chrome_makes_them() {
        assert_eq!(extension_id(Some(BITWARDEN_KEY), Path::new("/x")), "nngceckbapebfimnlniiiahkandclblb");
        let a = extension_id(None, Path::new("/a"));
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| ('a'..='p').contains(&c)));
        assert_ne!(a, extension_id(None, Path::new("/b")), "by path without a key");
    }

    #[test]
    fn reads_manifests_and_imports() {
        let root = std::env::temp_dir().join(format!("kite-ext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let version = root.join("Chrome/Default/Extensions/nngceckbapebfimnlniiiahkandclblb/1.0_0");
        std::fs::create_dir_all(version.join("_metadata")).unwrap();
        std::fs::create_dir_all(version.join("_locales/en")).unwrap();
        std::fs::write(version.join("_metadata/verified_contents.json"), "{}").unwrap();
        std::fs::write(version.join("_locales/en/messages.json"), r#"{"extName": {"message": "Bitwarden"}}"#).unwrap();
        let manifest = json!({
            "manifest_version": 3, "name": "__MSG_EXTNAME__", "version": "1.0", "default_locale": "en", "key": BITWARDEN_KEY,
            "icons": {"16": "i16.png", "128": "i128.png", "48": "i48.png"},
            "action": {"default_popup": "/popup/index.html"}, "options_ui": {"page": "options.html"}
        });
        std::fs::write(version.join("manifest.json"), manifest.to_string()).unwrap();
        // A Manifest V2 extension stays behind: Chromium no longer runs them.
        let v2 = root.join("Chrome/Default/Extensions/cjpalhdlnbpafiamejdnhcphjbkeiagm/1.0_0");
        std::fs::create_dir_all(&v2).unwrap();
        std::fs::write(v2.join("manifest.json"), r#"{"manifest_version": 2, "name": "uBlock Origin", "version": "1.0"}"#).unwrap();
        let into = root.join("Kite");
        let profiles = [root.join("Chrome/Default")];
        assert_eq!(import_from(&profiles, &into, |_| false).unwrap(), 1);
        assert_eq!(import_from(&profiles, &into, |_| false).unwrap(), 0, "already there");
        let copied = into.join("nngceckbapebfimnlniiiahkandclblb");
        assert!(!copied.join("_metadata").exists(), "Chrome's signatures stay behind");
        let e = read(&copied).unwrap();
        assert_eq!(e.id, "nngceckbapebfimnlniiiahkandclblb");
        assert_eq!(e.name, "Bitwarden");
        assert_eq!(e.icon.as_deref(), Some("i128.png"));
        assert_eq!(e.popup.as_deref(), Some("popup/index.html"));
        assert_eq!(e.options.as_deref(), Some("options.html"));
        assert_eq!(list_in(&into).len(), 1);
        let mut versions = vec![PathBuf::from("10.0_0"), PathBuf::from("9.1_0")];
        versions.sort_by_key(|v| version_key(v));
        assert_eq!(versions.last().unwrap(), Path::new("10.0_0"), "versions compare as numbers");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
