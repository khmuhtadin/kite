//! Chrome extensions, per Kite profile (ui/host/contract.luau "Extensions", INTERFACES.md "Extensions").
//!
//! CEF 158 has no extension API of its own (`LoadExtension` and `CefExtension` went with the Alloy runtime). Kite
//! runs Chrome's runtime, which carries Chrome's whole extension system, so extensions load the way Chromium loads
//! unpacked ones: `--load-extension=<dir>,<dir>` at launch (engine.rs). Chromium reads that switch once, and loads
//! those extensions into every profile on disk (each Kite profile is one: profiles.rs). Which ones run in which
//! profile is Kite's: `extensions.json` lists each profile's, and Kite's own small extension (`KiteExtension/`,
//! loaded with the others) turns the others on and off in its profile with `chrome.management`, reading the list
//! from a cookie Kite sets in that profile (`apply`). So turning one on or off in a profile is immediate; a new
//! extension runs after the next launch.
//!
//! Each extension is an unpacked folder `Extensions/<id>/` under Kite's data folder, shared by the profiles that
//! have it. Registering copies another Chromium browser's installed one (`<profile>/Extensions/<id>/<version>/`,
//! already unpacked; Chrome's `_metadata` signatures are left out, since an unpacked extension may not have them).
use crate::{agent_runner, main_thread, profiles::DEFAULT};
use cef::*;
use serde_json::{json, Value as Json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
use zgx_script::{ScriptHost, Value};

pub const ACTIONS: &[&str] = &["extension_open", "extension_toggle", "extension_remove", "extensions_import", "extensions_reveal", "extension_options"];

pub fn dir() -> PathBuf {
    crate::data_dir().join("Extensions")
}

/// Kite's own extension: in each profile, turns on the extensions of that profile's "on" cookie and turns off the
/// other unpacked ones. Its `key` fixes its id.
const SWITCH_DIR: &str = "KiteExtension";
const SWITCH_URL: &str = "https://kite-extensions.invalid/";
/// Its id, from its `key` (in BRIDGE_JS too).
#[cfg(test)]
const SWITCH_ID: &str = "gddehpaoaoiijmbgbohbddgekdfaobgd";
/// A new `key` (so a new id, here and in BRIDGE_JS) whenever SWITCH_JS changes: Chromium keeps running the worker it
/// registered for an id, even after the extension changed on disk.
const SWITCH_MANIFEST: &str = r#"{
  "manifest_version": 3,
  "name": "Kite",
  "version": "3",
  "key": "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAszJpuHwwQqh7XG0DrBNojoiSxZr5MernupJL2TRBw66VItNTI81QSHkdSPhoow7093oF0PVrpd6u1q5gei4ehS7QFYPtgmvFfgCAL5xbbeAcru4IEu/fCcOCXP+f1eCA5Gd/k1ylEA/Wd6aFkp0yb6tO62S9beqbPSnMNwzwFhAHQFawMZklJiz6V+tWjJEItnSGzk1hXoJHI4HLRNgAmz07Hyj8czXIIfdt21VbxJRSmnSuqENBtSR0UMnuFd7OX22wMSWu4Ga09f+PrwjUwZPfIURPO+l8mEw3t3I60OOHDDw7NMKF83bxZCUTxj6MBSkouo812wPhVWdYmDsZ3wIDAQAB",
  "permissions": ["management", "cookies", "storage"],
  "host_permissions": ["https://kite-extensions.invalid/*", "http://127.0.0.1/*"],
  "background": {"service_worker": "switch.js"},
  "content_scripts": [{"matches": ["<all_urls>"], "js": ["seen.js"], "run_at": "document_start"}]
}"#;
/// In every page (Kite's extension's content script): tell it the page shows, or stopped showing.
const SEEN_JS: &str = r#"(() => {
  const tell = () => chrome.runtime.sendMessage({ kite: "seen", visible: document.visibilityState === "visible" }).catch(() => {});
  tell();
  document.addEventListener("visibilitychange", tell);
})();
"#;
const SWITCH_JS: &str = r#"// Kite (extensions.rs): this profile's extensions are the ones its "on" cookie lists, by id.

