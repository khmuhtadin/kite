//! Sub-profiles: separate signed-in identities side by side ("ig-us", "work").
//! `default` is CEF's global request context (`Web/Default`); every other
//! profile is a persistent request context of its own, cache in
//! `Web/profile-<id>/` (its cookies and storage). Every tab belongs to one
//! profile (its popups and peeks too), and a chat's agent opens its tabs in
//! the chat's profile (kite-mcp `open` / `request`). Private tabs are apart
//! from all of this (private.rs).
//!
//! `profiles.json`: { profiles: [{id, name, color}], chats: {"<chat id>": "<profile id>"},
//! spaces: {"<space id>": "<profile id>"} } (`spaces`: the profile new tabs of that space open in).
//! The session keeps each tab's profile (tabs.rs). A deleted profile's tabs
//! close; its folder goes at the next launch (CEF holds it open until then).
//! Publishes `kite.profiles`: [{id, name, color}], `default` first.
use crate::tabs::{self, TabId};
use cef::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};
use zgx_script::ScriptHost;
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{LazyLock, Mutex},
};

pub const DEFAULT: &str = "default";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub color: String,
    /// Where it was imported from ("arc · Work"); an import into "new" again reuses it.
    #[serde(default)]
    pub source: Option<String>,
}

/// What `profiles.json` holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profiles {
    pub profiles: Vec<Profile>,
    /// Chats not in `default`.
    pub chats: BTreeMap<i64, String>,
    /// Spaces whose new tabs open in a profile other than `default` (the sidebar's profile switcher).
    #[serde(default)]
    pub spaces: BTreeMap<u64, String>,
    /// Private, random identity of a profile which has saved secure input.
    /// A recreated profile may have the same slug but must not inherit its secrets.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    credential_generations: BTreeMap<String, String>,
}

impl Default for Profiles {
    fn default() -> Self {
        Self {
            profiles: vec![Profile { id: DEFAULT.into(), name: "Default".into(), color: "gray".into(), source: None }],
            chats: BTreeMap::new(),
            spaces: BTreeMap::new(),
            credential_generations: BTreeMap::new(),
        }
    }
}

