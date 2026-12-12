//! Trusted input only. The caller pins the live tab, frame, field and origin;
//! this layer pins the selected vault item, revision and profile incarnation.
//! Neither Keychain material nor secure field values go through Luau or MCP.
use super::{agent_runner, main_thread, passwords, store_glue, ACCOUNT, NOT_FOUND};
use crate::{
    secure_input::Guard,
    secure_target::{self, Target},
};
use anyhow::{ensure, Context};
use block2::RcBlock;
use kite_store::vault::credentials::CredentialKey;
pub(crate) use kite_store::vault::credentials::{credential_origin, Credential, CredentialKind};
use objc2::{
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool},
};
use serde_json::{json, Value as Json};
use std::{
    sync::{Mutex, MutexGuard},
    time::Duration,
};

const SERVICE: &str = "Kite Secure Input v1";
static ACTIVE: Mutex<()> = Mutex::new(());

/// Never block the main thread or race another use, replacement or deletion.
/// This mutex is independent of the store/CEF locks. A nested request fails.
fn begin() -> anyhow::Result<MutexGuard<'static, ()>> {
    ensure!(objc2::MainThreadMarker::new().is_none(), "secure vault needs a worker");
    ensure!(std::env::var_os("KITE_DATA_DIR").is_none(), "secure vault unavailable in test folders");
    crate::approvals::ensure_secure_input_allowed()?;
    ACTIVE.try_lock().map_err(|_| anyhow::anyhow!("secure vault busy"))
}

/// Unlike the legacy login vault, no file fallback and no process-wide key cache.
/// Only a first save may create a key; never strand old items by silently rekeying.
fn key(create: Option<&dyn Fn() -> bool>) -> anyhow::Result<CredentialKey> {
    match passwords::get_generic_password(SERVICE, ACCOUNT) {
        Ok(bytes) => CredentialKey::from_keychain(bytes),
        Err(e) if e.code() == NOT_FOUND => {
            let live = create.context("secure vault key unavailable")?;
            ensure!(inventory()?.is_empty(), "restore the secure vault key first");
            let new = CredentialKey::new()?;
            ensure!(live(), "private request ended");
            passwords::set_generic_password(SERVICE, ACCOUNT, new.keychain_bytes())
                .map_err(|_| anyhow::anyhow!("could not save secure vault key"))?;
            Ok(new)
        }
        Err(_) => anyhow::bail!("secure vault key unavailable"),
    }
}

/// Fresh device-owner authentication regardless of Autofill or session grants.
/// The reply cannot perform an action: cancellation, failure or timeout is final.
fn authenticate(action: &str, item: &Credential) -> anyhow::Result<()> {
    let reason = format!("{action} {} for {} (profile {}, version {})", item.label, item.origin, item.profile, item.version);
    let authenticated = objc2::rc::autoreleasepool(|_| {
        let Some(class) = AnyClass::get(c"LAContext") else { return false };
        let context: Retained<AnyObject> = unsafe { msg_send![class, new] };
        let reason = objc2_foundation::NSString::from_str(&reason);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let reply = RcBlock::new(move |ok: Bool, _error: *mut AnyObject| {
            let _ = tx.try_send(ok.as_bool());
        });
        let _: () = unsafe { msg_send![&context, evaluatePolicy: 2isize, localizedReason: &*reason, reply: &*reply] };
        let granted = rx.recv_timeout(Duration::from_secs(60)).unwrap_or(false);
        let _: () = unsafe { msg_send![&context, invalidate] };
        granted
    });
    ensure!(authenticated, "secure action cancelled");
    crate::approvals::ensure_secure_input_allowed()?;
    Ok(())
}

fn inventory() -> anyhow::Result<Vec<Credential>> {
    store_glue::with(|s| s.credentials(None)).context("secure inventory unavailable")
}

fn current_profile(item: &Credential) -> bool {
    crate::profiles::credential_generation(&item.profile, false).ok().flatten().is_some_and(|g| item.belongs_to(&g))
}

pub(crate) fn credentials(profile: &str, origin: &str, kind: CredentialKind) -> anyhow::Result<Vec<Credential>> {
    crate::approvals::ensure_secure_input_allowed()?;
    let Some(generation) = crate::profiles::credential_generation(profile, false)? else { return Ok(vec![]) };
    store_glue::with(|s| s.credentials(Some((profile, &generation, origin, kind)))).context("secure inventory unavailable")
}

