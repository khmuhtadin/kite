//! User-mediated private input. MCP and the chat card carry only capabilities and
//! status. Values move from native UI to a single worker to one bound destination;
//! none is a question answer, action argument, transcript, log, or chat event.
mod native;
mod state;

use crate::{
    agent_runner, approvals, main_thread, profiles,
    providers::{self, CheckStatus},
    secure_target::{self, FieldKind, Target},
    vault::{self, CredentialKind},
};
use kite_mcp::{SecureRequest, SecureStatus as Status};
use native::{choose, Accessory, Choice};
use state::Session;
pub(crate) use state::{cancel, foreground, offer_code, pending, respond, set_foreground};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

type Secret = zeroize::Zeroizing<String>;
type Outcome<T> = Result<T, Status>;

/// Shared with the last-mile CEF dispatch. Checking revocation never waits on
/// a broker mutex held by the worker, nor does it enter the tab model.
#[derive(Clone)]
pub(crate) struct Guard {
    chat: i64,
    profile: String,
    revoked: Arc<AtomicBool>,
    deadline: Instant,
}

impl Guard {
    fn current(&self) -> bool {
        !self.remaining().is_zero()
    }

    /// Bound the renderer as well as the native dispatch. An elapsed or revoked
    /// request cannot be revived by a delayed CEF message.
    pub(crate) fn remaining(&self) -> Duration {
        if self.revoked.load(Ordering::SeqCst) {
            Duration::ZERO
        } else {
            self.deadline.saturating_duration_since(Instant::now())
        }
    }

    pub(crate) fn live(&self) -> bool {
        // A chat switch can revoke this guard during any of the policy lookups.
        self.current() && allowed(self.chat) && profiles::of_chat(self.chat) == self.profile && self.current()
    }

    fn revoke(&self) {
        self.revoked.store(true, Ordering::SeqCst);
    }
}

fn publish() {
    main_thread::run(agent_runner::publish);
}

fn valid(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 4096
        && !s.chars().any(char::is_control)
        && !((4..=10).contains(&s.trim().len()) && s.trim().bytes().all(|c| c.is_ascii_digit()))
}

/// Settings only. Main-thread, fixed native labels supplied by the Vault. No
/// reveal, copy, or pre-filled value, including when replacing an item.
pub(crate) fn prompt_secret(title: &str, message: &str, action: &str) -> Option<Secret> {
    let _exclusive = secure_target::exclusive_ui().ok()?;
    approvals::ensure_secure_input_allowed().ok()?;
    let value = choose(None, title, message, &[action], Accessory::Input)?.secret;
    approvals::ensure_secure_input_allowed().ok()?;
    value
}

pub(crate) fn confirm(title: &str, message: &str, action: &str) -> bool {
    let Ok(_exclusive) = secure_target::exclusive_ui() else {
        return false;
    };
    choose(None, title, message, &[action], Accessory::None).is_some()
}

fn allowed(chat: i64) -> bool {
    approvals::ensure_secure_input_allowed().is_ok()
        && std::env::var_os("KITE_DEBUG").is_none()
        && std::env::var_os("KITE_DATA_DIR").is_none()
        && !kite_mcp::capabilities::hidden("secure_input")
        && agent_runner::secure_chat_allowed(chat)
}

impl Session {
    fn check(&self) -> Outcome<()> {
        if self.guard.revoked.load(Ordering::SeqCst) {
            Err(Status::Cancelled)
        } else if !self.guard.current() {
            Err(Status::Expired)
        } else if !self.guard.live() {
            Err(Status::Unavailable)
        } else {
            Ok(())
        }
    }

    fn wait<T>(&self, rx: mpsc::Receiver<T>, still_bound: impl Fn() -> bool) -> Outcome<T> {
        loop {
            self.check()?;
            if !still_bound() {
                return Err(Status::Unavailable);
            }
            match rx.recv_timeout(Duration::from_millis(300)) {
                Ok(v) => {
                    self.check()?;
                    return Ok(v);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => (),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Status::Cancelled),
            }
        }
    }

    fn prompt(&self, prompt: impl FnOnce(&Guard) -> Option<Choice> + Send + 'static) -> Outcome<Choice> {
        self.check()?;
        let guard = self.guard.clone();
        let chat = self.chat;
        let (tx, rx) = mpsc::channel();
        main_thread::run(move || {
            let answer = if guard.live() && agent_runner::open_id() == Some(chat) {
                prompt(&guard)
            } else {
                None
            };
            let _ = tx.send(answer);
        });
        self.wait(rx, || true)?.ok_or(Status::Cancelled)
    }

    fn destination(&self, target: &Target) -> Outcome<()> {
        self.check()?;
        if target.live()
            && target.profile() == self.profile
            && vault::credential_origin(target.origin()).as_deref() == Some(target.origin())
        {
            Ok(())
        } else {
            Err(Status::Unavailable)
        }
    }