impl Profiles {
    /// A missing file: just `default`. A damaged one is rebuilt from the profile folders: going on without its
    /// profiles would delete their folders (`install`).
    pub fn load(path: &Path) -> Profiles {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Profiles::default(),
            Err(e) => panic!("{}: {e}", path.display()),
        };
        match serde_json::from_str::<Profiles>(&text) {
            Ok(p) if p.exists(DEFAULT) => p,
            other => {
                // Damaged: kept aside as profiles.json.bad, and each profile folder (Web/profile-<id>) comes back
                // under its id, so its sign-ins stay.
                eprintln!("kite: {}: unreadable ({:?}), rebuilt from the profile folders", path.display(), other.err());
                let _ = std::fs::rename(path, path.with_extension("json.bad"));
                let mut p = Profiles::default();
                let web = path.parent().unwrap_or(Path::new(".")).join("Web");
                for entry in std::fs::read_dir(web).into_iter().flatten().flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if let Some(id) = name.strip_prefix("profile-").filter(|id| *id != DEFAULT) {
                        p.profiles.push(Profile { id: id.into(), name: id.into(), color: "gray".into(), source: None });
                    }
                }
                // Written now: the next launch would otherwise find no file, keep only `default`, and delete the
                // other folders (`install`).
                if let Err(e) = p.save(path) {
                    eprintln!("kite: {}: {e:#}", path.display());
                }
                p
            }
        }
    }

    /// Written whole or not at all (a temporary file, then a rename).
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn exists(&self, id: &str) -> bool {
        self.profiles.iter().any(|p| p.id == id)
    }

    /// A new profile; its id comes from the name, never one in use or `taken`
    /// (a folder a deleted profile left until the next launch).
    pub fn create(&mut self, name: &str, color: &str, taken: impl Fn(&str) -> bool) -> String {
        let mut base: String = name.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        while base.contains("--") {
            base = base.replace("--", "-");
        }
        let base = match base.trim_matches('-') {
            "" => "profile".to_string(),
            b => b.to_string(),
        };
        let mut id = base.clone();
        let mut n = 2;
        while self.exists(&id) || taken(&id) {
            id = format!("{base}-{n}");
            n += 1;
        }
        let name = if name.trim().is_empty() { id.clone() } else { name.trim().to_string() };
        self.credential_generations.remove(&id);
        self.profiles.push(Profile { id: id.clone(), name, color: color.into(), source: None });
        id
    }

    /// Change what is given.
    pub fn edit(&mut self, id: &str, name: Option<&str>, color: Option<&str>) {
        let Some(p) = self.profiles.iter_mut().find(|p| p.id == id) else { return };
        if let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) {
            p.name = name.into();
        }
        if let Some(color) = color {
            p.color = color.into();
        }
    }

    /// Delete a profile (never `default`); its chats go back to `default`.
    pub fn delete(&mut self, id: &str) -> bool {
        if id == DEFAULT || !self.exists(id) {
            return false;
        }
        self.profiles.retain(|p| p.id != id);
        self.credential_generations.remove(id);
        self.chats.retain(|_, p| p != id);
        self.spaces.retain(|_, p| p != id);
        true
    }

    fn generation(&mut self, id: &str, create: bool, path: &Path) -> anyhow::Result<Option<String>> {
        anyhow::ensure!(self.exists(id), "profile unavailable");
        if !create || self.credential_generations.contains_key(id) {
            return Ok(self.credential_generations.get(id).cloned());
        }
        let generation = kite_store::vault::credentials::new_identity()?;
        self.credential_generations.insert(id.to_string(), generation.clone());
        if let Err(e) = self.save(path) {
            self.credential_generations.remove(id);
            return Err(e.into());
        }
        Ok(Some(generation))
    }

    pub fn chat(&self, chat: i64) -> &str {
        self.chats.get(&chat).map_or(DEFAULT, String::as_str)
    }

    /// The profile new tabs of `space` open in.
    pub fn space(&self, space: u64) -> &str {
        self.spaces.get(&space).map_or(DEFAULT, String::as_str)
    }

    pub fn set_space(&mut self, space: u64, profile: &str) {
        if profile == DEFAULT || !self.exists(profile) {
            self.spaces.remove(&space);
        } else {
            self.spaces.insert(space, profile.into());
        }
    }

    pub fn set_chat(&mut self, chat: i64, profile: &str) {
        if profile == DEFAULT || !self.exists(profile) {
            self.chats.remove(&chat);
        } else {
            self.chats.insert(chat, profile.into());
        }
    }
}

/// Which profile each tab is in; a tab not listed is in `default`.
#[derive(Default)]
pub struct TabProfiles(HashMap<TabId, String>);

impl TabProfiles {
    pub fn get(&self, tab: TabId) -> &str {
        self.0.get(&tab).map_or(DEFAULT, String::as_str)
    }

    pub fn set(&mut self, tab: TabId, profile: &str) {
        if profile == DEFAULT {
            self.0.remove(&tab);
        } else {
            self.0.insert(tab, profile.into());
        }
    }

    pub fn remove(&mut self, tab: TabId) {
        self.0.remove(&tab);
    }

    pub fn tabs_in(&self, profile: &str) -> Vec<TabId> {
        let mut list: Vec<TabId> = self.0.iter().filter(|(_, p)| *p == profile).map(|(t, _)| *t).collect();
        list.sort();
        list
    }
}

struct State {
    saved: Profiles,
    tabs: TabProfiles,
}

static STATE: LazyLock<Mutex<State>> =
    LazyLock::new(|| Mutex::new(State { saved: Profiles::load(&path()), tabs: TabProfiles::default() }));

thread_local! {
    /// One request context per profile (CEF allows one per cache folder).
    static CONTEXTS: RefCell<HashMap<String, RequestContext>> = RefCell::new(HashMap::new());
}

