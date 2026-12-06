//! Import other browsers profile by profile (contract.luau "Import profiles"). `scan_import_sources` finds every
//! browser with profile data on this Mac and every profile in it, with the browser's own names, its real logo
//! (from the installed app, else the bundled one), the profile's picture and cheap counts (nothing is decrypted).
//! `import_profiles` brings each chosen profile into a Kite profile (a new one, made with the browser's picture,
//! or one that exists): bookmarks, history and passwords tagged with it, sign-in cookies into its own cookie store,
//! extensions registered for it, pinned tabs into the pinned grid, spaces into Kite spaces whose new tabs open in it,
//! and the open tabs as sleeping tabs. A browser's Keychain key is asked once per run and kept in memory for that run
//! only. Values are never logged or published: counts and errors only. Importing again adds nothing twice.
use crate::{agent_runner, cookies_import, main_thread, store_glue, tab_model::TabModel, tabs};
use kite_store::browsers::{self, Counts, Layout, Node, SourceProfile};
use serde::Deserialize;
use serde_json::{json, Value as Json};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Mutex,
    },
};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Family {
    Chromium,
    Gecko,
    Safari,
}

struct Browser {
    id: &'static str,
    name: &'static str,
    family: Family,
    /// Its data under ~/Library/Application Support (Safari: ~/Library/Safari).
    data: &'static str,
    /// Its app bundle in /Applications.
    app: &'static str,
    /// Its logo, for when the app is not installed.
    logo: &'static [u8],
}

macro_rules! logo {
    ($id:literal) => {
        include_bytes!(concat!("../../../ui/assets/browsers/", $id, ".png"))
    };
}

const BROWSERS: &[Browser] = &[
    Browser { id: "chrome", name: "Chrome", family: Family::Chromium, data: "Google/Chrome", app: "Google Chrome.app", logo: logo!("chrome") },
    Browser { id: "arc", name: "Arc", family: Family::Chromium, data: "Arc/User Data", app: "Arc.app", logo: logo!("arc") },
    Browser { id: "dia", name: "Dia", family: Family::Chromium, data: "Dia/User Data", app: "Dia.app", logo: logo!("dia") },
    Browser { id: "brave", name: "Brave", family: Family::Chromium, data: "BraveSoftware/Brave-Browser", app: "Brave Browser.app", logo: logo!("brave") },
    Browser { id: "edge", name: "Edge", family: Family::Chromium, data: "Microsoft Edge", app: "Microsoft Edge.app", logo: logo!("edge") },
    Browser { id: "comet", name: "Comet", family: Family::Chromium, data: "Comet", app: "Comet.app", logo: logo!("comet") },
    Browser { id: "helium", name: "Helium", family: Family::Chromium, data: "net.imput.helium", app: "Helium.app", logo: logo!("helium") },
    Browser { id: "vivaldi", name: "Vivaldi", family: Family::Chromium, data: "Vivaldi", app: "Vivaldi.app", logo: logo!("vivaldi") },
    Browser { id: "opera", name: "Opera", family: Family::Chromium, data: "com.operasoftware.Opera", app: "Opera.app", logo: logo!("opera") },
    Browser { id: "aside", name: "Aside", family: Family::Chromium, data: "Aside", app: "Aside.app", logo: logo!("aside") },
    Browser { id: "ask", name: "Ask", family: Family::Chromium, data: "AskBrowser", app: "Ask.app", logo: logo!("ask") },
    Browser { id: "firefox", name: "Firefox", family: Family::Gecko, data: "Firefox", app: "Firefox.app", logo: logo!("firefox") },
    Browser { id: "zen", name: "Zen", family: Family::Gecko, data: "zen", app: "Zen.app", logo: logo!("zen") },
    Browser { id: "safari", name: "Safari", family: Family::Safari, data: "", app: "Safari.app", logo: logo!("safari") },
];

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap())
}

fn browser(id: &str) -> Option<&'static Browser> {
    BROWSERS.iter().find(|b| b.id == id)
}

impl Browser {
    fn root(&self) -> PathBuf {
        match self.family {
            Family::Safari => home().join("Library/Safari"),
            _ => home().join("Library/Application Support").join(self.data),
        }
    }

    fn installed(&self) -> Option<PathBuf> {
        [PathBuf::from("/Applications").join(self.app), home().join("Applications").join(self.app)].into_iter().find(|p| p.exists())
    }

    /// The app's own icon (its .icns) when installed, else the bundled logo.
    fn icon_png(&self) -> Vec<u8> {
        let from_app = self.installed().and_then(|app| browsers::app_icon_file(&app)).and_then(|f| std::fs::read(f).ok()).and_then(|b| browsers::icns_png(&b));
        from_app.unwrap_or_else(|| self.logo.to_vec())
    }
}

/// A profile found, with what it holds.
struct Found {
    profile: SourceProfile,
    layout: Layout,
    counts: Counts,
    needs: Option<&'static str>,
}

/// The folder is there but macOS keeps it from Kite (Full Disk Access).
fn locked(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
}