    fn provider(&self, provider: &str) -> Outcome<Status> {
        let _exclusive = secure_target::exclusive_ui().map_err(|_| Status::Unavailable)?;
        if kite_mcp::capabilities::hidden("request") {
            return Err(Status::Unavailable);
        }
        let check = providers::prepare_check(provider).ok_or(Status::Unavailable)?;
        let body = format!(
            "{} · configuration {}\n{} {}\n\nCheck sends the key once to this endpoint. Save replaces this provider’s key in Keychain. Save only sends nothing. Check & save replaces it only if the endpoint accepts the request.",
            check.provider_id(), check.version(), check.method(), check.endpoint()
        );
        self.wait(self.ready(), || true)?;
        let choice = self.prompt(move |g| {
            choose(
                Some(g),
                "Kite · Provider API key",
                &body,
                &["Check once", "Save only", "Check & save"],
                Accessory::Input,
            )
        })?;
        let value = choice.secret.ok_or(Status::Failed)?;
        self.committing();
        self.check()?;
        // The connector invokes this immediately before transport and again
        // after acquiring the registration for a possible Keychain write.
        let live = || !kite_mcp::capabilities::hidden("request") && self.guard.live();
        let status = match choice.action {
            0 => check.execute(&value, false, live),
            1 => check.save_only(&value, live),
            2 => check.execute(&value, true, live),
            _ => return Err(Status::Cancelled),
        };
        Ok(match status {
            CheckStatus::Verified => Status::Verified,
            CheckStatus::Saved => Status::Saved,
            CheckStatus::Expired => Status::Expired,
            CheckStatus::Changed | CheckStatus::Unavailable => {
                self.check()?;
                Status::Unavailable
            }
            CheckStatus::Rejected | CheckStatus::SaveFailed => Status::Failed,
        })
    }

    fn credential(&self, target: Target, kind: CredentialKind, scope: String) -> Outcome<Status> {
        let matches = vault::credentials(target.profile(), target.origin(), kind).map_err(|_| Status::Unavailable)?;
        if !matches.is_empty() {
            let labels: Vec<_> = matches
                .iter()
                .map(|c| format!("{} · version {}", c.label, c.version))
                .collect();
            let body = format!("{scope}\n\nUsing a saved item requires Mac authentication. Kite fills this field and won’t click Submit. The website may submit as soon as the field is filled.");
            let choice = self.prompt(move |g| {
                choose(
                    Some(g),
                    "Kite · Choose a Vault item",
                    &body,
                    &["Use selected", "Enter new"],
                    Accessory::Picker(&labels),
                )
            })?;
            if choice.action == 0 {
                let item = matches
                    .get(choice.selected.ok_or(Status::Cancelled)?)
                    .ok_or(Status::Cancelled)?;
                self.destination(&target)?;
                if item.profile != target.profile() || item.origin != target.origin() || item.kind != kind {
                    return Err(Status::Unavailable);
                }
                vault::credential_use(item, |value| {
                    self.committing();
                    anyhow::ensure!(self.destination(&target).is_ok(), "private request ended");
                    secure_target::insert(target, value, self.guard.clone())
                })
                .map_err(|_| Status::Failed)?;
                return Ok(Status::Filled);
            }
        }
        self.destination(&target)?;
        let body = format!("{scope}\n\nUse once fills without saving. Save only creates a new Kite Vault item without filling. Filling shares the value with this website. Kite won’t click Submit. The website may submit as soon as the field is filled. Never enter a verification code here.");
        let choice = self.prompt(move |g| {
            choose(
                Some(g),
                "Kite · Private input",
                &body,
                &["Use once", "Save only", "Save & fill"],
                Accessory::Input,
            )
        })?;
        let value = choice.secret.ok_or(Status::Failed)?;
        self.destination(&target)?;
        if !secure_target::revalidate(&target) {
            return Err(Status::Unavailable);
        }
        self.committing();
        self.destination(&target)?;
        let save = matches!(choice.action, 1 | 2);
        if save {
            if vault::credential_save(&target, kind, &value, &self.guard).is_err() {
                self.destination(&target)?;
                return Err(Status::Failed);
            }
            if choice.action == 1 {
                return Ok(Status::Saved);
            }
        }
        if !matches!(choice.action, 0 | 2) {
            return Err(Status::Cancelled);
        }
        let filled = self.destination(&target).is_ok() && secure_target::insert(target, &value, self.guard.clone()).is_ok();
        Ok(match (save, filled) {
            (true, true) => Status::SavedAndFilled,
            (true, false) => Status::SavedNotFilled,
            (false, true) => Status::Filled,
            (false, false) => Status::Failed,
        })
    }

