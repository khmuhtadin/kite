//! Saved logins (kite-store `vault`): autofill, the save prompt, Settings › Passwords and the agent's `autofill`.
//!
//! The key: 32 random bytes in the login Keychain (Security.framework, service "Kite Vault Key"), made on first use,
//! kept in memory only while Kite runs, never written to disk or logged. Secrets are decrypted here, in the Kite
//! process, only to fill a form, to compare a submitted password, to scrub agent output, to reveal one in Settings
//! (Touch ID, 30 s) and to export (Touch ID). Nothing here logs a username or a password.
//!
//! Pages: kite-automation's login watch runs in an isolated world after each load (`page_loaded`); its binding
//! calls (cdp.rs → `called`) say whether a password field shows and what a person submitted. Filling types into
//! the focused fields with CDP `Input.insertText`, after checking the frame is still on the login's origin.
//! Private tabs: autofill works, nothing is saved. Agents: `autofill` (kite-mcp, asked as `signin`) fills a single
//! unambiguous login in the tab's profile; `scrub` masks that site's passwords (and any filled into the tab) in
//! everything a page tool returns.
//!
//! Keys (contract.luau "Passwords"): `kite.autofill`, `kite.save_login`, `kite.passwords`, `kite.password_revealed`.
mod secure;
pub(crate) use secure::{credential_origin, credential_save, credential_use, credentials, CredentialKind};

use crate::{agent_runner, cdp::TabCdp, main_thread, pages, private, store_glue, tabs, tabs::TabId};
use block2::RcBlock;
use kite_store::vault::{self, VaultEntry, VaultKey};
use objc2::{msg_send, rc::Retained, runtime::{AnyClass, AnyObject, Bool}};
use security_framework::passwords;
use serde_json::{json, Value as Json};
use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use zgx_script::{ScriptHost, Value};

const SERVICE: &str = "Kite Vault Key";
const ACCOUNT: &str = "Kite";
/// errSecItemNotFound
const NOT_FOUND: i32 = -25300;
const REVEAL_FOR: Duration = Duration::from_secs(30);
/// A login submitted this soon after an agent used the tab was the agent's, not the user's: no save offer.
const AGENT_QUIET: Duration = Duration::from_secs(120);
/// An unanswered save offer (and the password it holds) goes after this.
const SAVE_OFFER_FOR: Duration = Duration::from_secs(180);

static KEY: Mutex<Option<[u8; 32]>> = Mutex::new(None);
/// Tabs whose page shows a password field now.
static FORMS: LazyLock<Mutex<HashMap<TabId, bool>>> = LazyLock::new(Default::default);
/// Entries filled into any tab since Kite started (ids only): their passwords are scrubbed from every agent output,
/// on every tab (a revealed password can be copied elsewhere).
static FILLED: Mutex<Vec<i64>> = Mutex::new(Vec::new());
/// Tabs whose current page had a saved login filled in: no screenshots for agents until the next load.
static FILLED_PAGE: LazyLock<Mutex<HashSet<TabId>>> = LazyLock::new(Default::default);
/// When a saved login was last filled into each tab: Agent Activity shows no screencast frame of it for `HIDE_CAST`.
static FILLED_AT: LazyLock<Mutex<HashMap<TabId, Instant>>> = LazyLock::new(Default::default);
const HIDE_CAST: Duration = Duration::from_secs(5);
/// When an agent last reached each tab (browser_api.rs).
static AGENT_USED: LazyLock<Mutex<HashMap<TabId, Instant>>> = LazyLock::new(Default::default);
static OFFER: Mutex<Option<Offer>> = Mutex::new(None);
/// Bumped by every reveal and hide; the 30 s timer only hides its own reveal.
static REVEAL: Mutex<u64> = Mutex::new(0);

/// A login the user submitted, waiting for Save / Never / Not now. The password stays here, never in Luau.
struct Offer {
    origin: String,
    username: String,
    password: String,
    /// The entry to update (same username saved for the site), or None: a new one.
    update: Option<i64>,
    at: Instant,
}

// ---------------------------------------------------------------- the key

/// The key under `service`: read from the Keychain, or made and stored there when there is none.
fn keychain_key(service: &str) -> anyhow::Result<[u8; 32]> {
    match passwords::get_generic_password(service, ACCOUNT) {
        Ok(bytes) => bytes.try_into().map_err(|_| anyhow::anyhow!("the Keychain item {service:?} is not a vault key")),
        Err(e) if e.code() == NOT_FOUND => {
            let key = vault::new_key();
            passwords::set_generic_password(service, ACCOUNT, &key.0)
                .map_err(|e| anyhow::anyhow!("could not store the vault key in the Keychain: {e}"))?;
            Ok(key.0)
        }
        Err(e) => anyhow::bail!("could not read the vault key from the Keychain: {e}"),
    }
}