/// Every profile of a browser on this Mac; empty when it has none. A folder Kite may not read is one profile that
/// needs Full Disk Access.
fn profiles_of(b: &Browser) -> Vec<Found> {
    let root = b.root();
    if !root.exists() {
        return Vec::new();
    }
    let blocked = |id: &str| Found {
        profile: SourceProfile { id: id.into(), name: b.name.into(), email: None, avatar: None, color: None, dir: root.clone() },
        layout: Layout::default(),
        counts: Counts::default(),
        needs: Some("full_disk_access"),
    };
    match b.family {
        Family::Chromium => {
            if locked(&root) {
                return vec![blocked("Default")];
            }
            let arc = (b.id == "arc").then(|| std::fs::read_to_string(root.parent().unwrap().join("StorableSidebar.json")).unwrap_or_default());
            let mut arc = arc.map(|text| browsers::arc_layouts(&text)).unwrap_or_default();
            browsers::chromium_profiles(&root)
                .into_iter()
                .map(|profile| {
                    let layout = match b.id {
                        "arc" => arc.remove(&profile.id).unwrap_or_default(),
                        "ask" if profile.id == "Default" => browsers::ask_layout(&std::fs::read_to_string(root.join("app.json")).unwrap_or_default()),
                        _ => browsers::chromium_session(&profile.dir),
                    };
                    let mut counts = browsers::chromium_counts(&profile.dir, &layout);
                    counts.bookmarks = chromium_bookmarks(b, &profile).len();
                    let needs = (counts.passwords + counts.cookies > 0).then_some("keychain");
                    Found { profile, layout, counts, needs }
                })
                .collect()
        }
        Family::Gecko => browsers::gecko_profiles(&root)
            .into_iter()
            .map(|profile| Found { counts: browsers::gecko_counts(&profile.dir), profile, layout: Layout::default(), needs: None })
            .collect(),
        Family::Safari => {
            let history = root.join("History.db");
            if std::fs::File::open(&history).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied) {
                return vec![blocked("default")];
            }
            let counts = Counts {
                history: browsers::count_rows(&history, "SELECT COUNT(*) FROM history_items"),
                bookmarks: safari_bookmarks(&root).len(),
                ..Counts::default()
            };
            let profile = SourceProfile { id: "default".into(), name: "Safari".into(), email: None, avatar: None, color: None, dir: root };
            vec![Found { profile, layout: Layout::default(), counts, needs: None }]
        }
    }
}

fn safari_bookmarks(root: &Path) -> Vec<(String, String, String)> {
    let out = std::process::Command::new("/usr/bin/plutil").args(["-convert", "xml1", "-o", "-"]).arg(root.join("Bookmarks.plist")).output();
    match out {
        Ok(o) if o.status.success() => kite_store::import_more::safari_bookmarks(&String::from_utf8_lossy(&o.stdout)),
        _ => Vec::new(),
    }
}

fn counts_json(c: &Counts) -> Json {
    json!({"bookmarks": c.bookmarks, "history": c.history, "passwords": c.passwords, "cookies": c.cookies, "extensions": c.extensions,
           "pinned": c.pinned, "spaces": c.spaces, "open_tabs": c.open_tabs})
}

/// A host image name from free text ("Profile 3" → "Profile-3").
fn slug(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// Browser icons, written once (`ImportIcons/browser-<id>.png`).
fn icon_cache(b: &Browser) -> Vec<u8> {
    let file = crate::data_dir().join("ImportIcons").join(format!("browser-{}.png", b.id));
    if let Ok(png) = std::fs::read(&file) {
        return png;
    }
    let png = b.icon_png();
    let _ = std::fs::create_dir_all(file.parent().unwrap());
    let _ = std::fs::write(&file, &png);
    png
}

/// `kite.import_sources` (a worker thread reads; the main thread registers the images and publishes).
fn scan() {
    std::thread::spawn(|| {
        let mut images: Vec<(String, Vec<u8>)> = Vec::new();
        let mut list = Vec::new();
        for b in BROWSERS {
            let found = profiles_of(b);
            if found.is_empty() {
                continue;
            }
            images.push((format!("browser-{}", b.id), icon_cache(b)));
            let profiles: Vec<Json> = found
                .iter()
                .map(|f| {
                    let avatar = f.profile.avatar.as_ref().and_then(|p| std::fs::read(p).ok()).map(|png| {
                        let key = format!("avatar-{}-{}", b.id, slug(&f.profile.id));
                        images.push((key.clone(), png));
                        format!("host:{key}")
                    });
                    json!({"id": f.profile.id, "name": f.profile.name, "email": f.profile.email, "avatar": avatar,
                           "counts": counts_json(&f.counts), "needs": f.needs})
                })
                .collect();
            list.push(json!({"browser": b.id, "name": b.name, "icon": format!("host:browser-{}", b.id), "profiles": profiles}));
        }
        main_thread::run(move || {
            for (name, png) in images {
                crate::sidebar::register_png(&name, &png);
            }
            agent_runner::set_shared("kite.import_sources", Json::Array(list));
        });
    });
}

// ---------------------------------------------------------------- import

#[derive(Deserialize, Default, Clone, Copy, Debug)]
#[serde(default)]
pub(crate) struct Kinds {
    bookmarks: bool,
    history: bool,
    passwords: bool,
    cookies: bool,
    extensions: bool,
    pins: bool,
    spaces: bool,
    open_tabs: bool,
}

#[derive(Deserialize, Debug)]
struct Item {
    browser: String,
    profile: String,
    target: String,
    name: Option<String>,
    kinds: Kinds,
}

static RUNNING: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
static PROGRESS: Mutex<Json> = Mutex::new(Json::Null);

fn publish_progress(change: impl FnOnce(&mut Json)) {
    let mut p = PROGRESS.lock().unwrap();
    if p.is_null() {
        *p = json!({"running": false, "current": null, "results": []});
    }
    change(&mut p);
    let value = p.clone();
    main_thread::run(move || agent_runner::set_shared("kite.import_progress", value));
}

/// Run `f` on the main thread and wait for its answer (a worker thread).
fn on_main<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    let (tx, rx) = mpsc::channel();
    main_thread::run(move || {
        let _ = tx.send(f());
    });
    rx.recv().expect("main thread answers")
}