const URL = "https://kite-extensions.invalid/";
async function ids(name) {
  const cookie = await chrome.cookies.get({ url: URL, name });
  return new Set(cookie && cookie.value ? cookie.value.split(".") : []);
}
async function apply() {
  const on = await ids("on");
  // Kite changed these extensions' worker files at launch: Chromium runs the worker it registered until the extension
  // restarts. Once per launch (session storage).
  const restart = await ids("restart");
  const restarted = (await chrome.storage.session.get("restarted")).restarted || [];
  for (const e of await chrome.management.getAll()) {
    if (e.id === chrome.runtime.id || e.installType !== "development") continue;
    if (e.enabled !== on.has(e.id)) {
      await chrome.management.setEnabled(e.id, on.has(e.id));
    } else if (e.enabled && restart.has(e.id) && !restarted.includes(e.id)) {
      restarted.push(e.id);
      await chrome.storage.session.set({ restarted });
      await chrome.management.setEnabled(e.id, false);
      await chrome.management.setEnabled(e.id, true);
    }
  }
}
chrome.cookies.onChanged.addListener((change) => { if (change.cookie.domain === "kite-extensions.invalid") apply(); });

// Chromium sees no browser window in Kite, so `chrome.tabs.query` finds no tab. Every page tells this extension
// when it shows (seen.js), with the tab id Chromium gave it; extension_bridge.rs asks for them.
async function seen() {
  return (await chrome.storage.session.get("seen")).seen || { active: null, tabs: [] };
}
chrome.runtime.onMessage.addListener((m, sender) => {
  if (!m || m.kite !== "seen" || !sender.tab) return;
  seen().then((s) => {
    const id = sender.tab.id;
    s.tabs = s.tabs.filter((t) => t !== id).concat(id).slice(-200);
    if (m.visible) s.active = id;
    chrome.storage.session.set({ seen: s });
  });
});
// The other extensions' workers (extension_bridge.rs BRIDGE_JS) ask for the pages seen, and ask Kite for what only it
// can do: open a tab, take a picture of the page. Kite's server for those is in the "bridge" cookie: port:token.
async function bridge(m) {
  const cookie = await chrome.cookies.get({ url: URL, name: "bridge" });
  const [port, token] = cookie.value.split(":");
  const r = await fetch(`http://127.0.0.1:${port}/`, { method: "POST", headers: { Authorization: token }, body: JSON.stringify(m) });
  return r.json();
}
chrome.runtime.onMessageExternal.addListener((m, sender, reply) => {
  if (m && m.kite === "tabs") seen().then(reply);
  else if (m && m.kite === "bridge") bridge(m.m).then(reply, () => reply(null));
  else return;
  return true;
});
chrome.runtime.onStartup.addListener(apply);
chrome.runtime.onInstalled.addListener(apply);
"#;

/// `extensions.json`: profile id → {extension id → on}.
type Registry = BTreeMap<String, BTreeMap<String, bool>>;

/// Read, changed and written whole under this lock (imports register from their own thread).
static REGISTRY: Mutex<()> = Mutex::new(());

/// The ids `--load-extension` loaded at launch: the others run after a restart.
static LOADED: OnceLock<Vec<String>> = OnceLock::new();

/// Per-profile disable happens AFTER process-wide loading. Unknown also fails closed.
pub fn clean_launch() -> bool {
    LOADED.get().is_some_and(|list| list.is_empty())
}

/// The ids whose worker files `wrap_worker` changed at launch.
static REWRAPPED: OnceLock<Vec<String>> = OnceLock::new();

fn registry_path() -> PathBuf {
    crate::data_dir().join("extensions.json")
}