/// A throwaway data folder (`KITE_DATA_DIR`: tests) keeps its key in a file there: a test run never asks the
/// login Keychain (locked with the screen, it would hold the main thread).
fn test_key(dir: &std::ffi::OsStr) -> anyhow::Result<[u8; 32]> {
    let path = std::path::Path::new(dir).join("vault-test-key");
    if let Ok(bytes) = std::fs::read(&path) {
        return bytes.try_into().map_err(|_| anyhow::anyhow!("{path:?} is not a vault key"));
    }
    let key = vault::new_key();
    std::fs::write(&path, key.0)?;
    Ok(key.0)
}

fn key() -> anyhow::Result<VaultKey> {
    let mut cached = KEY.lock().unwrap();
    if cached.is_none() {
        *cached = Some(match std::env::var_os("KITE_DATA_DIR") {
            Some(dir) => test_key(&dir)?,
            None => keychain_key(SERVICE)?,
        });
    }
    Ok(VaultKey(cached.unwrap()))
}

fn secret(id: i64) -> anyhow::Result<String> {
    let key = key()?;
    store_glue::with(|s| s.vault_secret(&key, id).map(Some)).flatten().ok_or_else(|| anyhow::anyhow!("could not open the saved password"))
}

// ---------------------------------------------------------------- Touch ID

/// Touch ID (or the login password, LAPolicyDeviceOwnerAuthentication), then `then` on the main thread. Nothing
/// happens when the user cancels.
fn authenticate(reason: &str, then: impl FnOnce() + Send + 'static) {
    let Some(class) = AnyClass::get(c"LAContext") else { return };
    let context: Retained<AnyObject> = unsafe { msg_send![class, new] };
    let reason = objc2_foundation::NSString::from_str(reason);
    let keep = context.clone();
    let then = Mutex::new(Some(then));
    let reply = RcBlock::new(move |ok: Bool, _error: *mut AnyObject| {
        let _ = &keep;
        if ok.as_bool() {
            if let Some(f) = then.lock().unwrap().take() {
                main_thread::run(f);
            }
        }
    });
    let _: () = unsafe { msg_send![&context, evaluatePolicy: 2isize, localizedReason: &*reason, reply: &*reply] };
}

/// Settings › Passwords "Ask for Touch ID before filling" (default on).
fn touch_id() -> bool {
    crate::prefs::get("autofill_touch_id") != json!(false)
}

// ---------------------------------------------------------------- pages

/// A tab's page URL (main thread; private tabs too).
fn tab_url(tab: TabId) -> Option<String> {
    use cef::{ImplBrowser, ImplFrame};
    let browser = tabs::with(|t| t.browser(tab)).flatten()?;
    Some(cef::CefString::from(&browser.main_frame()?.url()).to_string())
}

fn host(origin: &str) -> &str {
    origin.split_once("://").map_or(origin, |(_, h)| h)
}

/// A page finished loading (main frame): put the login watch in it.
pub fn page_loaded(tab: TabId, url: &str) {
    FORMS.lock().unwrap().remove(&tab);
    FILLED_PAGE.lock().unwrap().remove(&tab);
    publish_autofill();
    if crate::secure_target::protected(tab) || vault::origin_of(url).is_none() {
        return;
    }
    std::thread::spawn(move || {
        if let Err(e) = kite_automation::Page::new(&TabCdp { tab }).install_login_watch() {
            eprintln!("kite: tab {tab}: login watch: {e:#}");
        }
    });
}

/// The tab's browser closed (cdp.rs `forget`).
pub fn forget(tab: TabId) {
    FORMS.lock().unwrap().remove(&tab);
    FILLED_AT.lock().unwrap().remove(&tab);
    crate::engine::run_after(Duration::ZERO, publish_autofill);
}

/// An agent reached the tab (browser_api.rs): what it submits there is not offered for saving.
pub fn agent_used(tab: TabId) {
    AGENT_USED.lock().unwrap().insert(tab, Instant::now());
}

/// The login watch's binding was called (cdp.rs, CEF's UI thread): `{kind: "form", present}` or
/// `{kind: "submit", username, password}`.
pub fn called(tab: TabId, payload: &str) {
    // A native secure fill must never create an offer in the exportable login vault.
    if crate::secure_target::protected(tab) {
        return;
    }
    let Ok(v) = serde_json::from_str::<Json>(payload) else { return };
    match v["kind"].as_str() {
        Some("form") => {
            FORMS.lock().unwrap().insert(tab, v["present"] == true);
            main_thread::run(publish_autofill);
        }
        Some("submit") => {
            let (username, password) = (v["username"].as_str().unwrap_or("").to_string(), v["password"].as_str().unwrap_or("").to_string());
            let from = v["origin"].as_str().unwrap_or("").to_string();
            main_thread::run(move || submitted(tab, &from, username, password));
        }
        _ => {}
    }
}