/// Browser id → its "Safe Storage" Keychain password, asked once per run (an error is kept too, so a refusal is not
/// asked again). Dropped when the run ends.
type Keys = HashMap<&'static str, Result<String, String>>;

fn key<'k>(keys: &'k mut Keys, b: &'static Browser) -> anyhow::Result<&'k str> {
    let entry = keys.entry(b.id).or_insert_with(|| cookies_import::keychain_password(b.id, b.name).map_err(|e| format!("{e:#}")));
    entry.as_deref().map_err(|e| anyhow::anyhow!("{e}"))
}

fn start(items: Vec<Item>) {
    if items.is_empty() || RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    CANCEL.store(false, Ordering::Release);
    publish_progress(|p| *p = json!({"running": true, "current": null, "results": []}));
    std::thread::spawn(move || {
        /// Lets imports start again even when this thread panics.
        struct Done;
        impl Drop for Done {
            fn drop(&mut self) {
                RUNNING.store(false, Ordering::Release);
            }
        }
        let _done = Done;
        let mut keys = Keys::new();
        for item in &items {
            if CANCEL.load(Ordering::Acquire) {
                break;
            }
            let result = import_item(item, &mut keys);
            publish_progress(|p| p["results"].as_array_mut().unwrap().push(result));
        }
        drop(keys);
        publish_progress(|p| {
            p["running"] = json!(false);
            p["current"] = Json::Null;
        });
        let (results, failed) = {
            let p = PROGRESS.lock().unwrap();
            let list = p["results"].as_array().cloned().unwrap_or_default();
            (list.len(), list.iter().any(|r| r["errors"].as_array().is_some_and(|e| !e.is_empty())))
        };
        let text = if CANCEL.load(Ordering::Acquire) { format!("Import stopped after {results} profiles") } else { format!("Imported {results} profiles") };
        main_thread::run(move || {
            agent_runner::notice(json!({"text": text, "kind": if failed { "warning" } else { "success" }}));
            crate::sidebar::publish_bookmarks();
        });
    });
}