fn path() -> PathBuf {
    crate::data_dir().join("profiles.json")
}

fn cache_dir(id: &str) -> PathBuf {
    // A direct child of CEF's root cache folder: Chrome refuses to create a profile any deeper (it then keeps
    // the profile in memory only).
    crate::data_dir().join("Web").join(format!("profile-{id}"))
}

fn save(saved: &Profiles) {
    if let Err(e) = saved.save(&path()) {
        eprintln!("kite: profiles.json: {e:#}");
    }
}

/// At launch: the actions, `kite.profiles`, and the folders of profiles deleted last time go.
pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| {
            invoke(name, &serde_json::from_str(&arg.to_json()).unwrap_or(Json::Null));
        });
    }
    let saved = STATE.lock().unwrap().saved.clone();
    for entry in std::fs::read_dir(crate::data_dir().join("Web")).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(id) = name.strip_prefix("profile-") else { continue };
        if !saved.exists(id) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    publish();
}

fn publish() {
    crate::pages::publish("kite.profiles", json!(list()));
    let spaces: BTreeMap<String, String> =
        STATE.lock().unwrap().saved.spaces.iter().map(|(s, p)| (s.to_string(), p.clone())).collect();
    crate::pages::publish("kite.space_profiles", json!(spaces));
}

/// The profile a new tab opens in: the current space's (main thread).
pub fn for_new_tab() -> String {
    let space = tabs::with(|t| t.model.space).unwrap_or(0);
    STATE.lock().unwrap().saved.space(space).to_string()
}

/// Any thread.
pub fn list() -> Vec<Profile> {
    STATE.lock().unwrap().saved.profiles.clone()
}

/// The profile imported from `source` ("arc · Work"), if there is one (any thread).
pub fn by_source(source: &str) -> Option<String> {
    STATE.lock().unwrap().saved.profiles.iter().find(|p| p.source.as_deref() == Some(source)).map(|p| p.id.clone())
}

/// Any thread.
pub fn exists(id: &str) -> bool {
    STATE.lock().unwrap().saved.exists(id)
}

/// Only the native vault can create a generation, on the first explicit save.
pub(crate) fn credential_generation(id: &str, create: bool) -> anyhow::Result<Option<String>> {
    STATE.lock().unwrap().saved.generation(id, create, &path())
}

/// A new profile for an import (main thread).
/// `then` gets its id once its request context is loaded (cookies can go in).
pub fn create_imported(name: &str, color: &str, source: &str, then: impl FnOnce(String) + 'static) {
    let id = {
        let mut st = STATE.lock().unwrap();
        let id = st.saved.create(name, color, |id| cache_dir(id).exists());
        let p = st.saved.profiles.iter_mut().find(|p| p.id == id).unwrap();
        p.source = Some(source.to_string());
        save(&st.saved);
        id
    };
    publish();
    let done = id.clone();
    load(&id, move || then(done));
}

/// New tabs of `space` open in `profile` (main thread).
pub fn set_space_profile(space: u64, profile: &str) {
    let mut st = STATE.lock().unwrap();
    st.saved.set_space(space, profile);
    save(&st.saved);
    drop(st);
    publish();
    // The bookmarks shown are the current space's profile's.
    tabs::with(|t| t.changed());
}

/// The profile new tabs of `space` open in (any thread).
pub fn of_space(space: u64) -> String {
    STATE.lock().unwrap().saved.space(space).to_string()
}

/// Any thread.
pub fn of_tab(tab: TabId) -> String {
    STATE.lock().unwrap().tabs.get(tab).to_string()
}

/// Put a tab in a profile (before its browser is made). An unknown profile is `default`.
pub fn set_tab(tab: TabId, profile: &str) {
    let mut st = STATE.lock().unwrap();
    let profile = if st.saved.exists(profile) { profile.to_string() } else { DEFAULT.to_string() };
    st.tabs.set(tab, &profile);
}

pub fn forget_tab(tab: TabId) {
    STATE.lock().unwrap().tabs.remove(tab);
}

