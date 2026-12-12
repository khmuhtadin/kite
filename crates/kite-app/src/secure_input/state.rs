//! One short-lived request for the entire app. Only the worker owns receivers.
//! The pending slot has control senders, a revocation flag, and public metadata.
//! A chat answer cannot impersonate a native choice or a Gmail selection.
use super::{Guard, Secret};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{json, Value};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

enum Phase {
    Preparing,
    Ready(mpsc::Sender<()>),
    Working,
    Selecting { tab: u64, selected: mpsc::Sender<Secret> },
    Committing,
}

struct Pending {
    id: String,
    chat: i64,
    guard: Guard,
    phase: Phase,
}

// Foreground identity and registration share a lock: an old worker that
// passed its first policy check cannot register behind a chat switch.
struct Slot {
    foreground: Option<i64>,
    request: Option<Pending>,
}

impl Slot {
    fn route(&mut self, next: Option<i64>) {
        if let Some(p) = self.request.as_ref().filter(|p| Some(p.chat) != next) {
            // Includes an in-flight native prompt or a pending commit. Leave
            // ownership with the old worker until it unwinds and releases.
            p.guard.revoke();
        }
        self.foreground = next;
    }

    fn register(&mut self, pending: Pending) -> bool {
        if self.foreground != Some(pending.chat) || self.request.is_some() {
            return false;
        }
        self.request = Some(pending);
        true
    }
}

static SLOT: Mutex<Slot> = Mutex::new(Slot {
    foreground: None,
    request: None,
});

pub(crate) fn set_foreground(chat: Option<i64>) {
    if let Ok(mut slot) = SLOT.lock() {
        slot.route(chat);
    }
}

pub(crate) fn foreground(chat: i64) -> bool {
    SLOT.lock().is_ok_and(|slot| slot.foreground == Some(chat))
}

impl Pending {
    fn card(&self, chat: i64) -> Option<Value> {
        if chat != self.chat || !self.guard.current() {
            return None;
        }
        let state = match &self.phase {
            Phase::Preparing => "preparing",
            Phase::Ready(_) => "ready",
            Phase::Working => "working",
            Phase::Selecting { .. } => "selecting",
            Phase::Committing => "committing",
        };
        Some(json!({"id":self.id, "questions":[], "secure":{"state":state}}))
    }

    fn respond(&mut self, chat: i64, id: &str, action: &str) {
        if self.chat != chat || self.id != id || !self.guard.current() {
            return;
        }
        match (&self.phase, action) {
            (Phase::Committing, _) => (),
            (_, "cancel") => self.guard.revoke(),
            (Phase::Ready(tx), "open") => {
                let _ = tx.send(());
                self.phase = Phase::Working;
            }
            _ => (),
        }
    }

    fn select(&mut self, tab: u64, code: &str) {
        let Phase::Selecting { tab: source, selected } = &self.phase else {
            return;
        };
        if *source == tab && self.guard.current() && (6..=8).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_digit()) {
            let _ = selected.send(Secret::new(code.to_owned()));
            self.phase = Phase::Working;
        }
    }
}

pub(super) struct Session {
    pub(super) chat: i64,
    pub(super) guard: Guard,
    pub(super) profile: String,
}

impl Session {
    pub(super) fn begin(chat: i64, profile: String) -> Option<Self> {
        let mut nonce = [0u8; 16];
        SystemRandom::new().fill(&mut nonce).ok()?;
        let id = format!("secure-{:032x}", u128::from_be_bytes(nonce));
        let guard = Guard {
            chat,
            profile: profile.clone(),
            revoked: Default::default(),
            deadline: Instant::now() + Duration::from_secs(120),
        };
        if !SLOT.lock().ok()?.register(Pending {
            id,
            chat,
            guard: guard.clone(),
            phase: Phase::Preparing,
        }) {
            return None;
        }
        Some(Self { chat, guard, profile })
    }

    fn set(&self, phase: Phase) {
        if let Ok(mut slot) = SLOT.lock() {
            if let Some(p) = slot.request.as_mut().filter(|p| p.guard.current()) {
                p.phase = phase;
            }
        }
        super::publish();
    }

    pub(super) fn ready(&self) -> mpsc::Receiver<()> {
        let (tx, rx) = mpsc::channel();
        self.set(Phase::Ready(tx));
        rx
    }

    pub(super) fn selecting(&self, tab: u64) -> mpsc::Receiver<Secret> {
        let (selected, rx) = mpsc::channel();
        self.set(Phase::Selecting { tab, selected });
        rx
    }

    pub(super) fn committing(&self) {
        self.set(Phase::Committing);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.guard.revoke();
        if let Ok(mut slot) = SLOT.lock() {
            slot.request = None;
        }
        super::publish();
    }
}