/// One profile into its Kite profile. Returns its `results` entry.
fn import_item(item: &Item, keys: &mut Keys) -> Json {
    let mut result = json!({"browser": item.browser, "profile": item.profile, "kite_profile": "", "counts": counts_json(&Counts::default()), "errors": []});
    let mut errors: Vec<String> = Vec::new();
    let found = browser(&item.browser).and_then(|b| Some((b, profiles_of(b).into_iter().find(|f| f.profile.id == item.profile)?)));
    let Some((b, found)) = found else {
        result["errors"] = json!([format!("No {} profile {} on this Mac", item.browser, item.profile)]);
        return result;
    };
    if found.needs == Some("full_disk_access") {
        result["errors"] = json!([format!("macOS keeps {}'s data from Kite: turn on Kite in System Settings › Privacy & Security › Full Disk Access", b.name)]);
        return result;
    }
    let profile = match target(item, b, &found) {
        Ok(id) => id,
        Err(e) => {
            result["errors"] = json!([format!("{e:#}")]);
            return result;
        }
    };
    result["kite_profile"] = json!(profile);
    let k = item.kinds;
    let steps: Vec<&str> = [
        ("bookmarks", k.bookmarks),
        ("history", k.history),
        ("passwords", k.passwords),
        ("cookies", k.cookies),
        ("extensions", k.extensions),
        ("tabs", k.pins || k.spaces || k.open_tabs),
    ]
    .into_iter()
    .filter(|(_, on)| *on)
    .map(|(kind, _)| kind)
    .collect();
    for kind in &steps {
        if CANCEL.load(Ordering::Acquire) {
            errors.push("stopped".into());
            break;
        }
        // The contract's kind and its count: the tabs step shows as its first chosen kind.
        let (shown, total) = match *kind {
            "bookmarks" => ("bookmarks", found.counts.bookmarks),
            "history" => ("history", found.counts.history),
            "passwords" => ("passwords", found.counts.passwords),
            "cookies" => ("cookies", found.counts.cookies),
            "extensions" => ("extensions", found.counts.extensions),
            _ if k.pins => ("pins", found.counts.pinned),
            _ if k.spaces => ("spaces", found.counts.spaces),
            _ => ("open_tabs", found.counts.open_tabs),
        };
        let current = json!({"browser": b.id, "profile": item.profile, "kind": shown, "done": 0, "total": total});
        publish_progress(|p| p["current"] = current);
        let counts = &mut result["counts"];
        let outcome = match *kind {
            "bookmarks" => import_bookmarks(b, &found, &profile).map(|n| counts["bookmarks"] = json!(n)),
            "history" => import_history(b, &found, &profile).map(|n| counts["history"] = json!(n)),
            "passwords" => import_passwords(b, &found, &profile, keys).map(|n| counts["passwords"] = json!(n)),
            "cookies" => import_cookies(b, &found, &profile, keys).map(|n| counts["cookies"] = json!(n)),
            "extensions" => import_extensions(b, &found, &profile).map(|n| counts["extensions"] = json!(n)),
            _ => {
                let placed = import_tabs(&found, k, &profile);
                counts["pinned"] = json!(placed.pinned);
                counts["spaces"] = json!(placed.spaces);
                counts["open_tabs"] = json!(placed.open_tabs);
                Ok(())
            }
        };
        if let Err(e) = outcome {
            errors.push(format!("{kind}: {e:#}"));
        }
        publish_progress(|p| p["current"]["done"] = json!(total));
    }
    result["errors"] = json!(errors);
    result
}

/// The Kite profile an item goes to: `target`, or a new one ("new") with the source's name and picture; an earlier
/// import of the same source made one already: that one.
fn target(item: &Item, b: &'static Browser, found: &Found) -> anyhow::Result<String> {
    if item.target != "new" {
        anyhow::ensure!(crate::profiles::exists(&item.target), "Kite has no profile {}", item.target);
        return Ok(item.target.clone());
    }
    // Keyed by the profile's folder, so a renamed source profile is still the same one.
    let source = format!("{} · {}", b.id, found.profile.id);
    if let Some(id) = crate::profiles::by_source(&source) {
        return Ok(id);
    }
    let name = item.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| found.profile.name.clone());
    let color = found.profile.color.clone().unwrap_or_else(|| "blue".into());
    let png = found.profile.avatar.as_ref().and_then(|p| std::fs::read(p).ok()).unwrap_or_else(|| icon_cache(b));
    let (tx, rx) = mpsc::channel();
    main_thread::run(move || {
        crate::profiles::create_imported(&name, &color, &source, Some(png), move |id| {
            let _ = tx.send(id);
        })
    });
    // CEF answers once the profile's context is loaded; it never takes this long unless Kite is quitting.
    rx.recv_timeout(std::time::Duration::from_secs(60)).map_err(|_| anyhow::anyhow!("the new Kite profile did not load"))
}

fn store_err() -> anyhow::Error {
    anyhow::anyhow!("could not save them")
}

fn import_bookmarks(b: &Browser, found: &Found, profile: &str) -> anyhow::Result<usize> {
    let dir = &found.profile.dir;
    let list = match b.family {
        Family::Chromium => chromium_bookmarks(b, &found.profile),
        Family::Gecko => kite_store::import_more::firefox_bookmarks(&dir.join("places.sqlite"))?,
        Family::Safari => safari_bookmarks(dir),
    };
    store_glue::with_mut(|s| s.import_bookmarks_in(&list, profile)).ok_or_else(store_err)
}

/// A Chromium profile's Bookmarks file; Ask keeps its own in app.json.
fn chromium_bookmarks(b: &Browser, profile: &SourceProfile) -> Vec<(String, String, String)> {
    let file = profile.dir.join("Bookmarks");
    let mut list = if file.exists() { browsers::chrome_bookmarks(&file) } else { Vec::new() };
    if b.id == "ask" && profile.id == "Default" {
        list.extend(browsers::ask_bookmarks(&std::fs::read_to_string(b.root().join("app.json")).unwrap_or_default()));
    }
    list
}

fn import_history(b: &Browser, found: &Found, profile: &str) -> anyhow::Result<usize> {
    let dir = &found.profile.dir;
    match b.family {
        Family::Chromium => {
            let file = dir.join("History");
            if !file.exists() {
                return Ok(0);
            }
            store_glue::with_mut(|s| s.import_chrome_history_in(&file, profile)).ok_or_else(store_err)
        }
        Family::Gecko => {
            let visits = kite_store::import_more::firefox_visits(&dir.join("places.sqlite"))?;
            store_glue::with_mut(|s| s.import_visits_in(&visits, profile)).ok_or_else(store_err)
        }
        Family::Safari => store_glue::with_mut(|s| s.import_safari_history_in(&dir.join("History.db"), profile)).ok_or_else(store_err),
    }
}