fn load_registry() -> Registry {
    std::fs::read(registry_path()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn save_registry(r: &Registry) {
    let tmp = registry_path().with_extension("json.tmp");
    let saved = std::fs::write(&tmp, serde_json::to_string_pretty(r).unwrap()).and_then(|_| std::fs::rename(&tmp, registry_path()));
    if let Err(e) = saved {
        eprintln!("kite: extensions.json: {e}");
    }
}

/// Change the registry. `id`'s folder goes when no profile has it any more (it unloads at the next launch).
fn edit_registry(id: Option<&str>, f: impl FnOnce(&mut Registry)) {
    let _lock = REGISTRY.lock().unwrap();
    let mut r = load_registry();
    f(&mut r);
    save_registry(&r);
    let Some(id) = id else { return };
    if !r.values().any(|exts| exts.contains_key(id)) {
        if let Some(e) = list_in(&dir()).into_iter().find(|e| e.id == id) {
            let _ = std::fs::remove_dir_all(&e.path);
        }
    }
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

/// The `--load-extension` value: Kite's switch extension and every extension some profile has. Chromium writes
/// `_metadata` into a loaded extension, and an unpacked folder with it (or a Manifest V2 one) fails with a modal
/// alert that stops the launch: the folder goes, V2 extensions are left out.
pub fn load_switch() -> String {
    let switch = crate::data_dir().join(SWITCH_DIR);
    let _ = std::fs::create_dir_all(&switch);
    let _ = std::fs::write(switch.join("manifest.json"), SWITCH_MANIFEST);
    let _ = std::fs::write(switch.join("switch.js"), SWITCH_JS);
    let _ = std::fs::write(switch.join("seen.js"), SEEN_JS);
    adopt_orphans();
    let r = load_registry();
    let list: Vec<Extension> =
        list_in(&dir()).into_iter().filter(|e| e.manifest_version >= 3 && r.values().any(|exts| exts.contains_key(&e.id))).collect();
    let mut dirs = vec![switch.to_string_lossy().into_owned()];
    let mut rewrapped = Vec::new();
    for e in &list {
        let _ = std::fs::remove_dir_all(e.path.join("_metadata"));
        if wrap_worker(&e.path) {
            rewrapped.push(e.id.clone());
        }
        dirs.push(e.path.to_string_lossy().into_owned());
    }
    let _ = LOADED.set(list.into_iter().map(|e| e.id).collect());
    let _ = REWRAPPED.set(rewrapped);
    dirs.join(",")
}

/// The service worker an extension's manifest names (kept there as `kite_service_worker`) gets BRIDGE_JS first: the
/// manifest names `kite-worker.js` instead, which runs `kite-bridge.js` and then it.
/// True when its files changed: Chromium runs the worker it registered until the extension restarts (SWITCH_JS).
fn wrap_worker(dir: &Path) -> bool {
    let path = dir.join("manifest.json");
    let Some(mut manifest) = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str::<Json>(&s).ok()) else { return false };
    let background = &mut manifest["background"];
    let Some(named) = background["service_worker"].as_str().map(str::to_string) else { return false };
    if named != "kite-worker.js" {
        background["kite_service_worker"] = json!(named);
        background["service_worker"] = json!("kite-worker.js");
        let _ = std::fs::write(&path, serde_json::to_string_pretty(&manifest).unwrap_or_default());
    }
    let Some(own) = manifest["background"]["kite_service_worker"].as_str() else { return false };
    let own = own.trim_start_matches('/');
    let wrapper = if manifest["background"]["type"] == "module" {
        format!("import \"./kite-bridge.js\";\nimport {};\n", json!(format!("./{own}")))
    } else {
        format!("importScripts(\"kite-bridge.js\", {});\n", json!(own))
    };
    let bridge = format!("{}\n", crate::extension_bridge::BRIDGE_JS);
    let mut changed = false;
    for (file, text) in [("kite-bridge.js", bridge), ("kite-worker.js", wrapper)] {
        if std::fs::read_to_string(dir.join(file)).ok().as_deref() != Some(text.as_str()) {
            let _ = std::fs::write(dir.join(file), text);
            changed = true;
        }
    }
    changed
}

/// Extensions in `Extensions/` that no profile has (put there before extensions were per profile) go to "default", on.
fn adopt_orphans() {
    edit_registry(None, |r| {
        let orphans: Vec<String> = list_in(&dir()).into_iter().map(|e| e.id).filter(|id| !r.values().any(|exts| exts.contains_key(id))).collect();
        for id in orphans {
            r.entry(DEFAULT.to_string()).or_default().insert(id, true);
        }
    });
}

fn loaded(id: &str) -> bool {
    LOADED.get().is_some_and(|l| l.iter().any(|x| x == id))
}

/// Only the enabled popup of an extension declaring Chrome's tab-capture permission can receive a grant.
pub fn capture_allowed(profile: &str, id: &str) -> bool {
    let Some(e) = list(profile).into_iter().find(|e| e.extension.id == id && e.loaded && e.enabled) else { return false };
    let Ok(bytes) = std::fs::read(e.extension.path.join("manifest.json")) else { return false };
    let Ok(m) = serde_json::from_slice::<Json>(&bytes) else { return false };
    m["permissions"].as_array().is_some_and(|p| p.iter().any(|v| v == "activeTab"))
        || m["host_permissions"].as_array().is_some_and(|p| p.iter().any(|v| v == "<all_urls>"))
}

/// Main thread, once `profile`'s request context is up and after each change: tell Kite's switch extension in
/// that profile which extensions are on there.
/// Invalidate any legacy bridge cookie from an older worker. No localhost capture server is started.
pub fn apply(profile: &str) {
    let on: Vec<String> = load_registry().get(profile).into_iter().flatten().filter(|(_, on)| **on).map(|(id, _)| id.clone()).collect();
    let Some(manager) = crate::profiles::cookie_manager(profile) else { return };
    let restart = REWRAPPED.get().map(|ids| ids.join(".")).unwrap_or_default();
    for (name, value) in [("on", on.join(".")), ("bridge", String::new()), ("restart", restart)] {
        let cookie = Cookie {
            name: CefString::from(name),
            value: CefString::from(value.as_str()),
            path: CefString::from("/"),
            secure: 1,
            ..Default::default()
        };
        if manager.set_cookie(Some(&CefString::from(SWITCH_URL)), Some(&cookie), None) != 1 {
            eprintln!("kite: extensions: could not set the {name} cookie in {profile}");
        }
    }
}

/// An extension as a profile has it.
#[derive(Debug, PartialEq)]
pub struct Listed {
    pub extension: Extension,
    pub enabled: bool,
    /// Loaded at this launch; else it runs after a restart.
    pub loaded: bool,
}

/// `profile_id`'s extensions, by name (any thread).
pub fn list(profile_id: &str) -> Vec<Listed> {
    let mine = load_registry().remove(profile_id).unwrap_or_default();
    list_in(&dir())
        .into_iter()
        .filter_map(|e| {
            let enabled = *mine.get(&e.id)?;
            let loaded = loaded(&e.id);
            Some(Listed { extension: e, enabled, loaded })
        })
        .collect()
}

/// How many extensions on in some profile wait for a restart (any thread).
pub fn pending() -> usize {
    let r = load_registry();
    list_in(&dir()).iter().filter(|e| !loaded(&e.id) && r.values().any(|exts| exts.get(&e.id) == Some(&true))).count()
}

/// Turn an extension on or off in a profile (main thread): at once when it is loaded.
pub fn set_enabled(profile_id: &str, id: &str, on: bool) {
    if !on {
        crate::extension_bridge::revoke_profile(profile_id);
    }
    edit_registry(None, |r| {
        if let Some(e) = r.get_mut(profile_id).and_then(|exts| exts.get_mut(id)) {
            *e = on;
        }
    });
    apply(profile_id);
    publish();
}

/// Take an extension out of a profile (main thread); its folder goes when no profile has it.
pub fn unregister(profile_id: &str, id: &str) {
    crate::extension_bridge::revoke_profile(profile_id);
    edit_registry(Some(id), |r| {
        if let Some(exts) = r.get_mut(profile_id) {
            exts.remove(id);
        }
    });
    apply(profile_id);
    publish();
}

/// A deleted profile's extensions (main thread).
pub fn forget_profile(profile_id: &str) {
    crate::extension_bridge::revoke_profile(profile_id);
    let ids: Vec<String> = load_registry().remove(profile_id).unwrap_or_default().into_keys().collect();
    edit_registry(None, |r| {
        r.remove(profile_id);
    });
    for id in ids {
        edit_registry(Some(&id), |_| {});
    }
    publish();
}

/// `kite.extensions` (every extension some profile has), icons registered as `host:ext_<id>`, and
/// `kite.extensions_restart` (main thread).
pub fn publish() {
    let r = load_registry();
    let mut out = Vec::new();
    for e in list_in(&dir()) {
        let profiles: BTreeMap<&String, bool> = r.iter().filter_map(|(p, exts)| Some((p, *exts.get(&e.id)?))).collect();
        if profiles.is_empty() {
            continue;
        }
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
            "enabled": profiles.get(&DEFAULT.to_string()) == Some(&true),
            "profiles": profiles,
            "loaded": loaded(&e.id),
        }));
    }
    agent_runner::set_shared("kite.extensions", Json::Array(out));
    agent_runner::set_shared("kite.extensions_restart", json!(pending()));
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