pub(crate) fn pending(chat: i64) -> Option<Value> {
    SLOT.lock().ok()?.request.as_ref()?.card(chat)
}

pub(crate) fn respond(chat: i64, id: &str, action: &str) {
    if let Ok(mut slot) = SLOT.lock() {
        if let Some(p) = slot.request.as_mut() {
            p.respond(chat, id, action);
        }
    }
}

pub(crate) fn cancel(chats: Option<&[i64]>) {
    if let Ok(slot) = SLOT.lock() {
        if let Some(p) = slot
            .request
            .as_ref()
            .filter(|p| chats.is_none_or(|ids| ids.contains(&p.chat)))
        {
            p.guard.revoke();
        }
    }
}

/// Only the browser's native selection handler calls this. Never a host action.
pub(crate) fn offer_code(tab: u64, code: &str) {
    if let Ok(mut slot) = SLOT.lock() {
        if let Some(p) = slot.request.as_mut() {
            p.select(tab, code);
        }
    }
    super::publish();
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Pending, mpsc::Receiver<()>) {
        let (tx, rx) = mpsc::channel();
        let guard = Guard {
            chat: 7,
            profile: "default".into(),
            revoked: Default::default(),
            deadline: Instant::now() + Duration::from_secs(5),
        };
        (
            Pending {
                id: "a".into(),
                chat: 7,
                guard,
                phase: Phase::Ready(tx),
            },
            rx,
        )
    }

    #[test]
    fn leaving_for_an_idle_chat_or_hiding_revokes_even_during_commit() {
        for next in [Some(8), None] {
            let (mut request, _) = fixture();
            let downstream = request.guard.clone();
            request.phase = Phase::Committing;
            let mut slot = Slot {
                foreground: Some(7),
                request: None,
            };
            assert!(slot.register(request));
            slot.route(Some(7));
            assert!(downstream.current(), "reselecting must not discard the live request");
            slot.route(next);
            assert!(!downstream.current());
            assert!(slot.request.as_ref().unwrap().card(7).is_none());
            slot.route(Some(7));
            assert_eq!(downstream.remaining(), Duration::ZERO, "returning must not revive a grant");
            assert!(!slot.register(fixture().0), "old worker still owns the slot");
        }
    }

    #[test]
    fn delayed_registration_after_navigation_is_denied() {
        let mut slot = Slot {
            foreground: Some(7),
            request: None,
        };
        slot.route(None);
        assert!(!slot.register(fixture().0));
        slot.route(Some(8));
        assert!(!slot.register(fixture().0));
        slot.route(Some(7));
        assert!(slot.register(fixture().0));
    }

    #[test]
    fn only_current_card_can_open_once_and_cancel() {
        let (mut p, rx) = fixture();
        assert!(p.card(8).is_none());
        p.respond(8, "a", "open");
        p.respond(7, "b", "open");
        p.respond(7, "a", "fill");
        assert!(rx.try_recv().is_err());
        p.respond(7, "a", "open");
        p.respond(7, "a", "open");
        assert!(rx.try_recv().is_ok());
        assert!(rx.try_recv().is_err());
        let downstream = p.guard.clone();
        p.respond(7, "a", "cancel");
        assert!(!downstream.current());
        assert_eq!(downstream.remaining(), Duration::ZERO);
        assert!(p.card(7).is_none());
    }

    #[test]
    fn expired_or_cancelled_requests_never_reopen() {
        let (mut p, rx) = fixture();
        p.guard.deadline = Instant::now();
        assert_eq!(p.guard.remaining(), Duration::ZERO);
        p.respond(7, "a", "open");
        assert!(p.card(7).is_none() && rx.try_recv().is_err());
        let (mut p, rx) = fixture();
        p.respond(7, "a", "cancel");
        p.respond(7, "a", "open");
        assert!(p.card(7).is_none() && rx.try_recv().is_err());
    }

    #[test]
    fn native_selection_is_single_use_source_bound_and_absent_from_card() {
        let (mut p, _) = fixture();
        let (selected, rx) = mpsc::channel();
        p.phase = Phase::Selecting { tab: 77, selected };
        assert_eq!(
            p.card(7),
            Some(json!({"id":"a","questions":[],"secure":{"state":"selecting"}}))
        );
        for (tab, text) in [(76, "000000"), (77, "test"), (77, "00 0000"), (77, "000000000")] {
            p.select(tab, text);
        }
        assert!(rx.try_recv().is_err());
        p.select(77, "000000");
        p.select(77, "000001");
        assert!(rx.try_recv().is_ok());
        assert!(rx.try_recv().is_err());
        assert_eq!(p.card(7), Some(json!({"id":"a","questions":[],"secure":{"state":"working"}})));
    }
}
