//! Full Access can outlive a settings change (notably in agent child processes).
//! Remember it for this Kite process, without changing the effective mode of
//! later launches. Only a clean Guard-mode restart creates a new latch.
use kite_perm::{Mode, Policy};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) struct FullAccessLatch(AtomicBool);

impl FullAccessLatch {
    pub(super) const fn new() -> Self {
        Self(AtomicBool::new(false))
    }

    pub(super) fn load_policy(&self, path: &Path, cli_full: bool) -> Policy {
        let policy = Policy::load(path).unwrap_or_default();
        // Before publishing the policy, even when the first caller is a
        // settings write changing the saved Full policy back to Guard.
        self.observe(policy.mode == Mode::Full || cli_full);
        policy
    }

    /// Return the current grant, never the historical value. In particular,
    /// observing a previous broad launch cannot grant a new one.
    pub(super) fn observe(&self, full: bool) -> bool {
        if full {
            self.0.store(true, Ordering::SeqCst);
        }
        full
    }

    pub(super) fn used(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_full_is_latched_before_first_guard_write() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("kite-latch-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("rules.json");
        Policy { mode: Mode::Full, ..Policy::default() }.save(&path).unwrap();

        let process = FullAccessLatch::new();
        let mut saved = process.load_policy(&path, false);
        saved.mode = Mode::Guard;
        saved.save(&path).unwrap();
        assert!(process.used(), "a toggle before first preflight cannot clear the latch");
        assert!(!process.observe(saved.mode == Mode::Full));

        let restarted = FullAccessLatch::new();
        assert_eq!(restarted.load_policy(&path, false).mode, Mode::Guard);
        assert!(!restarted.used());
        let cli = FullAccessLatch::new();
        assert_eq!(cli.load_policy(&path, true).mode, Mode::Guard);
        assert!(cli.used());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn broad_launch_blocks_private_input_but_never_elevates_later_grants() {
        let process = FullAccessLatch::new();
        assert!(!process.observe(false));
        assert!(!process.used());
        assert!(process.observe(true));
        assert!(process.used());
        assert!(!process.observe(false));
        assert!(process.used());
    }
}