/// `kite.autofill`: { { tab, origin, logins: { { id, username } } } } tabs whose page shows a password field and
/// has saved logins for its origin (main thread).
fn publish_autofill() {
    let forms: Vec<TabId> = FORMS.lock().unwrap().iter().filter(|(_, &on)| on).map(|(&t, _)| t).collect();
    let mut list = Vec::new();
    for tab in forms {
        if crate::secure_target::protected(tab) {
            continue;
        }
        let Some(origin) = tab_url(tab).and_then(|u| vault::origin_of(&u)) else { continue };
        let profile = crate::profiles::of_tab(tab);
        let logins = store_glue::with(|s| s.vault_matching_in(&origin, &profile)).unwrap_or_default();
        if logins.is_empty() {
            continue;
        }
        let logins: Vec<Json> = logins.iter().map(|e| json!({"id": e.id, "username": e.username})).collect();
        list.push(json!({"tab": tab, "origin": origin, "logins": logins}));
    }
    pages::publish("kite.autofill", Json::Array(list));
}

/// `autofill_fill` {tab, id}: the user picked a login for the tab (Touch ID first when on).
fn fill(tab: TabId, id: i64) {
    if crate::secure_target::protected(tab) {
        return;
    }
    let Some(origin) = tab_url(tab).and_then(|u| vault::origin_of(&u)) else { return };
    let Some(entry) = store_glue::with(|s| s.vault_entry(id)).flatten() else { return };
    if !vault::origin_matches(&entry.origin, &origin) {
        return;
    }
    let go = move || {
        std::thread::spawn(move || {
            if crate::secure_target::protected(tab) {
                return;
            }
            let result = secret(id).and_then(|pw| kite_automation::Page::new(&TabCdp { tab }).fill_login(&origin, None, &entry.username, &pw));
            main_thread::run(move || match result {
                Ok(()) => filled(tab, id),
                Err(e) => agent_runner::notice(json!({"text": format!("Could not fill the login: {e:#}"), "kind": "error"})),
            });
        });
    };
    if touch_id() {
        authenticate(&format!("fill your login for {}", host(&entry.origin)), go);
    } else {
        go();
    }
}

fn filled(tab: TabId, id: i64) {
    let mut all = FILLED.lock().unwrap();
    if !all.contains(&id) {
        all.push(id);
    }
    drop(all);
    FILLED_PAGE.lock().unwrap().insert(tab);
    FILLED_AT.lock().unwrap().insert(tab, Instant::now());
    store_glue::with(|s| s.vault_used(id));
    publish_list();
}

/// What a person submitted on `tab` (main thread): offer to save it, or to update the saved password.
fn submitted(tab: TabId, from: &str, username: String, password: String) {
    if password.is_empty() || private::is_private(tab) || crate::secure_target::protected(tab) || !crate::privacy::offer_save_logins() {
        return;
    }
    if AGENT_USED.lock().unwrap().get(&tab).is_some_and(|t| t.elapsed() < AGENT_QUIET) {
        return;
    }
    let Some(origin) = tab_url(tab).and_then(|u| vault::origin_of(&u)) else { return };
    // The tab moved on to another site since the form was sent: its origin is not the login's.
    if vault::origin_of(from).as_deref() != Some(origin.as_str()) {
        return;
    }
    if store_glue::with(|s| s.vault_never()).unwrap_or_default().contains(&origin) {
        return;
    }
    let same_user: Vec<VaultEntry> =
        store_glue::with(|s| s.vault_matching(&origin)).unwrap_or_default().into_iter().filter(|e| e.username == username).collect();
    let Ok(key) = key() else { return };
    // Already saved as is: nothing to offer.
    if same_user.iter().any(|e| store_glue::with(|s| s.vault_secret(&key, e.id)).is_some_and(|pw| pw == password)) {
        return;
    }
    let update = same_user.first().map(|e| e.id);
    *OFFER.lock().unwrap() = Some(Offer { origin: origin.clone(), username: username.clone(), password, update, at: Instant::now() });
    pages::publish("kite.save_login", json!({"tab": tab, "origin": origin, "username": username, "update": update.is_some()}));
    crate::engine::run_after(SAVE_OFFER_FOR, || {
        let mut offer = OFFER.lock().unwrap();
        if offer.as_ref().is_some_and(|o| o.at.elapsed() >= SAVE_OFFER_FOR) {
            *offer = None;
            pages::publish("kite.save_login", Json::Null);
        }
    });
}

