//! Small, CEF-independent lifecycle guards. Test directly with `rustc --edition 2021 --test lifecycle.rs`.
use std::{
    collections::{HashMap, VecDeque},
    sync::{atomic::{AtomicUsize, Ordering}, mpsc},
    time::{Duration, Instant},
};

/// CEF browser ids, not logical tab ids: sleep → wake replaces the browser under the same tab id.
#[derive(Default)]
pub struct Recovery {
    browsers: HashMap<i32, Retries>,
    serial: u64,
}

#[derive(Default)]
struct Retries {
    pending: Option<u64>,
    attempts: VecDeque<Instant>,
}

#[derive(Debug, PartialEq)]
pub enum Retry {
    AlreadyScheduled,
    Schedule(u64),
    Exhausted,
}

impl Recovery {
    /// Coalesce duplicate notifications. Count actual reloads, not superseded timers.
    pub fn crash(&mut self, browser: i32, now: Instant) -> Retry {
        let r = self.browsers.entry(browser).or_default();
        if r.pending.is_some() {
            return Retry::AlreadyScheduled;
        }
        r.attempts.retain(|&t| now.duration_since(t) < Duration::from_secs(60));
        if r.attempts.len() >= 3 {
            return Retry::Exhausted;
        }
        self.serial = self.serial.wrapping_add(1);
        r.pending = Some(self.serial);
        Retry::Schedule(self.serial)
    }

    pub fn navigating(&mut self, browser: i32) {
        if let Some(r) = self.browsers.get_mut(&browser) {
            r.pending = None;
        }
    }

    pub fn closed(&mut self, browser: i32) {
        self.browsers.remove(&browser);
    }

    /// Only a current, still-failed browser should reload; a fresh navigation always wins.
    pub fn take(&mut self, browser: i32, serial: u64, current: Option<i32>, now: Instant) -> bool {
        let Some(r) = self.browsers.get_mut(&browser) else { return false };
        if r.pending != Some(serial) {
            return false;
        }
        r.pending = None;
        if current != Some(browser) {
            return false;
        }
        r.attempts.push_back(now);
        true
    }
}

/// Pending DevTools replies. The owning tab can be sleeping, closed, or a short-lived extension popup.
/// A timed-out request must not be newly dispatched afterwards.
type Target<T> = (u64, mpsc::Sender<Result<T, String>>);
pub struct Pending<T>(HashMap<i32, Target<T>>);

impl<T> Default for Pending<T> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<T> Pending<T> {
    pub fn insert(&mut self, id: i32, tab: u64, sender: mpsc::Sender<Result<T, String>>) {
        self.0.insert(id, (tab, sender));
    }

    pub fn waiting(&self, id: i32) -> bool {
        self.0.contains_key(&id)
    }

    pub fn remove(&mut self, id: i32) -> Option<mpsc::Sender<Result<T, String>>> {
        self.0.remove(&id).map(|(_, sender)| sender)
    }

    pub fn cancel(&mut self, tab: u64, reason: &str) {
        self.0.retain(|_, (owner, sender)| {
            if *owner != tab {
                return true;
            }
            let _ = sender.send(Err(format!("tab {tab}: {reason}")));
            false
        });
    }
}

/// Bound extension screenshot work across all popup pages, even if a page bypasses the JS helper.
pub struct CapturePermit(&'static AtomicUsize);

impl CapturePermit {
    pub fn acquire(counter: &'static AtomicUsize) -> Option<Self> {
        counter.try_update(Ordering::AcqRel, Ordering::Acquire, |n| (n < 4).then_some(n + 1)).ok()?;
        Some(Self(counter))
    }
}

impl Drop for CapturePermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renderer_retries_coalesce_expire_and_do_not_follow_replacement_tabs() {
        let mut recovery = Recovery::default();
        let now = Instant::now();
        let Retry::Schedule(old) = recovery.crash(11, now) else { panic!() };
        for _ in 0..1000 {
            assert_eq!(recovery.crash(11, now), Retry::AlreadyScheduled);
        }
        recovery.navigating(11);
        let Retry::Schedule(new) = recovery.crash(11, now) else { panic!() };
        assert!(!recovery.take(11, old, Some(11), now));
        assert!(!recovery.take(11, new, Some(12), now));
        for _ in 0..3 {
            let Retry::Schedule(ticket) = recovery.crash(12, now) else { panic!() };
            assert!(recovery.take(12, ticket, Some(12), now));
            assert!(!recovery.take(12, ticket, Some(12), now));
        }
        assert_eq!(recovery.crash(12, now + Duration::from_secs(59)), Retry::Exhausted);
        let Retry::Schedule(ticket) = recovery.crash(12, now + Duration::from_secs(60)) else { panic!() };
        recovery.closed(12);
        assert!(!recovery.take(12, ticket, Some(12), now));
        recovery.closed(11);
        assert!(recovery.browsers.is_empty());
    }

    #[test]
    fn popup_churn_does_not_strand_waiters_or_cancel_an_unrelated_tab() {
        let mut pending = Pending::<usize>::default();
        let (tx, rx) = mpsc::channel();
        pending.insert(1, 1, tx);
        for i in 2..1002 {
            let (tx, rx) = mpsc::channel();
            pending.insert(i, i as u64, tx);
            pending.cancel(i as u64, "closed");
            assert!(rx.try_recv().unwrap().unwrap_err().contains("closed"));
            assert!(!pending.waiting(i));
            assert!(pending.remove(i).is_none(), "late reply");
        }
        assert!(pending.waiting(1));
        pending.remove(1).unwrap().send(Ok(42)).unwrap();
        assert_eq!(rx.try_recv().unwrap(), Ok(42));
        assert!(!pending.waiting(1));
    }

    #[test]
    fn capture_limit_releases_on_early_return() {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let permits: Vec<_> = (0..1000).filter_map(|_| CapturePermit::acquire(&COUNT)).collect();
        assert_eq!(permits.len(), 4);
        drop(permits);
        assert!(CapturePermit::acquire(&COUNT).is_some());
        assert_eq!(COUNT.load(Ordering::Acquire), 0);
    }
}