    fn gmail(&self, target: Target, scope: String) -> Outcome<Status> {
        let body = format!("{scope}\n\nOpen a protected Gmail tab in this profile. Check the account. Open one message from Inbox or All Mail, select just 6–8 digits, then right-click → Use selected sign-in code once… Kite won’t scan your inbox or save the code. You’ll confirm before filling.");
        self.prompt(move |g| choose(Some(g), "Kite · Select a code", &body, &["Open Gmail"], Accessory::None))?;
        self.destination(&target)?;
        let source = secure_target::open_gmail(&target).map_err(|_| Status::Unavailable)?;
        if source.profile() != self.profile || source.origin() != "https://mail.google.com" || source.tab() == target.tab() {
            return Err(Status::Unavailable);
        }
        let code = self.wait(self.selecting(source.tab()), || source.open() && target.live())?;
        if !source.live() {
            return Err(Status::Unavailable);
        }
        let body = format!("{scope}\n\nFrom your selected message at {} · tab {}.\nOnly continue if the account and website match. The Gmail tab will close. Kite won’t save the code or click Submit. The website may submit as soon as the field is filled.", source.origin(), source.tab());
        self.prompt(move |g| {
            choose(
                Some(g),
                "Kite · Fill the selected code?",
                &body,
                &["Fill once"],
                Accessory::None,
            )
        })?;
        self.committing();
        self.destination(&target)?;
        if !source.live() {
            return Err(Status::Unavailable);
        }
        secure_target::insert(target, &code, self.guard.clone()).map_err(|_| Status::Failed)?;
        Ok(Status::Filled)
    }

    fn website(&self, tab: u64, kind: FieldKind) -> Outcome<Status> {
        let target = secure_target::pin(tab, kind).map_err(|_| Status::Unavailable)?;
        self.destination(&target)?;
        if target.tab() != tab
            || self.profile.is_empty()
            || !self
                .profile
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        {
            return Err(Status::Unavailable);
        }
        let field = match kind {
            FieldKind::Password => "Password",
            FieldKind::ApiKey => "API key",
            FieldKind::Otp => "One-time code",
        };
        let scope = format!(
            "{}\nProfile {} · tab {}\nFocused field: {}",
            target.origin(),
            target.profile(),
            target.tab(),
            field
        );
        self.wait(self.ready(), || target.live())?;
        self.destination(&target)?;
        match kind {
            FieldKind::Password => self.credential(target, CredentialKind::Password, scope),
            FieldKind::ApiKey => self.credential(target, CredentialKind::ApiKey, scope),
            FieldKind::Otp => self.gmail(target, scope),
        }
    }
}

/// Called on an authenticated, in-app MCP worker. Fail closed, never forward
/// system diagnostics to either the agent or the transcript.
pub(crate) fn run(chat: i64, request: SecureRequest) -> Status {
    if objc2::MainThreadMarker::new().is_some() {
        return Status::Unavailable;
    }
    if !allowed(chat) {
        main_thread::run(move || {
            if agent_runner::open_id() == Some(chat) {
                agent_runner::notice(
                    serde_json::json!({"text":"Private input needs one personal chat in Guard mode. After Full Access, turn it off and restart Kite."}),
                );
            }
        });
        return Status::Unavailable;
    }
    let Some(s) = Session::begin(chat, profiles::of_chat(chat)) else {
        return Status::Unavailable;
    };
    publish();
    let result = match request {
        SecureRequest::ProviderKey(p) => s.provider(p),
        SecureRequest::Password(tab) => s.website(tab, FieldKind::Password),
        SecureRequest::ApiKey(tab) => s.website(tab, FieldKind::ApiKey),
        SecureRequest::Otp(tab) => s.website(tab, FieldKind::Otp),
    };
    drop(s);
    let status = result.unwrap_or_else(|status| status);
    let message = match status {
        Status::Unavailable => "Private input unavailable. Use Guard mode, one personal chat and a fresh supported field without extensions, or complete this step manually.",
        Status::Expired => "Private input expired. No further action will be taken.",
        Status::SavedNotFilled => "Saved in Kite Vault but not filled. Check the destination before continuing.",
        Status::Failed => "Private input didn’t complete. Check the destination and authentication.",
        Status::Filled => "Filled the selected field. Check the website before continuing.",
        Status::SavedAndFilled => "Saved in Kite Vault and filled. Check the website before continuing.",
        Status::Saved => "Saved privately.",
        Status::Verified => "The provider endpoint accepted the request.",
        Status::Cancelled => return status,
    };
    main_thread::run(move || agent_runner::notice(serde_json::json!({"text":message})));
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_input_is_bounded_and_never_accepts_short_numeric_codes() {
        assert!(valid("synthetic fixture"));
        for value in ["", "  ", "000000", " 000000 ", "x\t", &"a".repeat(4097)] {
            assert!(!valid(value));
        }
    }
}