/// An unpacked extension's folder: `dir` itself when it has a manifest, else its newest version folder (as in
/// Chrome's `Extensions/<id>/<version>/`).
fn unpacked(dir: &Path) -> Option<PathBuf> {
    if dir.join("manifest.json").exists() {
        return Some(dir.to_path_buf());
    }
    let mut versions: Vec<PathBuf> =
        std::fs::read_dir(dir).into_iter().flatten().flatten().map(|v| v.path()).filter(|v| v.join("manifest.json").exists()).collect();
    versions.sort_by_key(|v| version_key(v));
    versions.pop()
}

/// A Chromium browser's installed extensions (`<profile>/Extensions/<id>/`), for `register_for_profile`.
pub fn installed(profiles: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = profiles
        .iter()
        .flat_map(|p| std::fs::read_dir(p.join("Extensions")).into_iter().flatten().flatten())
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    dirs
}

/// Copy each unpacked extension of `ext_dirs` into `into/<id>/` (one there already is kept), Manifest V3 only.
/// Returns their ids as loaded from the copies.
fn copy_in(ext_dirs: &[PathBuf], into: &Path) -> anyhow::Result<Vec<String>> {
    let mut ids = Vec::new();
    for source in ext_dirs.iter().filter_map(|d| unpacked(d)) {
        let Some(e) = read(&source).filter(|e| e.manifest_version >= 3) else { continue };
        let to = into.join(&e.id);
        if !to.exists() {
            // A copy that fails halfway goes: it would load broken at every launch.
            if let Err(err) = copy_dir(&source, &to) {
                let _ = std::fs::remove_dir_all(&to);
                return Err(err.into());
            }
        }
        // Without a `key`, the id comes from the folder's path: the copy's.
        if let Some(copy) = read(&to) {
            ids.push(copy.id);
        }
    }
    Ok(ids)
}