/// Any thread.
pub fn of_chat(chat: i64) -> String {
    STATE.lock().unwrap().saved.chat(chat).to_string()
}

pub fn set_chat(chat: i64, profile: &str) {
    let mut st = STATE.lock().unwrap();
    st.saved.set_chat(chat, profile);
    save(&st.saved);
}

/// The request context of a tab's browser (main thread): None for `default` (the global one).
pub fn request_context(tab: TabId) -> Option<RequestContext> {
    context(&of_tab(tab))
}

fn context(profile: &str) -> Option<RequestContext> {
    if profile == DEFAULT {
        return None;
    }
    Some(CONTEXTS.with(|c| c.borrow().get(profile).cloned()).unwrap_or_else(|| load(profile, || {})))
}

type Then = Rc<RefCell<Option<Box<dyn FnOnce()>>>>;

wrap_request_context_handler! {
    struct Loaded {
        then: Then,
    }

    impl RequestContextHandler {
        fn on_request_context_initialized(&self, _context: Option<&mut RequestContext>) {
            if let Some(then) = self.then.borrow_mut().take() {
                then();
            }
        }
    }
}

/// Create `profile`'s request context (main thread). CEF loads its Chrome profile from disk after this returns,
/// and a browser can't be created in it before: `then` runs when it can.
fn load(profile: &str, then: impl FnOnce() + 'static) -> RequestContext {
    let id = profile.to_string();
    let then = move || {
        crate::extensions::apply(&id);
        then();
    };
    let dir = cache_dir(profile);
    let _ = std::fs::create_dir_all(&dir);
    let settings =
        RequestContextSettings { cache_path: CefString::from(dir.to_str().unwrap()), persist_session_cookies: 1, ..Default::default() };
    let then: Then = Rc::new(RefCell::new(Some(Box::new(then))));
    let context = request_context_create_context(Some(&settings), Some(&mut Loaded::new(then))).expect("profile request context");
    CONTEXTS.with(|c| c.borrow_mut().insert(profile.to_string(), context.clone()));
    context
}

/// At launch, once CEF is up: load every profile, then `done` (the saved tabs open in them).
pub fn load_all(done: impl FnOnce() + 'static) {
    let ids: Vec<String> = STATE.lock().unwrap().saved.profiles.iter().map(|p| p.id.clone()).filter(|id| id != DEFAULT).collect();
    let done: Then = Rc::new(RefCell::new(Some(Box::new(done))));
    let left = Rc::new(Cell::new(ids.len()));
    if ids.is_empty() {
        (done.borrow_mut().take().unwrap())();
    }
    for id in ids {
        let (done, left) = (done.clone(), left.clone());
        load(&id, move || {
            left.set(left.get() - 1);
            if left.get() == 0 {
                (done.borrow_mut().take().unwrap())();
            }
        });
    }
}

/// A profile's cookie store (main thread), for cookie imports; None for a profile that is gone.
pub fn cookie_manager(profile: &str) -> Option<CookieManager> {
    if !STATE.lock().unwrap().saved.exists(profile) {
        return None;
    }
    match context(profile) {
        Some(c) => c.cookie_manager(None),
        None => cookie_manager_get_global_manager(None),
    }
}

/// A profile's request context (main thread), the global one for the default profile; None for a profile that is
/// gone (privacy.rs clears its cache).
pub fn request_context_of(profile: &str) -> Option<RequestContext> {
    if !STATE.lock().unwrap().saved.exists(profile) {
        return None;
    }
    context(profile).or_else(request_context_get_global_context)
}

/// Open `url` in a new tab of `profile` (main thread).
pub fn open(profile: &str, url: &str) {
    let id = tabs::next_id();
    set_tab(id, profile);
    tabs::with(|t| t.open(id, url));
}

pub const ACTIONS: &[&str] =
    &["new_profile", "edit_profile", "delete_profile", "new_tab_in_profile", "set_chat_profile", "set_space_profile"];