fn import_passwords(b: &'static Browser, found: &Found, profile: &str, keys: &mut Keys) -> anyhow::Result<usize> {
    anyhow::ensure!(b.family == Family::Chromium, "{} keeps passwords with its own encryption: export them to a CSV file and import that", b.name);
    let file = found.profile.dir.join("Login Data");
    if !file.exists() {
        return Ok(0);
    }
    let password = key(keys, b)?.to_string();
    crate::vault::import_profile_logins(&file, &password, profile)
}

fn import_cookies(b: &'static Browser, found: &Found, profile: &str, keys: &mut Keys) -> anyhow::Result<usize> {
    let dir = &found.profile.dir;
    let cookies = match b.family {
        Family::Chromium => {
            let Some(file) = browsers::chromium_cookies_file(dir) else { return Ok(0) };
            let password = key(keys, b)?.to_string();
            kite_store::cookies::read_chrome_cookies(&file, &password)?
        }
        Family::Gecko => {
            let file = dir.join("cookies.sqlite");
            if !file.exists() {
                return Ok(0);
            }
            kite_store::cookies::read_firefox_cookies(&file)?
        }
        Family::Safari => anyhow::bail!("Safari's sign-ins can't be read by other apps"),
    };
    let profile = profile.to_string();
    // CEF's cookie stores live on the main thread; these go to the target profile's own one.
    on_main(move || cookies_import::CefCookies::of(&profile).map(|mut store| cookies_import::write_cookies(&cookies, &mut store)))
        .ok_or_else(|| anyhow::anyhow!("the Kite profile is gone"))
}

/// `extension_profiles.json`: Kite profile → the ids of the extensions imported for it (extensions.rs loads them
/// in that profile).
fn extension_profiles_path() -> PathBuf {
    crate::data_dir().join("extension_profiles.json")
}