/// Give `profile_id` these extensions, on (any thread). Each of `ext_dirs` is an unpacked extension, or a folder
/// of its versions (Chrome's `Extensions/<id>/`, the newest is taken). They are copied into `Extensions/<id>/` once
/// (one already there is shared); Manifest V2 ones are skipped (Chromium no longer runs them). Returns the ids
/// now in the profile. One not loaded at this launch runs after a restart (`pending`).
pub fn register_for_profile(profile_id: &str, ext_dirs: &[PathBuf]) -> anyhow::Result<Vec<String>> {
    let profile = profile_id.to_string();
    // Copied under the lock: an `unregister` meanwhile could take a shared folder away.
    let ids = {
        let _lock = REGISTRY.lock().unwrap();
        let ids = copy_in(ext_dirs, &dir())?;
        let mut r = load_registry();
        let exts = r.entry(profile.clone()).or_default();
        for id in &ids {
            exts.insert(id.clone(), true);
        }
        save_registry(&r);
        ids
    };
    main_thread::run(move || {
        apply(&profile);
        publish();
    });
    Ok(ids)
}

pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| invoke(name, &arg));
    }
}

/// The profile of the active tab (main thread).
fn active_profile() -> String {
    crate::tabs::with(|t| t.active_id()).flatten().map(crate::profiles::of_tab).unwrap_or_else(|| DEFAULT.to_string())
}