/// contract.luau "Profiles".
pub fn invoke(name: &str, a: &Json) {
    let s = |k: &str| a[k].as_str();
    match name {
        "new_profile" => {
            let id = {
                let mut st = STATE.lock().unwrap();
                let id = st.saved.create(s("name").unwrap_or(""), s("color").unwrap_or("blue"), |id| cache_dir(id).exists());
                save(&st.saved);
                id
            };
            publish();
            let first_tab = a["open"].as_bool() == Some(true);
            load(&id.clone(), move || {
                if first_tab {
                    open(&id, tabs::NEW_TAB_URL);
                }
            });
        }
        "edit_profile" => {
            let Some(id) = s("id") else { return };
            let mut st = STATE.lock().unwrap();
            st.saved.edit(id, s("name"), s("color"));
            save(&st.saved);
            drop(st);
            publish();
        }
        "delete_profile" => {
            let Some(id) = a.as_str() else { return };
            let gone = {
                let mut st = STATE.lock().unwrap();
                if !st.saved.delete(id) {
                    return;
                }
                save(&st.saved);
                st.tabs.tabs_in(id)
            };
            tabs::with(|t| {
                // The active tab last: closing it selects a neighbour, which should not be one of these.
                let mut gone = gone;
                gone.sort_by_key(|&tab| Some(tab) == t.active_id());
                for tab in gone {
                    t.close(tab);
                }
            });
            CONTEXTS.with(|c| c.borrow_mut().remove(id));
            crate::extensions::forget_profile(id);
            publish();
            crate::agent_runner::publish();
        }
        "new_tab_in_profile" => {
            let profile = a.as_str().or(s("profile")).unwrap_or(DEFAULT).to_string();
            let url = s("url").map(tabs::fix_url).unwrap_or_else(|| tabs::NEW_TAB_URL.to_string());
            open(&profile, &url);
            if url == tabs::NEW_TAB_URL {
                crate::fullscreen::leave();
            }
        }
        // arg: a profile id (the current space), or { space, profile }.
        "set_space_profile" => {
            let Some(profile) = a.as_str().or(s("profile")) else { return };
            let Some(space) = a["space"].as_u64().or_else(|| tabs::with(|t| t.model.space)) else { return };
            set_space_profile(space, profile);
        }
        "set_chat_profile" => {
            let Some(profile) = a.as_str() else { return };
            // No chat open: a new one, as sending a message would make.
            if crate::agent_runner::open_id().is_none() {
                crate::agent_runner::invoke("new_chat", &zgx_script::Value::Nil);
            }
            if let Some(chat) = crate::agent_runner::open_id() {
                set_chat(chat, profile);
            }
            crate::agent_runner::publish();
        }
        _ => {}
    }
}

