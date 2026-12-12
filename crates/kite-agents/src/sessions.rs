//! The chats' agent processes, keyed by chat id, so chats run at the same time. Each process has one pump
//! thread for its whole life that owns the session; events go to [`Hooks::event`]. Prompts reach a live process
//! through its [`crate::Sender`]: a new turn when it is idle, a steer when a turn runs ([`Sessions::steer`]).
//! A steered turn may end in more than one Done (ACP cancels and prompts again; Claude may run the message as
//! its own turn): events after a Done mark the chat working again. An idle process stays alive for the next
//! message until [`Sessions::reap`]; after that the next turn starts one that resumes.
//!
//! [`Sessions::stop`] ends a chat's process. A stopped process's pump is a past generation: what it still
//! sends (late text, its exit) is dropped, so a stopped chat can start a new turn at once.
use crate::{AgentKind, Event, SessionConfig};
use crate::Session;
use anyhow::bail;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// The app's side.
pub trait Hooks: Send + Sync {
    fn start(&self, kind: &AgentKind, cfg: SessionConfig) -> anyhow::Result<Box<dyn Session>>;
    /// Blocks until allowed or denied.
    fn approve(&self, chat: i64, action: kite_perm::Action) -> bool;
    /// `approve`, with the user's edited input (see `Session::respond_edited`).
    fn approve_edited(&self, chat: i64, action: kite_perm::Action) -> (bool, Option<serde_json::Value>) {
        (self.approve(chat, action), None)
    }
    /// An event of the chat's agent (never `Permission`). None: the process ended. A turn ends at `Done` or None.
    fn event(&self, chat: i64, event: Option<Event>);
    /// The turn ended and `prompt` was the next queued one ([`Sessions::queue`]): run it as a new turn.
    fn run_queued(&self, _chat: i64, _prompt: String) {}
}

type SharedSender = Arc<Mutex<crate::Sender>>;

#[derive(Default)]
struct Entry {
    /// The live process's prompt line.
    sender: Option<SharedSender>,
    stopper: Option<Box<dyn Fn() + Send>>,
    working: bool,
    idle_since: Option<Instant>,
    resume: Option<String>,
    /// Steers (and new turns for a live process). One writer drains them in order, off the UI thread.
    queued: VecDeque<(String, bool)>,
    writing: bool,
    /// Messages to run as their own turns after the running one, oldest first: (id, prompt).
    later: Vec<(u64, String)>,
    /// Bumped by every new process and every stop: pumps of older ones are ignored.
    generation: u64,
}

impl Entry {
    /// Claim the writer under the same lock as enqueueing, so a burst creates at most one writer per process.
    fn writer(&mut self) -> Option<SharedSender> {
        if self.writing || self.queued.is_empty() {
            return None;
        }
        let sender = self.sender.clone()?;
        self.writing = true;
        Some(sender)
    }

    fn stop(&mut self) -> Option<Box<dyn Fn() + Send>> {
        self.generation += 1;
        self.working = false;
        self.sender = None;
        self.queued.clear();
        self.writing = false;
        self.later.clear();
        self.idle_since = None;
        self.stopper.take()
    }
}

#[derive(Clone)]
pub struct Sessions {
    hooks: Arc<dyn Hooks>,
    map: Arc<Mutex<HashMap<i64, Entry>>>,
    next_queued: Arc<std::sync::atomic::AtomicU64>,
}