pub fn invoke(name: &str, arg: &Value) {
    let a: Json = serde_json::from_str(&arg.to_json()).unwrap_or(Json::Null);
    // An id, or {id, profile}; the profile defaults to the active tab's.
    let id = a.as_str().or(a["id"].as_str()).unwrap_or_default();
    let profile = a["profile"].as_str().map(str::to_string).unwrap_or_else(active_profile);
    let notice = |text: String, kind: &str| agent_runner::notice(json!({"text": text, "kind": kind}));
    match name {
        // Its popup in a small card over the page, sized to it (in that profile), else its options page in a tab.
        "extension_open" => {
            let Some(l) = list(&profile).into_iter().find(|l| l.extension.id == id) else {
                return notice("This extension is not in this profile".into(), "info");
            };
            let e = l.extension;
            if !l.loaded {
                return notice(format!("Restart Kite to load {}", e.name), "info");
            }
            if !l.enabled {
                return notice(format!("{} is off in this profile", e.name), "info");
            }
            if let Some(popup) = e.popup {
                if let Some(peek) = crate::tabs::with(|t| t.open_popup("about:blank", &profile, &e.name)).flatten() {
                    crate::extension_bridge::go(peek, format!("chrome-extension://{}/{popup}", e.id), true);
                }
            } else if let Some(options) = e.options {
                crate::profiles::open(&profile, &format!("chrome-extension://{}/{options}", e.id));
            } else {
                notice(format!("{} has no popup: it works on the pages it is made for", e.name), "info");
            }
        }
        // Its options page in a tab of that profile.
        "extension_options" => {
            let Some(l) = list(&profile).into_iter().find(|l| l.extension.id == id) else { return };
            match l.extension.options {
                Some(options) => crate::profiles::open(&profile, &format!("chrome-extension://{id}/{options}")),
                None => notice(format!("{} has no options page", l.extension.name), "info"),
            }
        }
        "extension_toggle" => {
            let Some(l) = list(&profile).into_iter().find(|l| l.extension.id == id) else { return };
            set_enabled(&profile, id, !l.enabled);
        }
        "extension_remove" => {
            let Some(l) = list(&profile).into_iter().find(|l| l.extension.id == id) else { return };
            unregister(&profile, id);
            notice(format!("Removed {} from this profile", l.extension.name), "success");
        }
        // Into the active tab's profile.
        "extensions_import" => {
            let from = a["from"].as_str().unwrap_or_default().to_string();
            let Some((_, browser, _)) = crate::library::BROWSERS.iter().find(|b| b.0 == from) else { return };
            let browser = browser.to_string();
            let dirs = installed(&crate::library::profiles(&from));
            std::thread::spawn(move || {
                let result = register_for_profile(&profile, &dirs);
                main_thread::run(move || match result {
                    Ok(ids) if ids.is_empty() => notice(format!("No extensions in {browser}"), "info"),
                    Ok(ids) => match pending() {
                        0 => notice(format!("{} extensions from {browser} are on", ids.len()), "success"),
                        n => notice(format!("Restart Kite to enable {n} extensions"), "success"),
                    },
                    Err(e) => notice(format!("Import from {browser} failed: {e:#}"), "error"),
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
    fn switch_extension_has_a_fixed_id() {
        let manifest: Json = serde_json::from_str(SWITCH_MANIFEST).unwrap();
        assert_eq!(extension_id(manifest["key"].as_str(), Path::new("/x")), SWITCH_ID);
        assert!(crate::extension_bridge::BRIDGE_JS.contains(SWITCH_ID));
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
        let dirs = installed(&[root.join("Chrome/Default")]);
        assert_eq!(dirs.len(), 2);
        let bitwarden = vec!["nngceckbapebfimnlniiiahkandclblb".to_string()];
        assert_eq!(copy_in(&dirs, &into).unwrap(), bitwarden, "V2 is left out");
        assert_eq!(copy_in(&dirs, &into).unwrap(), bitwarden, "already there: kept");
        assert_eq!(copy_in(&[version.clone()], &into).unwrap(), bitwarden, "a version folder itself");
        // Without a key, the id is the copy's path.
        let plain = root.join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::write(plain.join("manifest.json"), r#"{"manifest_version": 3, "name": "Plain", "version": "1"}"#).unwrap();
        let ids = copy_in(&[plain.clone()], &into).unwrap();
        assert_eq!(ids, vec![extension_id(None, &into.join(extension_id(None, &plain)))]);
        std::fs::remove_dir_all(into.join(extension_id(None, &plain))).unwrap();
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