/// The extensions registered for each Kite profile by imports (any thread).
pub fn extension_profiles() -> BTreeMap<String, Vec<String>> {
    std::fs::read_to_string(extension_profiles_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn register_extensions(profile: &str, ids: &[String]) -> anyhow::Result<()> {
    let mut all = extension_profiles();
    let list = all.entry(profile.to_string()).or_default();
    for id in ids {
        if !list.contains(id) {
            list.push(id.clone());
        }
    }
    let path = extension_profiles_path();
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(&all)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

fn import_extensions(b: &Browser, found: &Found, profile: &str) -> anyhow::Result<usize> {
    anyhow::ensure!(b.family == Family::Chromium, "{} add-ons don't run in Kite", b.name);
    let dir = &found.profile.dir;
    let disabled = crate::extensions::disabled_dir();
    crate::extensions::import_from(std::slice::from_ref(dir), &crate::extensions::dir(), |id| disabled.join(id).exists())?;
    // Copied now or already in Kite (MV2 ones are not: Chromium no longer runs them).
    let ids: Vec<String> = kite_store::import_more::chrome_extensions(dir)
        .into_iter()
        .map(|(id, _)| id)
        .filter(|id| crate::extensions::dir().join(id).exists() || disabled.join(id).exists())
        .collect();
    register_extensions(profile, &ids)?;
    main_thread::run(crate::extensions::publish);
    Ok(ids.len())
}

fn import_tabs(found: &Found, kinds: Kinds, profile: &str) -> Placed {
    let layout = found.layout.clone();
    let home = (found.profile.name.clone(), found.profile.color.clone().unwrap_or_else(|| "blue".into()));
    let profile = profile.to_string();
    on_main(move || {
        let placed = tabs::with(|t| {
            let existing = t.urls();
            let placed = place(&mut t.model, &existing, &layout, kinds, (&home.0, &home.1), &crate::profiles::of_space, &profile, &mut tabs::next_id);
            for (id, url, title) in &placed.tabs {
                crate::profiles::set_tab(*id, &profile);
                t.add_asleep(*id, url, title);
            }
            t.changed();
            placed
        })
        .unwrap_or_default();
        for space in &placed.new_spaces {
            crate::profiles::set_space_profile(*space, &profile);
        }
        placed
    })
}

/// What `place` added.
#[derive(Default, Debug)]
pub(crate) struct Placed {
    /// (id, url, title) of each new tab: the caller makes it, asleep, in the profile.
    pub tabs: Vec<(u64, String, String)>,
    /// Spaces made: the caller sets their profile.
    pub new_spaces: Vec<u64>,
    pub pinned: usize,
    pub spaces: usize,
    pub open_tabs: usize,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

fn tabs_of(nodes: &[Node], out: &mut Vec<(String, String)>) {
    for n in nodes {
        match n {
            Node::Tab { url, title } => out.push((url.clone(), title.clone())),
            Node::Folder { children, .. } => tabs_of(children, out),
        }
    }
}

/// Put a profile's tabs in the model: Favorites and pinned session tabs into the pinned grid (`pins`); each source
/// space into a Kite space of the same name in `profile` (`spaces`; made when there is none) with its pinned tabs
/// (`pins`) and folders, and its open tabs (`open_tabs`); open tabs not in a space, or all of them when spaces are
/// not imported, into a space named after the profile (`home`: name, colour). A URL already in the same place is
/// not added again. `space_profile`: the profile a space's new tabs open in.
pub(crate) fn place(
    model: &mut TabModel,
    existing: &[(u64, String)],
    layout: &Layout,
    kinds: Kinds,
    home: (&str, &str),
    space_profile: &dyn Fn(u64) -> String,
    profile: &str,
    next_id: &mut dyn FnMut() -> u64,
) -> Placed {
    let shown = model.space;
    let mut urls: Vec<(u64, String)> = existing.to_vec();
    let mut out = Placed::default();
    if kinds.pins {
        let mut favorites = Vec::new();
        tabs_of(&layout.favorites, &mut favorites);
        for (url, title) in favorites {
            if urls.iter().any(|(id, u)| *u == url && model.place(*id).is_some_and(|p| p.pinned)) {
                continue;
            }
            let id = next_id();
            model.add(id, now());
            model.pin(id, true);
            urls.push((id, url.clone()));
            out.tabs.push((id, url, title));
            out.pinned += 1;
        }
    }
    let mut homeless: (Vec<Node>, Vec<Node>) = (Vec::new(), if kinds.open_tabs { layout.open_tabs.clone() } else { Vec::new() });
    for s in &layout.spaces {
        let pinned = if kinds.pins { s.pinned.clone() } else { Vec::new() };
        let open = if kinds.open_tabs { s.tabs.clone() } else { Vec::new() };
        if !kinds.spaces {
            homeless.0.extend(pinned);
            homeless.1.extend(open);
            continue;
        }
        let made = out.new_spaces.len();
        let space = space_for(model, &mut out, &s.name, &s.icon, &s.color, space_profile, profile);
        out.spaces += out.new_spaces.len() - made;
        out.pinned += fill(model, &mut out.tabs, &mut urls, space, None, &pinned, next_id);
        out.open_tabs += fill(model, &mut out.tabs, &mut urls, space, None, &open, next_id);
    }
    if !homeless.0.is_empty() || !homeless.1.is_empty() {
        let space = space_for(model, &mut out, home.0, "globe", home.1, space_profile, profile);
        out.pinned += fill(model, &mut out.tabs, &mut urls, space, None, &homeless.0, next_id);
        out.open_tabs += fill(model, &mut out.tabs, &mut urls, space, None, &homeless.1, next_id);
    }
    model.space = shown;
    out
}

/// The Kite space named `name` whose tabs open in `profile`, made when there is none.
fn space_for(model: &mut TabModel, out: &mut Placed, name: &str, icon: &str, color: &str, space_profile: &dyn Fn(u64) -> String, profile: &str) -> u64 {
    let mine = |id: u64| out.new_spaces.contains(&id) || space_profile(id) == profile;
    if let Some(s) = model.spaces.iter().find(|s| s.name == name && mine(s.id)) {
        return s.id;
    }
    let id = model.new_space(name, icon, color);
    out.new_spaces.push(id);
    id
}

/// Tabs and folders into `space` (in `folder`). Returns how many tabs were added.
fn fill(
    model: &mut TabModel,
    tabs: &mut Vec<(u64, String, String)>,
    urls: &mut Vec<(u64, String)>,
    space: u64,
    folder: Option<u64>,
    nodes: &[Node],
    next_id: &mut dyn FnMut() -> u64,
) -> usize {
    let mut n = 0;
    for node in nodes {
        model.space = space;
        match node {
            Node::Tab { url, title } => {
                let here = |id: u64| model.place(id).is_some_and(|p| p.space == space && !p.pinned && p.folder == folder);
                if urls.iter().any(|(id, u)| u == url && here(*id)) {
                    continue;
                }
                let id = next_id();
                model.add(id, now());
                if folder.is_some() {
                    model.move_to_folder(id, folder);
                }
                urls.push((id, url.clone()));
                tabs.push((id, url.clone(), title.clone()));
                n += 1;
            }
            Node::Folder { name, children } => {
                let found = model.folders.iter().find(|f| f.name == *name && f.space == Some(space) && f.parent == folder).map(|f| f.id);
                let id = found.unwrap_or_else(|| model.new_folder(name, false, folder, None));
                n += fill(model, tabs, urls, space, Some(id), children, next_id);
            }
        }
    }
    n
}

// ---------------------------------------------------------------- actions

pub const ACTIONS: &[&str] = &["scan_import_sources", "import_profiles", "cancel_import"];

pub fn install(host: &zgx_script::ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| invoke(name, &serde_json::from_str(&arg.to_json()).unwrap_or(Json::Null)));
    }
    agent_runner::set_shared("kite.import_sources", json!([]));
    agent_runner::set_shared("kite.import_progress", json!({"running": false, "current": null, "results": []}));
}

pub fn invoke(name: &str, a: &Json) {
    match name {
        "scan_import_sources" => scan(),
        "import_profiles" => match serde_json::from_value::<Vec<Item>>(a["items"].clone()) {
            Ok(items) => start(items),
            Err(e) => eprintln!("kite: import_profiles: {e}"),
        },
        "cancel_import" => CANCEL.store(true, Ordering::Release),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kite_store::cookies::ChromeCookie;

    /// A fresh folder under the temp dir.
    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kite-import-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn tab(url: &str) -> Node {
        Node::Tab { url: url.into(), title: url.into() }
    }

    fn all() -> Kinds {
        Kinds { bookmarks: true, history: true, passwords: true, cookies: true, extensions: true, pins: true, spaces: true, open_tabs: true }
    }

    fn layout() -> Layout {
        Layout {
            favorites: vec![tab("https://mail.google.com/")],
            spaces: vec![browsers::SourceSpace {
                name: "Work".into(),
                icon: "circle".into(),
                color: "red".into(),
                pinned: vec![tab("https://linear.app/"), Node::Folder { name: "Docs".into(), children: vec![tab("https://docs.rs/")] }],
                tabs: vec![tab("https://today.com/")],
            }],
            open_tabs: vec![tab("https://loose.com/")],
        }
    }

    /// Runs `place` as the app does: the new tabs join `existing`, new spaces get the profile.
    fn run(model: &mut TabModel, existing: &mut Vec<(u64, String)>, spaces: &mut HashMap<u64, String>, kinds: Kinds, next: &mut u64) -> Placed {
        let map = spaces.clone();
        let lookup = move |id: u64| map.get(&id).cloned().unwrap_or_else(|| "default".into());
        let mut ids = || {
            *next += 1;
            *next
        };
        let placed = place(model, existing, &layout(), kinds, ("Arc Work", "red"), &lookup, "arc-work", &mut ids);
        existing.extend(placed.tabs.iter().map(|(id, url, _)| (*id, url.clone())));
        for s in &placed.new_spaces {
            spaces.insert(*s, "arc-work".into());
        }
        placed
    }

    #[test]
    fn layout_maps_into_spaces_pins_and_folders_once() {
        let mut model = TabModel::default();
        let (mut existing, mut spaces, mut next) = (Vec::new(), HashMap::new(), 100);
        let p = run(&mut model, &mut existing, &mut spaces, all(), &mut next);
        assert_eq!((p.pinned, p.spaces, p.open_tabs), (3, 1, 2));
        assert_eq!(model.space, 1, "the shown space stays");
        let work = model.spaces.iter().find(|s| s.name == "Work").unwrap();
        assert_eq!((work.color.as_str(), spaces[&work.id].as_str()), ("red", "arc-work"));
        let home = model.spaces.iter().find(|s| s.name == "Arc Work").unwrap();
        let url_of = |id: u64| existing.iter().find(|(i, _)| *i == id).unwrap().1.clone();
        let pinned: Vec<String> = model.places.iter().filter(|p| p.pinned).map(|p| url_of(p.id)).collect();
        assert_eq!(pinned, ["https://mail.google.com/"]);
        let in_work: Vec<String> = model.places.iter().filter(|p| p.space == work.id && !p.pinned).map(|p| url_of(p.id)).collect();
        assert_eq!(in_work, ["https://linear.app/", "https://docs.rs/", "https://today.com/"]);
        let docs = model.folders.iter().find(|f| f.name == "Docs").unwrap();
        assert_eq!(docs.space, Some(work.id));
        let docs_tab = model.places.iter().find(|p| url_of(p.id) == "https://docs.rs/").unwrap();
        assert_eq!(docs_tab.folder, Some(docs.id));
        assert!(model.places.iter().any(|p| p.space == home.id && url_of(p.id) == "https://loose.com/"));
        // Again: nothing new.
        let (spaces_before, folders_before, places_before) = (model.spaces.len(), model.folders.len(), model.places.len());
        let again = run(&mut model, &mut existing, &mut spaces, all(), &mut next);
        assert!(again.tabs.is_empty() && again.new_spaces.is_empty());
        assert_eq!((model.spaces.len(), model.folders.len(), model.places.len()), (spaces_before, folders_before, places_before));
    }

    #[test]
    fn without_spaces_everything_goes_to_the_profile_space() {
        let mut model = TabModel::default();
        let (mut existing, mut spaces, mut next) = (Vec::new(), HashMap::new(), 0);
        let kinds = Kinds { spaces: false, pins: false, ..all() };
        let p = run(&mut model, &mut existing, &mut spaces, kinds, &mut next);
        assert_eq!((p.pinned, p.spaces, p.open_tabs), (0, 0, 2));
        assert_eq!(model.spaces.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Personal", "Arc Work"]);
        assert!(model.places.iter().all(|p| !p.pinned));
        // A space of the same name in another profile is not reused.
        let mut other = TabModel::default();
        other.new_space("Arc Work", "globe", "blue");
        let p = run(&mut other, &mut Vec::new(), &mut HashMap::new(), kinds, &mut next);
        assert_eq!(p.new_spaces.len(), 1);
    }

    /// Cookie writes go to the store they are given (the target profile's) and skip expired ones.
    struct Mock(Vec<String>);
    impl cookies_import::CookieWriter for Mock {
        fn set(&mut self, c: &ChromeCookie) -> bool {
            self.0.push(c.name.clone());
            true
        }
    }

    #[test]
    fn cookies_written_to_the_given_store() {
        let c = |name: &str, expires_utc: i64| ChromeCookie {
            host: ".a.com".into(),
            name: name.into(),
            value: "v".into(),
            path: "/".into(),
            expires_utc,
            secure: true,
            httponly: true,
            samesite: 1,
        };
        let mut stores: HashMap<&str, Mock> = HashMap::new();
        let cookies = [c("session", 0), c("old", 1), c("future", i64::MAX)];
        let n = cookies_import::write_cookies(&cookies, stores.entry("arc-work").or_insert(Mock(Vec::new())));
        assert_eq!(n, 2);
        assert_eq!(stores["arc-work"].0, ["session", "future"]);
        assert!(!stores.contains_key("default"));
    }

    #[test]
    fn every_browser_has_a_logo() {
        for b in BROWSERS {
            assert!(b.logo.starts_with(b"\x89PNG"), "{}", b.id);
            assert!(b.icon_png().starts_with(b"\x89PNG"), "{}", b.id);
        }
        assert_eq!(slug("Profile 3"), "Profile-3");
    }

    /// A Chromium profile imported twice into a Kite profile: bookmarks, history and passwords once, tagged.
    #[test]
    fn store_import_per_profile_without_duplicates() {
        let dir = temp("store");
        let mut s = kite_store::Store::open(&dir.join("kite.db")).unwrap();
        let marks = vec![("https://a.com/".to_string(), "A".to_string(), "Bookmarks Bar".to_string())];
        assert_eq!(s.import_bookmarks_in(&marks, "work").unwrap(), 1);
        assert_eq!(s.import_bookmarks_in(&marks, "work").unwrap(), 0);
        assert_eq!(s.import_bookmarks_in(&marks, "default").unwrap(), 1, "another profile has its own");
        let b = s.list_bookmarks(None).unwrap();
        assert_eq!(b.iter().map(|b| b.profile.as_str()).collect::<Vec<_>>(), ["work", "default"]);
        let v = vec![kite_store::Visit { url: "https://a.com/".into(), title: "A".into(), visited_at: 5 }];
        assert_eq!(s.import_visits_in(&v, "work").unwrap(), 1);
        assert_eq!(s.import_visits_in(&v, "work").unwrap(), 0);
        let key = kite_store::vault::VaultKey([3; 32]);
        let login = kite_store::vault::Login { origin: "https://a.com".into(), username: "me".into(), password: "pw".into(), note: String::new() };
        assert_eq!(s.vault_import_in(&key, std::slice::from_ref(&login), "work").unwrap(), (1, 0));
        assert_eq!(s.vault_import_in(&key, std::slice::from_ref(&login), "work").unwrap(), (0, 1));
        s.vault_import_in(&key, &[kite_store::vault::Login { username: "other".into(), ..login }], "default").unwrap();
        let m = s.vault_matching_in("https://a.com", "work").unwrap();
        assert_eq!((m[0].profile.as_str(), m.len()), ("work", 2), "the tab's profile first");
        assert_eq!(s.vault_matching_in("https://a.com", "default").unwrap()[0].profile, "default");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Read-only: scans this Mac's browsers and imports bookmarks, history and tabs of every profile into a throwaway
    /// kite.db and tab model, printing counts only. Run with `-- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_scan_and_import() {
        let dir = temp("real");
        store_glue::open(&dir.join("kite.db"));
        for b in BROWSERS {
            for f in profiles_of(b) {
                let c = f.counts;
                println!(
                    "{:8} {:24} found: bm {} hist {} pw {} ck {} ext {} pin {} sp {} open {} needs {:?}",
                    b.id, f.profile.name, c.bookmarks, c.history, c.passwords, c.cookies, c.extensions, c.pinned, c.spaces, c.open_tabs, f.needs
                );
                if f.needs == Some("full_disk_access") {
                    continue;
                }
                let profile = format!("{}-{}", b.id, slug(&f.profile.id));
                let marks = import_bookmarks(b, &f, &profile).unwrap();
                let visits = import_history(b, &f, &profile).unwrap();
                let again = (import_bookmarks(b, &f, &profile).unwrap(), import_history(b, &f, &profile).unwrap());
                let mut model = TabModel::default();
                let mut next = 0;
                let mut ids = || {
                    next += 1;
                    next
                };
                let p = place(&mut model, &[], &f.layout, all(), (&f.profile.name, "blue"), &|_| "default".into(), &profile, &mut ids);
                println!(
                    "{:8} {:24} imported: bm {marks} hist {visits} (again: {again:?}) pinned {} spaces {} open {}",
                    b.id, f.profile.name, p.pinned, p.spaces, p.open_tabs
                );
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