/// Called only for a fresh value after an explicit Save choice in native UI.
pub(crate) fn credential_save(target: &Target, kind: CredentialKind, value: &str, guard: &Guard) -> anyhow::Result<Credential> {
    let _guard = begin()?;
    let profile = target.profile();
    let origin = target.origin();
    ensure!(credential_origin(origin).as_deref() == Some(origin), "secure vault needs an HTTPS origin");
    let generation = crate::profiles::credential_generation(profile, true)?.context("profile unavailable")?;
    let key = key(Some(&|| guard.live() && target.live()))?;
    // Keychain access can block for longer than the approval. Recheck the
    // pinned document and field, not just the website or the profile name.
    ensure!(guard.live() && secure_target::revalidate(target) && guard.live(), "private request ended");
    let item = store_glue::with(|s| {
        // Guard::live also reads the store. Don't recurse into its lock; recheck
        // cancellation, deadline and the tab lease after acquiring it.
        crate::approvals::ensure_secure_input_allowed()?;
        ensure!(crate::profiles::credential_generation(profile, false)?.as_ref() == Some(&generation), "profile changed");
        ensure!(target.live() && !guard.remaining().is_zero(), "private request ended");
        s.credential_add(&key, profile, &generation, origin, kind, value)
    })
    .context("secure value not saved")?;
    main_thread::run(super::publish_list);
    Ok(item)
}

pub(crate) fn credential_use(approved: &Credential, consume: impl FnOnce(&str) -> anyhow::Result<()>) -> anyhow::Result<()> {
    let _guard = begin()?;
    ensure!(current_profile(approved), "profile unavailable");
    authenticate("Use", approved)?;
    let key = key(None)?;
    crate::approvals::ensure_secure_input_allowed()?;
    ensure!(current_profile(approved), "profile changed");
    // Read only after authentication, targeting the revision the user saw.
    let sealed = store_glue::with(|s| s.credential_sealed(approved)).context("secure item changed")?;
    sealed.use_once(&key, |text| {
        crate::approvals::ensure_secure_input_allowed()?;
        ensure!(current_profile(approved), "profile changed");
        consume(text)
    })
}

fn credential_replace(approved: &Credential, value: &str) -> anyhow::Result<()> {
    let _guard = begin()?;
    authenticate("Replace", approved)?;
    let key = key(None)?;
    crate::approvals::ensure_secure_input_allowed()?;
    ensure!(current_profile(approved), "profile unavailable");
    store_glue::with(|s| s.credential_replace(&key, approved, value)).context("secure value not replaced")?;
    Ok(())
}

fn credential_delete(approved: &Credential) -> anyhow::Result<()> {
    let _guard = begin()?;
    authenticate("Delete", approved)?;
    // Explicit deletion is also available for archived (deleted) profiles.
    store_glue::with(|s| s.credential_delete(approved)).context("secure value not removed")
}

/// Settings receives only generated display metadata. Never expose a reveal,
/// copy, export or plaintext action to script code.
pub(super) fn summaries() -> Vec<Json> {
    inventory()
        .unwrap_or_default()
        .into_iter()
        .map(|c| {
            json!({"id": c.id, "version": c.version, "label": c.label, "origin": c.origin,
            "profile": c.profile, "archived": !current_profile(&c)})
        })
        .collect()
}

pub(super) fn manage(args: &Json, replace: bool) {
    let (Some(id), Some(version)) = (args["id"].as_str(), args["version"].as_i64()) else { return };
    let Some(item) = inventory().ok().and_then(|v| v.into_iter().find(|e| e.id == id && e.version == version)) else {
        agent_runner::notice(json!({"text": "Secure item changed. Choose it again.", "kind": "error"}));
        super::publish_list();
        return;
    };
    main_thread::run(move || {
        if crate::approvals::ensure_secure_input_allowed().is_err() || std::env::var_os("KITE_DATA_DIR").is_some() {
            agent_runner::notice(json!({"text":"Secure input needs a regular Kite session in Guard mode.", "kind":"error"}));
            return;
        }
        let scope = format!("{}\n{} · Profile {} · Version {}", item.label, item.origin, item.profile, item.version);
        let replacement = if replace {
            if !current_profile(&item) {
                super::publish_list();
                return;
            }
            let message =
                format!("{scope}\n\nThis only changes the value stored in Kite, not on the website. Never enter a verification code.");
            let Some(value) = crate::secure_input::prompt_secret("Replace saved value", &message, "Replace") else { return };
            Some(value)
        } else {
            let message = format!("{scope}\n\nThis removes the saved value from Kite. It does not revoke it on the website.");
            if !crate::secure_input::confirm("Delete saved value?", &message, "Delete") {
                return;
            }
            None
        };
        std::thread::spawn(move || {
            let result = match replacement {
                Some(value) => credential_replace(&item, &value),
                None => credential_delete(&item),
            };
            main_thread::run(move || {
                super::publish_list();
                let notice = match result {
                    Ok(()) if replace => json!({"text":"Saved value replaced in Kite", "kind":"success"}),
                    Ok(()) => json!({"text":"Saved value removed from Kite", "kind":"success"}),
                    Err(_) => json!({"text":"No change to the secure vault. Check authentication and try again.", "kind":"error"}),
                };
                agent_runner::notice(notice);
            });
        });
    });
}