impl Sessions {
    pub fn new(hooks: Arc<dyn Hooks>) -> Sessions {
        Sessions { hooks, map: Arc::default(), next_queued: Arc::default() }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<i64, Entry>> {
        self.map.lock().unwrap()
    }

    /// A turn of `chat` runs.
    pub fn working(&self, chat: i64) -> bool {
        self.lock().get(&chat).is_some_and(|e| e.working)
    }

    /// The chat's process lives (working or idle): the next turn goes to it.
    pub fn alive(&self, chat: i64) -> bool {
        self.lock().get(&chat).is_some_and(|e| e.sender.is_some() || e.working)
    }

    /// The id a new process resumes the conversation with.
    pub fn resume(&self, chat: i64) -> Option<String> {
        self.lock().get(&chat).and_then(|e| e.resume.clone())
    }

    /// Chats with a turn running.
    pub fn running(&self) -> Vec<i64> {
        let mut ids: Vec<i64> = self.lock().iter().filter(|(_, e)| e.working).map(|(id, _)| *id).collect();
        ids.sort();
        ids
    }

    /// Run a turn: in the chat's live process, else a new one started with `cfg` (its `resume` is filled in).
    pub fn send(&self, chat: i64, kind: AgentKind, mut cfg: SessionConfig, prompt: String) -> anyhow::Result<()> {
        let generation = {
            let mut map = self.lock();
            let e = map.entry(chat).or_default();
            if e.working {
                bail!("the agent is still working");
            }
            e.working = true;
            e.idle_since = None;
            if e.sender.is_some() {
                e.queued.push_back((prompt, true));
                let (generation, writer) = (e.generation, e.writer());
                drop(map);
                self.write(chat, generation, writer);
                return Ok(());
            }
            e.generation += 1;
            e.queued.clear();
            cfg.resume = e.resume.clone();
            e.generation
        };
        let me = self.clone();
        if let Err(err) = std::thread::Builder::new().spawn(move || me.pump(chat, generation, kind, cfg, prompt)) {
            self.emit(chat, generation, Some(Event::Error(format!("cannot start agent worker: {err}"))));
            self.emit(chat, generation, None);
            return Err(err.into());
        }
        Ok(())
    }

    /// Steer the chat's running turn with `prompt`. False: no turn runs (send a new one instead).
    pub fn steer(&self, chat: i64, prompt: String) -> bool {
        let (sender, generation) = {
            let mut map = self.lock();
            let Some(e) = map.get_mut(&chat).filter(|e| e.working) else { return false };
            e.queued.push_back((prompt, false));
            (e.writer(), e.generation)
        };
        self.write(chat, generation, sender);
        true
    }

    /// Queue `prompt` to run as its own turn after the running one ends. None: no turn runs (send it now).
    pub fn queue(&self, chat: i64, prompt: String) -> Option<u64> {
        let mut map = self.lock();
        let e = map.get_mut(&chat).filter(|e| e.working)?;
        let id = self.next_queued.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        e.later.push((id, prompt));
        Some(id)
    }

    /// The chat's queued messages, oldest first.
    pub fn queued(&self, chat: i64) -> Vec<(u64, String)> {
        self.lock().get(&chat).map(|e| e.later.clone()).unwrap_or_default()
    }

    /// Take a queued message out.
    pub fn unqueue(&self, chat: i64, id: u64) {
        if let Some(e) = self.lock().get_mut(&chat) {
            e.later.retain(|(i, _)| *i != id);
        }
    }

    /// A sender can block (e.g. Codex waiting for a turn id); never hold the sessions lock while calling it.
    fn write(&self, chat: i64, generation: u64, writer: Option<SharedSender>) {
        let Some(writer) = writer else { return };
        let me = self.clone();
        let spawned = std::thread::Builder::new().spawn(move || loop {
            let (prompt, turn) = {
                let mut map = me.lock();
                let Some(e) = map.get_mut(&chat).filter(|e| e.generation == generation && e.sender.is_some()) else { return };
                let Some(next) = e.queued.pop_front() else {
                    e.writing = false;
                    return;
                };
                next
            };
            let result = (writer.lock().unwrap())(&prompt);
            if let Err(err) = result {
                me.emit(chat, generation, Some(Event::Error(format!("{err:#}"))));
                if turn {
                    me.emit(chat, generation, Some(Event::Done { cost_usd: None }));
                }
            }
        });
        if let Err(err) = spawned {
            let turn = {
                let mut map = self.lock();
                let Some(e) = map.get_mut(&chat).filter(|e| e.generation == generation) else { return };
                e.writing = false;
                std::mem::take(&mut e.queued).into_iter().any(|(_, turn)| turn)
            };
            self.emit(chat, generation, Some(Event::Error(format!("cannot start prompt writer: {err}"))));
            if turn {
                self.emit(chat, generation, Some(Event::Done { cost_usd: None }));
            }
        }
    }

    /// End the chat's process (a turn that runs ends without more events).
    pub fn stop(&self, chat: i64) {
        let stopper = self.lock().get_mut(&chat).and_then(Entry::stop);
        if let Some(stop) = stopper {
            stop();
        }
    }

    /// `stop` and forget the conversation id (the next process starts fresh).
    pub fn forget(&self, chat: i64) {
        self.stop(chat);
        if let Some(e) = self.lock().get_mut(&chat) {
            e.resume = None;
        }
    }

    pub fn stop_all(&self) {
        let ids: Vec<i64> = self.lock().keys().copied().collect();
        for id in ids {
            self.stop(id);
        }
    }

    /// Stop processes idle for `limit`. Returns their chats.
    pub fn reap(&self, limit: Duration) -> Vec<i64> {
        // Claim only still-idle processes while holding the lock. A turn started between a scan and stop
        // would otherwise be killed by the previous turn's idle timer.
        let mut ids = Vec::new();
        let mut stoppers = Vec::new();
        for (&id, e) in self.lock().iter_mut() {
            if e.sender.is_some() && !e.working && !e.writing && e.idle_since.is_some_and(|t| t.elapsed() >= limit) {
                ids.push(id);
                stoppers.extend(e.stop());
            }
        }
        for stop in stoppers {
            stop();
        }
        ids
    }

    /// From the pump: an event, unless the process was stopped meanwhile. Activity after a Done
    /// (a steer started another turn) makes the chat work again; a Done makes it idle.
    fn emit(&self, chat: i64, generation: u64, event: Option<Event>) {
        let next = {
            let mut map = self.lock();
            let Some(e) = map.get_mut(&chat).filter(|e| e.generation == generation) else { return };
            match &event {
                Some(Event::Done { .. }) => {
                    e.working = false;
                    e.idle_since = Some(Instant::now());
                }
                Some(Event::Text(_) | Event::ToolCall { .. } | Event::ToolResult { .. }) if !e.working => {
                    e.working = true;
                    e.idle_since = None;
                }
                Some(_) => {}
                None => {
                    e.working = false;
                    e.sender = None;
                    e.stopper = None;
                    e.queued.clear();
                    e.writing = false;
                }
            }
            // The turn ended: the next queued message runs.
            if e.working || e.later.is_empty() || !matches!(event, Some(Event::Done { .. }) | None) {
                None
            } else {
                Some(e.later.remove(0).1)
            }
        };
        self.hooks.event(chat, event);
        if let Some(prompt) = next {
            self.hooks.run_queued(chat, prompt);
        }
    }

    fn set_resume(&self, chat: i64, generation: u64, resume: Option<String>) {
        if let Some(e) = self.lock().get_mut(&chat).filter(|e| e.generation == generation) {
            e.resume = resume.or(e.resume.take());
        }
    }

    /// Start the process, send the first prompt and pump its events until it ends.
    fn pump(&self, chat: i64, generation: u64, kind: AgentKind, cfg: SessionConfig, prompt: String) {
        let mut s = match self.hooks.start(&kind, cfg) {
            Ok(s) => s,
            Err(e) => {
                self.emit(chat, generation, Some(Event::Error(format!("{e:#}"))));
                self.emit(chat, generation, None);
                return;
            }
        };
        // Starting a provider can take seconds. A stop (possibly followed by a restart) during that time
        // must not send the abandoned task, and stop must reach a blocked first send.
        let stopper = s.stopper();
        {
            let mut map = self.lock();
            let Some(e) = map.get_mut(&chat).filter(|e| e.generation == generation) else {
                drop(map);
                s.stop();
                return;
            };
            e.stopper = Some(stopper);
        }
        // The first prompt before the sender is shared: steers queued meanwhile follow it.
        if let Err(e) = s.send(&prompt) {
            s.stop();
            self.emit(chat, generation, Some(Event::Error(format!("{e:#}"))));
            self.emit(chat, generation, None);
            return;
        }
        let sender: SharedSender = Arc::new(Mutex::new(s.sender()));
        let writer = {
            let mut map = self.lock();
            match map.get_mut(&chat).filter(|e| e.generation == generation) {
                Some(e) => {
                    e.sender = Some(sender);
                    e.writer()
                }
                // Stopped while it started.
                None => {
                    drop(map);
                    s.stop();
                    return;
                }
            }
        };
        self.write(chat, generation, writer);
        let current = || self.lock().get(&chat).is_some_and(|e| e.generation == generation);
        loop {
            match s.next_event() {
                Some(Event::Permission { id, action }) => {
                    if !current() {
                        s.stop();
                        return;
                    }
                    let (allow, input) = self.hooks.approve_edited(chat, action);
                    if !current() {
                        s.stop();
                        return;
                    }
                    if let Err(e) = s.respond_edited(&id, allow, input) {
                        eprintln!("kite: chat {chat}: respond {id}: {e:#}");
                    }
                }
                Some(e @ Event::Done { .. }) => {
                    self.set_resume(chat, generation, s.resume_id());
                    self.emit(chat, generation, Some(e));
                }
                Some(e) => self.emit(chat, generation, Some(e)),
                None => {
                    self.set_resume(chat, generation, s.resume_id());
                    self.emit(chat, generation, None);
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver, Sender};

    /// Answers each prompt with "echo: <prompt>" then Done, unless the prompt is "hold" (the test pushes events).
    struct Fake {
        tx: Sender<Option<Event>>,
        rx: Receiver<Option<Event>>,
        lifecycle: Arc<Mutex<Vec<String>>>,
    }

    impl Session for Fake {
        fn send(&mut self, prompt: &str) -> anyhow::Result<()> {
            self.lifecycle.lock().unwrap().push(format!("send {prompt}"));
            if prompt != "hold" {
                self.tx.send(Some(Event::Text(format!("echo: {prompt}")))).unwrap();
                self.tx.send(Some(Event::Done { cost_usd: None })).unwrap();
            }
            Ok(())
        }
        fn next_event(&mut self) -> Option<Event> {
            self.rx.recv().ok().flatten()
        }
        fn respond(&mut self, _: &str, _: bool) -> anyhow::Result<()> {
            Ok(())
        }
        fn stop(&mut self) {
            self.lifecycle.lock().unwrap().push("stop".into());
        }
        fn stopper(&self) -> Box<dyn Fn() + Send> {
            let tx = self.tx.clone();
            Box::new(move || {
                let _ = tx.send(None);
            })
        }
        fn resume_id(&self) -> Option<String> {
            Some("r1".into())
        }
        fn sender(&self) -> crate::Sender {
            let tx = self.tx.clone();
            Box::new(move |prompt| {
                tx.send(Some(Event::Text(format!("echo: {prompt}")))).unwrap();
                tx.send(Some(Event::Done { cost_usd: None })).unwrap();
                Ok(())
            })
        }
    }

    #[derive(Default)]
    struct TestHooks {
        /// Per chat: the senders of its processes, in start order, and the resume id each started with.
        procs: Mutex<Vec<(i64, Sender<Option<Event>>, Option<String>)>>,
        log: Mutex<Vec<(i64, String)>>,
        gate: Option<Arc<std::sync::Barrier>>,
        lifecycle: Arc<Mutex<Vec<String>>>,
    }

    impl Hooks for TestHooks {
        fn start(&self, _: &AgentKind, cfg: SessionConfig) -> anyhow::Result<Box<dyn Session>> {
            let (tx, rx) = channel();
            let chat = cfg.cwd.to_string_lossy().parse().unwrap();
            self.procs.lock().unwrap().push((chat, tx.clone(), cfg.resume));
            if let Some(gate) = &self.gate {
                gate.wait();
                gate.wait();
            }
            Ok(Box::new(Fake { tx, rx, lifecycle: self.lifecycle.clone() }))
        }
        fn approve(&self, chat: i64, a: kite_perm::Action) -> bool {
            self.log.lock().unwrap().push((chat, format!("approve {}", a.tool)));
            true
        }
        fn event(&self, chat: i64, e: Option<Event>) {
            let line = match e {
                Some(Event::Text(t)) => t,
                Some(Event::Done { .. }) => "done".into(),
                Some(Event::Error(e)) => format!("error {e}"),
                Some(_) => return,
                None => "ended".into(),
            };
            self.log.lock().unwrap().push((chat, line));
        }
        fn run_queued(&self, chat: i64, prompt: String) {
            self.log.lock().unwrap().push((chat, format!("run {prompt}")));
        }
    }

    fn setup() -> (Sessions, Arc<TestHooks>) {
        let hooks = Arc::new(TestHooks::default());
        (Sessions::new(hooks.clone()), hooks)
    }

    fn send(s: &Sessions, chat: i64, prompt: &str) -> anyhow::Result<()> {
        let cfg = SessionConfig { cwd: chat.to_string().into(), ..Default::default() };
        s.send(chat, AgentKind::ClaudeCode, cfg, prompt.into())
    }

    fn until(f: impl Fn() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(5), "timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn log(h: &TestHooks, chat: i64) -> Vec<String> {
        h.log.lock().unwrap().iter().filter(|(c, _)| *c == chat).map(|(_, l)| l.clone()).collect()
    }

    fn proc(h: &TestHooks, chat: i64) -> Sender<Option<Event>> {
        until(|| h.procs.lock().unwrap().iter().any(|p| p.0 == chat));
        h.procs.lock().unwrap().iter().rev().find(|p| p.0 == chat).unwrap().1.clone()
    }

    #[test]
    fn stop_during_start_never_sends_the_old_prompt() {
        let gate = Arc::new(std::sync::Barrier::new(2));
        let h = Arc::new(TestHooks { gate: Some(gate.clone()), ..Default::default() });
        let s = Sessions::new(h.clone());
        send(&s, 1, "cancelled").unwrap();
        gate.wait();
        s.stop(1);
        gate.wait();
        until(|| h.lifecycle.lock().unwrap().iter().any(|e| e == "stop"));
        assert_eq!(h.lifecycle.lock().unwrap().as_slice(), ["stop"]);
        assert!(!s.alive(1));
    }

    #[test]
    fn startup_steers_stay_in_fifo_order_under_load() {
        let gate = Arc::new(std::sync::Barrier::new(2));
        let h = Arc::new(TestHooks { gate: Some(gate.clone()), ..Default::default() });
        let s = Sessions::new(h.clone());
        send(&s, 1, "hold").unwrap();
        gate.wait();
        for i in 0..128 {
            assert!(s.steer(1, i.to_string()));
        }
        gate.wait();
        until(|| log(&h, 1).len() == 256);
        let got: Vec<_> = log(&h, 1).into_iter().step_by(2).collect();
        let want: Vec<_> = (0..128).map(|i| format!("echo: {i}")).collect();
        s.stop(1);
        assert_eq!(got, want);
    }

    #[test]
    fn chats_run_at_the_same_time() {
        let (s, h) = setup();
        send(&s, 1, "hold").unwrap();
        send(&s, 2, "hold").unwrap();
        let (p1, p2) = (proc(&h, 1), proc(&h, 2));
        assert_eq!(s.running(), [1, 2]);
        assert!(send(&s, 1, "more").is_err(), "one turn at a time per chat");
        // Each chat's events go to that chat; an approval of one doesn't hold the other.
        let action = kite_perm::Action { agent: "fake".into(), tool: "Bash".into(), args: serde_json::json!({}), project_root: None };
        p1.send(Some(Event::Permission { id: "p".into(), action })).unwrap();
        p2.send(Some(Event::Text("two".into()))).unwrap();
        p2.send(Some(Event::Done { cost_usd: None })).unwrap();
        until(|| !s.working(2));
        assert_eq!(log(&h, 2), ["two", "done"]);
        assert!(s.working(1) && s.alive(2));
        p1.send(Some(Event::Text("one".into()))).unwrap();
        p1.send(Some(Event::Done { cost_usd: None })).unwrap();
        until(|| !s.working(1));
        assert_eq!(log(&h, 1), ["approve Bash", "one", "done"]);
        assert!(s.running().is_empty());
        // The next turn goes to the live process.
        send(&s, 2, "again").unwrap();
        until(|| log(&h, 2).len() == 4);
        assert_eq!(log(&h, 2)[2], "echo: again");
        assert_eq!(h.procs.lock().unwrap().len(), 2);
    }

    #[test]
    fn stop_one_chat_only() {
        let (s, h) = setup();
        send(&s, 1, "hold").unwrap();
        send(&s, 2, "hold").unwrap();
        let (p1, p2) = (proc(&h, 1), proc(&h, 2));
        s.stop(1);
        assert!(!s.working(1) && !s.alive(1));
        assert!(s.working(2));
        // What the stopped process still sends is dropped.
        let _ = p1.send(Some(Event::Text("late".into())));
        p2.send(Some(Event::Text("on".into()))).unwrap();
        until(|| log(&h, 2) == ["on"]);
        assert!(log(&h, 1).is_empty());
        // A new turn starts a new process that resumes nothing yet (no turn finished).
        send(&s, 1, "fresh").unwrap();
        until(|| log(&h, 1) == ["echo: fresh", "done"]);
    }

    #[test]
    fn idle_processes_are_reaped_and_resumed() {
        let (s, h) = setup();
        send(&s, 1, "a").unwrap();
        until(|| log(&h, 1).len() == 2);
        assert!(s.reap(Duration::from_secs(60)).is_empty());
        assert_eq!(s.reap(Duration::ZERO), [1]);
        assert!(!s.alive(1));
        assert_eq!(s.resume(1).as_deref(), Some("r1"));
        send(&s, 1, "b").unwrap();
        until(|| log(&h, 1).len() == 4);
        let resumes: Vec<Option<String>> = h.procs.lock().unwrap().iter().map(|p| p.2.clone()).collect();
        assert_eq!(resumes, [None, Some("r1".into())]);
        s.forget(1);
        assert_eq!(s.resume(1), None);
    }

    #[test]
    fn a_process_that_ends_ends_the_turn() {
        let (s, h) = setup();
        send(&s, 1, "hold").unwrap();
        proc(&h, 1).send(None).unwrap();
        until(|| !s.working(1));
        assert_eq!(log(&h, 1), ["ended"]);
        assert!(!s.alive(1));
    }

    #[test]
    fn steer_reaches_the_running_turn() {
        let (s, h) = setup();
        assert!(!s.steer(1, "nothing runs".into()));
        send(&s, 1, "hold").unwrap();
        let p1 = proc(&h, 1);
        assert!(s.steer(1, "go left".into()));
        until(|| log(&h, 1) == ["echo: go left", "done"]);
        assert!(!s.working(1));
        // More after a Done (the steer ran as its own turn): the chat works again until the next Done.
        p1.send(Some(Event::Text("more".into()))).unwrap();
        until(|| s.working(1));
        p1.send(Some(Event::Done { cost_usd: None })).unwrap();
        until(|| !s.working(1));
        assert_eq!(h.procs.lock().unwrap().len(), 1);
    }

    #[test]
    fn queued_messages_run_in_order_after_the_turn() {
        let (s, h) = setup();
        assert_eq!(s.queue(1, "too early".into()), None, "nothing runs: send it now");
        send(&s, 1, "hold").unwrap();
        let p1 = proc(&h, 1);
        let a = s.queue(1, "a".into()).unwrap();
        let b = s.queue(1, "b".into()).unwrap();
        let c = s.queue(1, "c".into()).unwrap();
        assert!(a < b && b < c);
        s.unqueue(1, b);
        assert_eq!(s.queued(1), [(a, "a".to_string()), (c, "c".to_string())]);
        // The turn ends: only the oldest runs (the app sends it as a new turn).
        p1.send(Some(Event::Text("working".into()))).unwrap();
        p1.send(Some(Event::Done { cost_usd: None })).unwrap();
        until(|| log(&h, 1).len() == 3);
        assert_eq!(log(&h, 1), ["working", "done", "run a"]);
        assert_eq!(s.queued(1), [(c, "c".to_string())]);
        send(&s, 1, "a").unwrap();
        until(|| log(&h, 1).len() == 6);
        assert_eq!(log(&h, 1)[3..], ["echo: a", "done", "run c"]);
        assert!(s.queued(1).is_empty());
        // Stop drops what is queued.
        send(&s, 1, "c").unwrap();
        until(|| log(&h, 1).len() == 8);
        send(&s, 1, "hold").unwrap();
        s.queue(1, "never".into()).unwrap();
        s.stop(1);
        assert!(s.queued(1).is_empty());
    }
}