/// `save_login_answer`: "save" | "never" | anything else (not now).
fn answer(choice: &str) {
    let Some(o) = OFFER.lock().unwrap().take() else { return };
    pages::publish("kite.save_login", Json::Null);
    match choice {
        "save" => {
            let Ok(key) = key() else { return };
            let saved = match o.update {
                Some(id) => store_glue::with(|s| {
                    let e = s.vault_entry(id)?.ok_or_else(|| anyhow::anyhow!("the login is gone"))?;
                    s.vault_update(&key, id, &e.origin, &e.username, Some(&o.password), &e.note)
                }),
                None => store_glue::with(|s| s.vault_add(&key, &o.origin, &o.username, &o.password, "").map(|_| ())),
            };
            if saved.is_some() {
                let what = if o.update.is_some() { "Updated the password" } else { "Saved the login" };
                agent_runner::notice(json!({"text": format!("{what} for {}", host(&o.origin)), "kind": "success"}));
            }
            publish_list();
            publish_autofill();
        }
        "never" => {
            store_glue::with(|s| s.vault_never_add(&o.origin));
            publish_list();
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- agents

/// Use the same selection for the approval card and the action. When
/// multiple accounts match, the user must choose in the browser instead of
/// silently using the last one. Never borrow the default profile's login.
fn agent_login(origin: &str, profile: &str) -> Option<VaultEntry> {
    let mut matching = store_glue::with(|s| s.vault_matching(origin))?.into_iter().filter(|e| e.profile == profile);
    let first = matching.next()?;
    matching.next().is_none().then_some(first)
}

/// kite-mcp `autofill` (already approved). The agent is told the site only.
pub fn agent_fill(tab: TabId, within: Option<&str>, approved_url: &str) -> anyhow::Result<String> {
    anyhow::ensure!(!private::is_private(tab), "no tab {tab}");
    let url = tabs::SNAPSHOT.lock().unwrap().iter().find(|t| t.id == tab).map(|t| t.url.clone()).unwrap_or_default();
    let origin = vault::origin_of(&url).ok_or_else(|| anyhow::anyhow!("the tab is not on a web site"))?;
    anyhow::ensure!(vault::origin_of(approved_url).as_deref() == Some(origin.as_str()), "the tab left the site the user approved; ask again");
    let profile = crate::profiles::of_tab(tab);
    let entry = agent_login(&origin, &profile)
        .ok_or_else(|| anyhow::anyhow!("no unique saved login in this profile; use verify_in_tab to let the user sign in"))?;
    let pw = secret(entry.id)?;
    kite_automation::Page::new(&TabCdp { tab }).fill_login(&origin, within, &entry.username, &pw)?;
    main_thread::run(move || filled(tab, entry.id));
    Ok(format!("Filled the saved login for {origin}. Submit the form to sign in."))
}

/// kite-mcp `new_password` (already approved): a new random password typed into the fields `refs`, then saved as
/// `username`'s login for the tab's site (its saved password replaced, when there is one). The agent is told the
/// site and username only.
pub fn agent_new_password(tab: TabId, refs: &[&str], username: &str, approved_url: &str) -> anyhow::Result<String> {
    anyhow::ensure!(!private::is_private(tab), "no tab {tab}");
    let username = username.trim();
    anyhow::ensure!(!username.is_empty(), "pass the account's username or email");
    let url = tabs::SNAPSHOT.lock().unwrap().iter().find(|t| t.id == tab).map(|t| t.url.clone()).unwrap_or_default();
    let origin = vault::origin_of(&url).ok_or_else(|| anyhow::anyhow!("the tab is not on a web site"))?;
    anyhow::ensure!(vault::origin_of(approved_url).as_deref() == Some(origin.as_str()), "the tab left the site the user approved; ask again");
    // vault_find is not profile scoped, and vault_add creates a default
    // entry. Refuse incompatible writes before even changing the form.
    let profile = crate::profiles::of_tab(tab);
    let existing = store_glue::with(|s| s.vault_find(&origin, username))
        .ok_or_else(|| anyhow::anyhow!("could not check the saved account"))?;
    let same_profile = existing.as_ref().map_or(profile == crate::profiles::DEFAULT, |e| e.profile == profile);
    anyhow::ensure!(same_profile, "account profile mismatch; use verify_in_tab for a manual password change");
    let key = key()?;
    let pw = vault::generate_password();
    // Typed first: nothing is saved for a form that did not take it.
    kite_automation::Page::new(&TabCdp { tab }).fill_new_password(&origin, refs, &pw)?;
    let id = match existing {
        Some(e) => store_glue::with(|s| s.vault_update(&key, e.id, &e.origin, &e.username, Some(&pw), &e.note)).map(|_| e.id),
        None => store_glue::with(|s| s.vault_add(&key, &origin, username, &pw, "")),
    }
    .ok_or_else(|| anyhow::anyhow!("could not save the password in the vault; don't submit the form"))?;
    let site = host(&origin).to_string();
    let notice = format!("Saved a new password for {site}");
    main_thread::run(move || {
        filled(tab, id);
        publish_autofill();
        agent_runner::notice(json!({"text": notice, "kind": "success"}));
    });
    Ok(format!("Typed a new password into {} field(s) and saved it in the vault for {username} on {site}. Submit the form now.", refs.len()))
}

/// Cards filled into each tab (ids): their numbers and CVCs are scrubbed from what agents get of that tab.
static FILLED_CARDS: LazyLock<Mutex<HashMap<TabId, Vec<i64>>>> = LazyLock::new(Default::default);

/// `card_add`: a card the user typed into Kite's card form, saved.
pub fn add_card(card: &kite_store::cards::NewCard) -> anyhow::Result<kite_store::cards::Card> {
    let key = key()?;
    store_glue::with(|s| {
        let id = s.card_add(&key, card)?;
        s.card(id)?.ok_or_else(|| anyhow::anyhow!("the card is gone"))
    })
    .ok_or_else(|| anyhow::anyhow!("could not save the card in the vault"))
}

/// `cards`: the saved cards, one per line, without numbers.
pub fn cards_text() -> anyhow::Result<String> {
    let cards = store_glue::with(|s| s.cards()).unwrap_or_default();
    if cards.is_empty() {
        return Ok("No card is saved. Ask the user to add one with card_add.".into());
    }
    Ok(cards.iter().map(|c| format!("- card {}: \"{}\", {}, expires {}", c.id, c.name, c.label(), c.expires())).collect::<Vec<_>>().join("\n"))
}

/// kite-mcp `autofill_card` (already approved): saved card `id` typed into the checkout fields `fields` (refs).
pub fn agent_fill_card(tab: TabId, id: i64, fields: &Json, approved_url: &str) -> anyhow::Result<String> {
    anyhow::ensure!(!private::is_private(tab), "no tab {tab}");
    let url = tabs::SNAPSHOT.lock().unwrap().iter().find(|t| t.id == tab).map(|t| t.url.clone()).unwrap_or_default();
    let origin = vault::origin_of(&url).ok_or_else(|| anyhow::anyhow!("the tab is not on a web site"))?;
    anyhow::ensure!(vault::origin_of(approved_url).as_deref() == Some(origin.as_str()), "the tab left the site the user approved; ask again");
    let card = store_glue::with(|s| s.card(id)).flatten().ok_or_else(|| anyhow::anyhow!("no card {id}; see cards"))?;
    let key = key()?;
    let secret = store_glue::with(|s| s.card_secret(&key, id)).ok_or_else(|| anyhow::anyhow!("could not open the saved card"))?;
    let months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let month = months[(card.exp_month as usize).clamp(1, 12) - 1];
    let values = |field: &str| -> Vec<String> {
        match field {
            "number" => vec![secret.number.clone()],
            "name" => vec![secret.holder.clone()],
            "expiry" => vec![card.expires()],
            "exp_month" => vec![format!("{:02}", card.exp_month), card.exp_month.to_string(), month.to_string(), month[..3].to_string()],
            "exp_year" => vec![card.exp_year.to_string(), format!("{:02}", card.exp_year % 100)],
            "cvc" => vec![secret.cvc.clone()],
            _ => vec![],
        }
    };
    let refs = fields.as_object().ok_or_else(|| anyhow::anyhow!("fields: give the refs of the card fields"))?;
    anyhow::ensure!(refs.contains_key("number"), "fields: the card number field is needed");
    // Scrubbed (and no screenshots) from the first keystroke on.
    FILLED_CARDS.lock().unwrap().entry(tab).or_default().push(id);
    FILLED_PAGE.lock().unwrap().insert(tab);
    FILLED_AT.lock().unwrap().insert(tab, Instant::now());
    let cdp = TabCdp { tab };
    let page = kite_automation::Page::new(&cdp);
    let mut done = Vec::new();
    for (field, r) in refs {
        let (Some(r), vals) = (r.as_str(), values(field)) else { continue };
        anyhow::ensure!(!vals.is_empty(), "fields: unknown field {field}");
        page.fill_card_field(&origin, r, &vals).map_err(|e| anyhow::anyhow!("{field}: {e:#}"))?;
        done.push(field.as_str());
    }
    store_glue::with(|s| s.card_used(id));
    Ok(format!("Filled card \"{}\" ({}) into: {}. Check the page, then click its pay button.", card.name, card.label(), done.join(", ")))
}

/// `text` with the numbers and CVCs of the cards filled into `tab` masked (a CVC only as a whole run of digits).
fn scrub_cards(tab: TabId, text: String) -> String {
    let ids = FILLED_CARDS.lock().unwrap().get(&tab).cloned().unwrap_or_default();
    if ids.is_empty() {
        return text;
    }
    let Ok(key) = key() else { return "(withheld: Kite could not check this page for saved cards)".into() };
    let mut out = text;
    for id in ids {
        let Some(s) = store_glue::with(|st| st.card_secret(&key, id)) else { continue };
        let grouped: Vec<String> = s.number.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect();
        out = vault::scrub(&out, &[s.number.clone(), grouped.join(" "), grouped.join("-")]);
        out = mask_digit_run(&out, &s.cvc);
    }
    out
}

/// `text` with every run of digits that is exactly `run` masked.
fn mask_digit_run(text: &str, run: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut digits = String::new();
    let flush = |digits: &mut String, out: &mut String| {
        out.push_str(if digits.as_str() == run { vault::MASK } else { digits.as_str() });
        digits.clear();
    };
    for c in text.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            flush(&mut digits, &mut out);
            out.push(c);
        }
    }
    flush(&mut digits, &mut out);
    out
}

/// The details saved from an `ask_form` of `kind` (field key -> value); empty when none or the vault is shut.
pub fn saved_info(kind: &str) -> std::collections::BTreeMap<String, String> {
    let Ok(key) = key() else { return Default::default() };
    store_glue::with(|s| s.vault_info(&key, kind)).flatten().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

/// Save an `ask_form`'s values as the details of `kind`, merged over what was saved (a form without a field keeps it).
pub fn save_info(kind: &str, values: &std::collections::BTreeMap<String, String>) -> anyhow::Result<()> {
    let key = key()?;
    let mut all = saved_info(kind);
    all.extend(values.clone());
    store_glue::with(|s| s.vault_info_save(&key, kind, &serde_json::to_string(&all)?)).ok_or_else(|| anyhow::anyhow!("could not save to the vault"))
}

/// `sms_codes`: incoming text messages of the last `minutes` with a one-time code, one per line.
pub fn sms_codes(minutes: i64) -> anyhow::Result<String> {
    let db = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Library/Messages/chat.db");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let found = kite_store::messages::recent_codes(&db, now - minutes * 60)?;
    if found.is_empty() {
        return Ok(format!("No text message with a code in the last {minutes} minutes."));
    }
    let lines: Vec<String> = found.iter().map(|m| format!("- {} s ago, from {}: {}", now - m.at, m.from, m.text)).collect();
    Ok(lines.join("\n"))
}

/// The username the agent's `autofill` would fill on `url`, for its approval card.
pub fn username_for(url: &str, profile: &str) -> Option<String> {
    agent_login(&vault::origin_of(url)?, profile).map(|e| e.username)
}

/// Whether a saved password can be on a page of `url`: its site has a saved login, or one was filled there.
pub fn guarded(url: &str) -> bool {
    let Some(origin) = vault::origin_of(url) else { return false };
    !store_glue::with(|s| s.vault_matching(&origin)).unwrap_or_default().is_empty()
}

/// Whether a saved login was filled into the tab in the last 5 s (Agent Activity hides its frames meanwhile).
pub fn just_filled(tab: TabId) -> bool {
    FILLED_AT.lock().unwrap().get(&tab).is_some_and(|at| at.elapsed() < HIDE_CAST)
}

/// Whether the tab's current page had a saved login filled in.
pub fn filled_page(tab: TabId) -> bool {
    FILLED_PAGE.lock().unwrap().contains(&tab)
}

/// `text` with the saved passwords of the tab's site, and every one filled since Kite started, masked. When they
/// cannot be read, nothing of the page is returned.
pub fn scrub(tab: TabId, text: String) -> String {
    let url = tabs::SNAPSHOT.lock().unwrap().iter().find(|t| t.id == tab).map(|t| t.url.clone()).unwrap_or_default();
    scrub_cards(tab, scrub_url(&url, text))
}

/// `scrub` for text from a page of `url` that is no tab now (awareness captures, `history_read`).
pub fn scrub_url(url: &str, text: String) -> String {
    let mut ids: Vec<i64> = FILLED.lock().unwrap().clone();
    if let Some(origin) = vault::origin_of(url) {
        ids.extend(store_glue::with(|s| s.vault_matching(&origin)).unwrap_or_default().iter().map(|e| e.id));
    }
    if ids.is_empty() {
        return text;
    }
    let mut secrets = Vec::new();
    for id in ids {
        // A deleted entry has nothing left to hide.
        if store_glue::with(|s| s.vault_entry(id)).flatten().is_none() {
            continue;
        }
        match secret(id) {
            Ok(s) => secrets.push(s),
            Err(_) => return "(withheld: Kite could not check this page for saved passwords)".into(),
        }
    }
    vault::scrub(&text, &secrets)
}

// ---------------------------------------------------------------- Settings › Passwords

/// `kite.passwords`: { entries, never, touch_id }. No secret.
fn publish_list() {
    let entries = store_glue::with(|s| s.vault_entries()).unwrap_or_default();
    let entries: Vec<Json> = entries
        .iter()
        .map(|e| {
            json!({"id": e.id, "origin": e.origin, "username": e.username, "note": e.note, "created": e.created,
                   "updated": e.updated, "last_used": e.last_used})
        })
        .collect();
    let never = store_glue::with(|s| s.vault_never()).unwrap_or_default();
    pages::publish("kite.passwords", json!({"entries": entries, "never": never, "touch_id": touch_id(), "secure": secure::summaries()}));
}

/// `password_reveal` id: after Touch ID, `kite.password_revealed` = { id, secret } for 30 s.
fn reveal(id: i64) {
    let Some(entry) = store_glue::with(|s| s.vault_entry(id)).flatten() else { return };
    authenticate(&format!("show your password for {}", host(&entry.origin)), move || {
        let Ok(pw) = secret(id) else { return };
        let token = {
            let mut t = REVEAL.lock().unwrap();
            *t += 1;
            *t
        };
        pages::publish("kite.password_revealed", json!({"id": id, "secret": pw}));
        crate::engine::run_after(REVEAL_FOR, move || {
            if *REVEAL.lock().unwrap() == token {
                hide();
            }
        });
    });
}

fn hide() {
    *REVEAL.lock().unwrap() += 1;
    pages::publish("kite.password_revealed", Json::Null);
}

/// `password_save` { id?, origin, username, password?, note? }: a new login (password needed) or an edit (no
/// password: keep it).
fn save(v: &Json) {
    let Some(origin) = v["origin"].as_str().and_then(vault::saved_origin) else {
        agent_runner::notice(json!({"text": "That is not a web address", "kind": "error"}));
        return;
    };
    let username = v["username"].as_str().unwrap_or("").trim().to_string();
    let password = v["password"].as_str().filter(|p| !p.is_empty());
    let note = v["note"].as_str().unwrap_or("");
    let Ok(key) = key() else {
        agent_runner::notice(json!({"text": "Kite could not reach its key in the Keychain", "kind": "error"}));
        return;
    };
    let ok = match (v["id"].as_i64(), password) {
        (Some(id), pw) => store_glue::with(|s| s.vault_update(&key, id, &origin, &username, pw, note)).is_some(),
        (None, Some(pw)) => store_glue::with(|s| s.vault_add(&key, &origin, &username, pw, note)).is_some(),
        (None, None) => false,
    };
    if ok {
        hide();
    }
    publish_list();
    publish_autofill();
}

/// NSOpenPanel for one file (main thread).
fn choose_file() -> Option<std::path::PathBuf> {
    use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
    let mtm = objc2::MainThreadMarker::new().unwrap();
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(false);
    panel.setCanChooseFiles(true);
    panel.setAllowsMultipleSelection(false);
    panel.setMessage(Some(&objc2_foundation::NSString::from_str("Choose a password export (CSV) from Chrome, Edge or Brave")));
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    Some(std::path::PathBuf::from(panel.URL()?.path()?.to_string()))
}

fn imported(added: usize, updated: usize, from: &str) {
    let text = format!("Imported {added} new and {updated} updated logins from {from}");
    agent_runner::notice(json!({"text": text, "kind": "success"}));
    publish_list();
    publish_autofill();
}

/// `passwords_import_csv`: a Chrome-format CSV picked by the user.
fn import_csv() {
    let Some(path) = choose_file() else { return };
    let result = (|| -> anyhow::Result<(usize, usize)> {
        let text = std::fs::read_to_string(&path).map_err(|_| anyhow::anyhow!("could not read that file as text"))?;
        let logins = vault::parse_chrome_csv(&text)?;
        let key = key()?;
        store_glue::with_mut(|s| s.vault_import(&key, &logins)).ok_or_else(|| anyhow::anyhow!("could not save them"))
    })();
    match result {
        Ok((a, u)) => imported(a, u, "the file"),
        Err(e) => agent_runner::notice(json!({"text": format!("Passwords not imported: {e:#}"), "kind": "error"})),
    }
}

/// `passwords_import_browser` {from}: a Chromium-family browser's saved passwords (every profile), decrypted with
/// its Keychain password (macOS asks the user once), as cookies_import does.
fn import_browser(from: &str) {
    let Some(&(id, name, _)) = crate::library::BROWSERS.iter().find(|b| b.0 == from) else { return };
    std::thread::spawn(move || {
        let result = crate::cookies_import::keychain_password(id, name).and_then(|password| import_logins(id, &password));
        main_thread::run(move || match result {
            Ok((a, u)) => imported(a, u, name),
            Err(e) => agent_runner::notice(json!({"text": format!("Could not import passwords from {name}: {e:#}"), "kind": "error"})),
        });
    });
}

/// Every profile's `Login Data` of browser `id` into the vault (a worker thread). Returns (added, updated); the
/// lists are published again on the main thread.
pub(crate) fn import_logins(id: &str, password: &str) -> anyhow::Result<(usize, usize)> {
    let mut all = Vec::new();
    for dir in crate::library::profiles(id) {
        let file = dir.join("Login Data");
        if file.exists() {
            all.extend(vault::read_chrome_logins(&file, password)?);
        }
    }
    let key = key()?;
    let done = store_glue::with_mut(|s| s.vault_import(&key, &all)).ok_or_else(|| anyhow::anyhow!("could not save them"))?;
    main_thread::run(|| {
        publish_list();
        publish_autofill();
    });
    Ok(done)
}

/// One Chromium profile's `Login Data` into the vault, tagged with Kite profile `profile` (a worker thread).
/// Returns how many were added or updated.
pub(crate) fn import_profile_logins(file: &std::path::Path, password: &str, profile: &str) -> anyhow::Result<usize> {
    let logins = vault::read_chrome_logins(file, password)?;
    let key = key()?;
    let (added, updated) =
        store_glue::with_mut(|s| s.vault_import_in(&key, &logins, profile)).ok_or_else(|| anyhow::anyhow!("could not save them"))?;
    main_thread::run(|| {
        publish_list();
        publish_autofill();
    });
    Ok(added + updated)
}

/// `passwords_export` (the UI confirmed): Touch ID, then a save panel; the CSV is written owner-only.
fn export() {
    authenticate("export your saved passwords", || {
        use objc2_app_kit::{NSModalResponseOK, NSSavePanel};
        let mtm = objc2::MainThreadMarker::new().unwrap();
        let panel = NSSavePanel::savePanel(mtm);
        panel.setNameFieldStringValue(&objc2_foundation::NSString::from_str("Kite Passwords.csv"));
        if panel.runModal() != NSModalResponseOK {
            return;
        }
        let Some(path) = panel.URL().and_then(|u| u.path()).map(|p| std::path::PathBuf::from(p.to_string())) else { return };
        let result = (|| -> anyhow::Result<usize> {
            let key = key()?;
            let entries = store_glue::with(|s| s.vault_entries()).unwrap_or_default();
            let mut rows = Vec::new();
            for e in entries {
                let pw = store_glue::with(|s| s.vault_secret(&key, e.id)).ok_or_else(|| anyhow::anyhow!("a saved password does not open"))?;
                rows.push((e, pw));
            }
            use std::io::Write;
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&path)?;
            f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
            f.write_all(vault::export_csv(&rows).as_bytes())?;
            Ok(rows.len())
        })();
        match result {
            Ok(n) => agent_runner::notice(json!({"text": format!("Exported {n} logins. The file is not encrypted: delete it when done."), "kind": "success"})),
            Err(e) => agent_runner::notice(json!({"text": format!("Passwords not exported: {e:#}"), "kind": "error"})),
        }
    });
}

// ---------------------------------------------------------------- actions

pub const ACTIONS: &[&str] = &[
    "autofill_fill",
    "save_login_answer",
    "passwords_refresh",
    "secure_credential_replace",
    "secure_credential_delete",
    "password_reveal",
    "password_hide",
    "password_save",
    "password_delete",
    "passwords_import_csv",
    "passwords_import_browser",
    "passwords_export",
    "set_autofill_touch_id",
    "password_never_remove",
];

pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| invoke(name, &arg));
    }
    publish_list();
    pages::publish("kite.autofill", json!([]));
    pages::publish("kite.save_login", Json::Null);
    pages::publish("kite.password_revealed", Json::Null);
}