/// `kite_status`'s `profiles`: each with its open tab count (any thread).
pub fn status() -> Json {
    let tabs = tabs::SNAPSHOT.lock().unwrap().clone();
    let list: Vec<Json> = list()
        .into_iter()
        .map(|p| {
            let n = tabs.iter().filter(|t| t.profile == p.id).count();
            json!({"id": p.id, "name": p.name, "color": p.color, "tabs": n})
        })
        .collect();
    Json::Array(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kite-profiles-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("profiles.json")
    }

    #[test]
    fn damaged_file_is_rebuilt_from_the_folders() {
        let path = temp("damaged");
        std::fs::create_dir_all(path.parent().unwrap().join("Web/profile-work")).unwrap();
        std::fs::write(&path, "{\"profiles\": [").unwrap();
        let p = Profiles::load(&path);
        assert!(p.exists(DEFAULT) && p.exists("work"));
        assert!(path.with_extension("json.bad").exists());
        assert_eq!(Profiles::load(&path), p, "saved: the next launch keeps it");
    }

    #[test]
    fn profiles_persist() {
        let path = temp("persist");
        let mut p = Profiles::load(&path);
        assert_eq!(p, Profiles::default(), "no file: just default");
        let ig = p.create("IG US", "pink", |_| false);
        let work = p.create("work", "green", |_| false);
        assert_eq!((ig.as_str(), work.as_str()), ("ig-us", "work"));
        p.set_chat(7, &work);
        p.edit(&ig, Some("Instagram US"), None);
        p.save(&path).unwrap();
        let back = Profiles::load(&path);
        assert_eq!(back, p);
        assert_eq!(back.profiles[1].name, "Instagram US");
        assert_eq!(back.profiles[1].color, "pink");
        assert_eq!(back.chat(7), "work");
        assert_eq!(back.chat(8), DEFAULT);
    }

    #[test]
    fn ids_are_unique_and_default_stays() {
        let mut p = Profiles::default();
        assert_eq!(p.create("Work", "blue", |_| false), "work");
        assert_eq!(p.create("work!", "blue", |_| false), "work-2");
        assert_eq!(p.create("  ", "blue", |id| id == "profile"), "profile-2");
        assert_eq!(p.create("Default", "blue", |_| false), "default-2");
        assert!(!p.delete(DEFAULT), "default is never deleted");
        p.set_chat(1, "work");
        p.set_chat(2, "nope");
        assert_eq!(p.chat(2), DEFAULT, "an unknown profile is default");
        assert!(p.delete("work"));
        assert_eq!(p.chat(1), DEFAULT, "a deleted profile's chats go to default");
        assert!(!p.exists("work"));
    }

    #[test]
    fn spaces_pick_the_profile_of_new_tabs() {
        let mut p = Profiles::default();
        let work = p.create("Work", "blue", |_| false);
        assert_eq!(p.space(1), DEFAULT);
        p.set_space(1, &work);
        p.set_space(2, "nope");
        assert_eq!((p.space(1), p.space(2)), ("work", DEFAULT));
        // An older profiles.json has no `spaces`.
        let old: Profiles = serde_json::from_str(r#"{"profiles": [{"id": "default", "name": "Default", "color": "gray"}], "chats": {}}"#).unwrap();
        assert!(old.spaces.is_empty());
        p.delete(&work);
        assert_eq!(p.space(1), DEFAULT, "a deleted profile's spaces go back to default");
    }

    #[test]
    fn secure_profile_identity_survives_rename_but_not_deletion_or_slug_reuse() {
        let path = temp("credential-generation");
        let mut p = Profiles::default();
        let work = p.create("Work", "blue", |_| false);
        assert!(p.generation(&work, false, &path).unwrap().is_none());
        assert!(p.generation(&work, true, &path.join("missing/file")).is_err());
        assert!(p.generation(&work, false, &path).unwrap().is_none(), "uncommitted identity is never used");
        let first = p.generation(&work, true, &path).unwrap().unwrap();
        p.edit(&work, Some("Company"), None);
        p.save(&path).unwrap();
        let mut p = Profiles::load(&path);
        assert_eq!(p.generation(&work, false, &path).unwrap().as_ref(), Some(&first));
        assert!(p.delete(&work));
        p.save(&path).unwrap();
        let mut p = Profiles::load(&path);
        assert!(p.generation(&work, true, &path).is_err());
        assert_eq!(p.create("Work", "pink", |_| false), work);
        assert!(p.generation(&work, false, &path).unwrap().is_none());
        assert_ne!(p.generation(&work, true, &path).unwrap().unwrap(), first);
    }

    #[test]
    fn tabs_map_to_profiles() {
        let mut t = TabProfiles::default();
        assert_eq!(t.get(1), DEFAULT);
        t.set(1, "work");
        t.set(2, "work");
        t.set(3, "ig-us");
        t.set(4, DEFAULT);
        assert_eq!(t.get(1), "work");
        assert_eq!(t.get(4), DEFAULT);
        assert_eq!(t.tabs_in("work"), vec![1, 2]);
        t.set(2, DEFAULT);
        t.remove(3);
        assert_eq!(t.tabs_in("work"), vec![1]);
        assert!(t.tabs_in("ig-us").is_empty());
    }
}