pub(crate) fn invoke(name: &str, arg: &Value) {
    let v: Json = serde_json::from_str(&arg.to_json()).unwrap_or(Json::Null);
    match name {
        "autofill_fill" => {
            if let (Some(tab), Some(id)) = (v["tab"].as_u64(), v["id"].as_i64()) {
                fill(tab, id);
            }
        }
        "save_login_answer" => answer(v.as_str().unwrap_or("")),
        "passwords_refresh" => publish_list(),
        "secure_credential_replace" => secure::manage(&v, true),
        "secure_credential_delete" => secure::manage(&v, false),
        "password_reveal" => v.as_i64().into_iter().for_each(reveal),
        "password_hide" => hide(),
        "password_save" => save(&v),
        "password_delete" => {
            if let Some(id) = v.as_i64() {
                store_glue::with(|s| s.vault_delete(id));
                hide();
                publish_list();
                publish_autofill();
            }
        }
        "passwords_import_csv" => import_csv(),
        "passwords_import_browser" => import_browser(v["from"].as_str().unwrap_or("")),
        "passwords_export" => export(),
        "set_autofill_touch_id" => {
            // Turning the check off needs the check.
            if v == json!(false) {
                authenticate("stop asking before filling passwords", || {
                    crate::prefs::set("autofill_touch_id", json!(false));
                    publish_list();
                });
            } else {
                crate::prefs::set("autofill_touch_id", json!(true));
                publish_list();
            }
        }
        "password_never_remove" => {
            if let Some(origin) = v.as_str() {
                store_glue::with(|s| s.vault_never_remove(origin));
                publish_list();
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cvc_is_masked_only_as_a_whole_run_of_digits() {
        assert_eq!(mask_digit_run("CVC 123, total 1234 or 123.", "123"), "CVC ••••, total 1234 or ••••.");
    }

    /// The Keychain item is made once and read back the same; a test service, deleted after (never the user's).
    #[test]
    fn keychain_key_made_once() {
        let service = format!("Kite Vault Key Test {}", std::process::id());
        let _ = passwords::delete_generic_password(&service, ACCOUNT);
        let first = keychain_key(&service).unwrap();
        let again = keychain_key(&service).unwrap();
        passwords::delete_generic_password(&service, ACCOUNT).unwrap();
        assert_eq!(first, again);
        assert_ne!(first, [0u8; 32]);
    }
}
