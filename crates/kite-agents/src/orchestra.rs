//! Subagents: agent sessions a chat starts for parts of its task (`agents_start` and friends in kite-mcp).
//!
//! Each subagent is a chat of its own (the app makes the chat, ids are chat ids) run by a worker thread that
//! owns its session: it sends the task, answers permissions through [`Hooks::approve`], keeps the last turn's
//! text as the result, then runs queued follow-ups (`send`). An idle subagent keeps its process for `idle`
//! waiting for a follow-up; after that the process ends and the next follow-up starts one that resumes.
//! At most [`MAX_CHILDREN`] working subagents per chat, and subagents nest at most [`MAX_DEPTH`] deep.
use crate::{AgentKind, Event, Session, SessionConfig};
use anyhow::bail;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub const MAX_CHILDREN: usize = 6;
pub const MAX_DEPTH: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    Working,
    Done,
    Error,
    Cancelled,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Working => "working",
            Status::Done => "done",
            Status::Error => "error",
            Status::Cancelled => "cancelled",
        }
    }
}

/// What a subagent did, for the app to save and show.
pub enum Update<'a> {
    /// A prompt sent to it (the task, then each follow-up).
    Prompt(&'a str),
    Event(&'a Event),
    Status(Status),
}

/// The app's side: starting agents, the approval path, saving what happens.
pub trait Hooks: Send + Sync {
    fn start(&self, kind: &AgentKind, cfg: SessionConfig) -> anyhow::Result<Box<dyn Session>>;
    /// Blocks until allowed or denied (kite-perm, or the user).
    fn approve(&self, chat: i64, action: kite_perm::Action) -> bool;
    /// Called on the worker thread, never while the orchestra's lock is held.
    fn update(&self, chat: i64, update: Update);
}

/// A subagent to start. `id` is its chat id; `preface` goes before the task in the first prompt.
pub struct Spec {
    pub id: i64,
    pub parent: i64,
    pub agent: String,
    /// A few words for the UI.
    pub title: String,
    /// The model it runs, as the UI names it ("Opus High").
    pub model: String,
    pub kind: AgentKind,
    pub cfg: SessionConfig,
    pub task: String,
    pub preface: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Info {
    pub id: i64,
    pub parent: i64,
    pub depth: u32,
    pub agent: String,
    pub title: String,
    pub model: String,
    pub task: String,
    pub status: Status,
    /// Working and waiting for an approval.
    pub waiting: bool,
    /// When its current run started and ended (unix ms); a follow-up starts a new run.
    pub started_at: i64,
    pub ended_at: Option<i64>,
    /// The text of its last finished turn (or the error).
    pub result: String,
}

impl Info {
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "parent": self.parent, "depth": self.depth, "agent": self.agent, "title": self.title,
               "model": self.model, "task": self.task, "status": self.status.as_str(), "result": self.result})
    }

    /// The status the UI shows: "waiting" while an approval is pending, else `status`.
    pub fn state(&self) -> &'static str {
        if self.waiting && self.status == Status::Working {
            "waiting"
        } else {
            self.status.as_str()
        }
    }
}

/// Now, in unix ms.
pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

struct Sub {
    info: Info,
    kind: AgentKind,
    cfg: SessionConfig,
    queue: VecDeque<String>,
    /// A worker thread runs it (its process may be alive).
    running: bool,
    stopper: Option<Box<dyn Fn() + Send>>,
    resume: Option<String>,
    /// `wait` already reported that it finished.
    seen: bool,
    /// Goes before the first prompt it is sent (then it is empty).
    preface: String,
}

type Shared = Arc<(Mutex<Vec<Sub>>, Condvar)>;

#[derive(Clone)]
pub struct Orchestra {
    hooks: Arc<dyn Hooks>,
    shared: Shared,
    idle: Duration,
}

impl Orchestra {
    /// `idle`: how long a finished subagent keeps its process for a follow-up.
    pub fn new(hooks: Arc<dyn Hooks>, idle: Duration) -> Orchestra {
        Orchestra { hooks, shared: Arc::new((Mutex::new(Vec::new()), Condvar::new())), idle }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Sub>> {
        self.shared.0.lock().unwrap()
    }

    fn depth_of(subs: &[Sub], chat: i64) -> u32 {
        subs.iter().find(|s| s.info.id == chat).map_or(0, |s| s.info.depth)
    }

    /// Whether `parent` may start `n` more subagents now.
    pub fn check(&self, parent: i64, n: usize) -> anyhow::Result<()> {
        Self::capacity(&self.lock(), parent, n)
    }

    fn capacity(subs: &[Sub], parent: i64, n: usize) -> anyhow::Result<()> {
        if Self::depth_of(subs, parent) >= MAX_DEPTH {
            bail!("subagents can nest only {MAX_DEPTH} deep; do this part yourself");
        }
        let working = subs.iter().filter(|s| s.info.parent == parent && s.info.status == Status::Working).count();
        if n > MAX_CHILDREN.saturating_sub(working) {
            bail!("at most {MAX_CHILDREN} subagents per chat at once ({working} are working); wait for some to finish");
        }
        Ok(())
    }

    /// Start a subagent (after `check`). Returns at once; it works on its own thread.
    pub fn start(&self, spec: Spec) {
        let first = spec.task.clone();
        let status = {
            let mut subs = self.lock();
            // Tool calls run on independent threads. A preflight is not a reservation: another batch or
            // follow-up can take the last slot while the app creates this chat. Record a visible failed
            // result for that chat rather than launching an excess worker or leaving the parent waiting.
            let error = Self::capacity(&subs, spec.parent, 1).err();
            let status = if error.is_some() { Status::Error } else { Status::Working };
            let depth = Self::depth_of(&subs, spec.parent) + 1;
            subs.push(Sub {
                info: Info {
                    id: spec.id,
                    parent: spec.parent,
                    depth,
                    agent: spec.agent,
                    title: spec.title,
                    model: spec.model,
                    task: spec.task,
                    status,
                    waiting: false,
                    started_at: now_ms(),
                    ended_at: error.as_ref().map(|_| now_ms()),
                    result: error.map(|e| e.to_string()).unwrap_or_default(),
                },
                kind: spec.kind,
                cfg: spec.cfg,
                queue: VecDeque::new(),
                running: status == Status::Working,
                stopper: None,
                resume: None,
                seen: false,
                preface: spec.preface,
            });
            status
        };
        self.hooks.update(spec.id, Update::Status(status));
        if status == Status::Working {
            self.spawn(spec.id, Some(first));
        } else {
            self.shared.1.notify_all();
        }
    }

    fn spawn(&self, id: i64, first: Option<String>) {
        let o = self.clone();
        let result = std::thread::Builder::new().spawn(move || {
            let first = first.or_else(|| o.lock().iter_mut().find(|s| s.info.id == id)?.queue.pop_front());
            if let Some(first) = first {
                o.run(id, first);
            }
        });
        if let Err(err) = result {
            self.finish(id, Status::Error, Some(format!("cannot start subagent worker: {err}")));
        }
    }

    /// A follow-up for subagent `id` of `caller`: runs after its current turn, or now when it is idle.
    pub fn send(&self, caller: i64, id: i64, message: &str) -> anyhow::Result<()> {
        let restart = {
            let mut subs = self.lock();
            let Some(index) = subs.iter().position(|s| s.info.id == id && s.info.parent == caller) else {
                bail!("no subagent {id} of this chat")
            };
            match subs[index].info.status {
                Status::Cancelled => bail!("subagent {id} was cancelled"),
                Status::Working => {}, // Already counted; queue behind the current turn.
                _ => Self::capacity(&subs, caller, 1)?,
            }
            let sub = &mut subs[index];
            sub.queue.push_back(message.to_string());
            if sub.info.status != Status::Working {
                sub.info.started_at = now_ms();
                sub.info.ended_at = None;
            }
            sub.info.status = Status::Working;
            sub.seen = false;
            let restart = !sub.running;
            sub.running = true;
            restart
        };
        self.shared.1.notify_all();
        self.hooks.update(id, Update::Status(Status::Working));
        if restart {
            self.spawn(id, None);
        }
        Ok(())
    }

    /// Stop subagent `id` and every subagent under it.
    pub fn cancel(&self, id: i64) {
        let mut stopped = Vec::new();
        let mut stoppers = Vec::new();
        {
            let mut subs = self.lock();
            let mut todo = vec![id];
            while let Some(id) = todo.pop() {
                todo.extend(subs.iter().filter(|s| s.info.parent == id).map(|s| s.info.id));
                let Some(sub) = subs.iter_mut().find(|s| s.info.id == id) else { continue };
                if matches!(sub.info.status, Status::Working | Status::Done) {
                    if sub.info.status == Status::Working {
                        sub.info.ended_at = Some(now_ms());
                    }
                    sub.info.status = Status::Cancelled;
                    sub.info.waiting = false;
                    sub.queue.clear();
                    stopped.push(id);
                }
                stoppers.extend(sub.stopper.take());
            }
        }
        self.shared.1.notify_all();
        // A provider may block or call us back during stop. Other chats must be able to make progress.
        for stop in stoppers {
            stop();
        }
        for id in stopped {
            self.hooks.update(id, Update::Status(Status::Cancelled));
        }
    }

    /// Cancel every subagent `parent` started (its chat was stopped).
    pub fn cancel_children(&self, parent: i64) {
        let ids: Vec<i64> = self.lock().iter().filter(|s| s.info.parent == parent).map(|s| s.info.id).collect();
        for id in ids {
            self.cancel(id);
        }
    }

    /// Blocks until one of `ids` (all of `caller`'s subagents when empty) finishes that `wait` has not reported
    /// yet, none is working, or `timeout`. Returns them all.
    pub fn wait(&self, caller: i64, ids: &[i64], timeout: Duration) -> Vec<Info> {
        let deadline = Instant::now() + timeout;
        let targets = |s: &Sub| s.info.parent == caller && (ids.is_empty() || ids.contains(&s.info.id));
        let mut subs = self.lock();
        loop {
            let fresh = subs.iter().any(|s| targets(s) && s.info.status != Status::Working && !s.seen);
            let working = subs.iter().any(|s| targets(s) && s.info.status == Status::Working);
            let now = Instant::now();
            if fresh || !working || now >= deadline {
                return subs
                    .iter_mut()
                    .filter(|s| targets(s))
                    .map(|s| {
                        s.seen |= s.info.status != Status::Working;
                        s.info.clone()
                    })
                    .collect();
            }
            subs = self.shared.1.wait_timeout(subs, deadline - now).unwrap().0;
        }
    }

    /// The subagents `parent` started, oldest first.
    pub fn list(&self, parent: i64) -> Vec<Info> {
        self.lock().iter().filter(|s| s.info.parent == parent).map(|s| s.info.clone()).collect()
    }

    /// Every subagent, oldest first.
    pub fn all(&self) -> Vec<Info> {
        self.lock().iter().map(|s| s.info.clone()).collect()
    }

    pub fn info(&self, id: i64) -> Option<Info> {
        self.lock().iter().find(|s| s.info.id == id).map(|s| s.info.clone())
    }

    fn set(&self, id: i64, f: impl FnOnce(&mut Sub)) {
        if let Some(sub) = self.lock().iter_mut().find(|s| s.info.id == id) {
            f(sub);
        }
        self.shared.1.notify_all();
    }

    fn status(&self, id: i64) -> Status {
        self.info(id).map_or(Status::Cancelled, |i| i.status)
    }

    /// The worker: one session, turn after turn, until idle too long, an error or cancel.
    fn run(&self, id: i64, mut prompt: String) {
        let Some((kind, mut cfg)) = self.lock().iter().find(|s| s.info.id == id && s.info.status == Status::Working).map(|s| (s.kind.clone(), s.cfg.clone())) else { return };
        cfg.resume = self.lock().iter().find(|s| s.info.id == id).and_then(|s| s.resume.clone());
        let mut session = match self.hooks.start(&kind, cfg) {
            Ok(s) => s,
            Err(e) => return self.finish(id, Status::Error, Some(format!("{e:#}"))),
        };
        let stopper = session.stopper();
        self.set(id, |s| s.stopper = Some(stopper));
        loop {
            if self.status(id) == Status::Cancelled {
                break;
            }
            self.hooks.update(id, Update::Prompt(&prompt));
            let mut preface = String::new();
            self.set(id, |s| preface = std::mem::take(&mut s.preface));
            let turn = self.turn(id, session.as_mut(), &format!("{preface}{prompt}"));
            let resume = session.resume_id();
            self.set(id, |s| s.resume = resume.or(s.resume.take()));
            if self.status(id) == Status::Cancelled {
                break;
            }
            match turn {
                Ok(text) => self.set(id, |s| s.info.result = text),
                Err(e) => {
                    session.stop();
                    return self.finish(id, Status::Error, Some(e));
                }
            }
            // The next follow-up, waiting up to `idle` for one when there is none.
            let next = {
                let mut subs = self.lock();
                let has = |subs: &Vec<Sub>| subs.iter().find(|s| s.info.id == id).is_some_and(|s| !s.queue.is_empty() || s.info.status == Status::Cancelled);
                if !has(&subs) {
                    if let Some(s) = subs.iter_mut().find(|s| s.info.id == id) {
                        s.info.status = Status::Done;
                        s.info.ended_at = Some(now_ms());
                    }
                    self.shared.1.notify_all();
                    drop(subs);
                    self.hooks.update(id, Update::Status(Status::Done));
                    subs = self.lock();
                    subs = self.shared.1.wait_timeout_while(subs, self.idle, |subs| !has(subs)).unwrap().0;
                }
                let Some(sub) = subs.iter_mut().find(|s| s.info.id == id) else { break };
                let next = sub.queue.pop_front().filter(|_| sub.info.status != Status::Cancelled);
                if next.is_none() {
                    // Under the same lock as the check: a follow-up from now on starts a new worker.
                    sub.running = false;
                    sub.stopper = None;
                }
                next
            };
            match next {
                Some(p) => prompt = p,
                None => {
                    session.stop();
                    return;
                }
            }
        }
        session.stop();
        self.finish(id, Status::Cancelled, None);
    }

    /// The worker ends: `status` (and `error` as the result) unless it was cancelled meanwhile.
    fn finish(&self, id: i64, status: Status, error: Option<String>) {
        let mut changed = false;
        self.set(id, |s| {
            s.running = false;
            s.stopper = None;
            // Follow-ups queued during a failed turn are dropped with it.
            s.queue.clear();
            s.info.waiting = false;
            if s.info.status != Status::Cancelled && s.info.status != status {
                s.info.status = status;
                s.info.ended_at = Some(now_ms());
                changed = true;
            }
            if let Some(e) = &error {
                s.info.result = e.clone();
            }
        });
        if changed {
            self.hooks.update(id, Update::Status(status));
        }
    }

    /// One turn. Ok(the text the agent wrote) or Err(what went wrong).
    fn turn(&self, id: i64, s: &mut dyn Session, prompt: &str) -> Result<String, String> {
        s.send(prompt).map_err(|e| format!("{e:#}"))?;
        let mut text = String::new();
        let mut error = None;
        loop {
            match s.next_event() {
                Some(Event::Permission { id: pid, action }) => {
                    self.set(id, |s| s.info.waiting = s.info.status == Status::Working);
                    if self.status(id) == Status::Cancelled {
                        return Err("cancelled".into());
                    }
                    self.hooks.update(id, Update::Status(Status::Working));
                    let allow = self.hooks.approve(id, action);
                    self.set(id, |s| s.info.waiting = false);
                    if self.status(id) == Status::Cancelled {
                        return Err("cancelled".into());
                    }
                    self.hooks.update(id, Update::Status(Status::Working));
                    if let Err(e) = s.respond(&pid, allow) {
                        error = Some(format!("{e:#}"));
                    }
                }
                Some(e) => {
                    self.hooks.update(id, Update::Event(&e));
                    match e {
                        Event::Text(t) => text.push_str(&t),
                        Event::Error(msg) => error = Some(msg),
                        Event::Done { .. } => return error.map_or(Ok(text), Err),
                        _ => {}
                    }
                }
                None => return Err(error.unwrap_or_else(|| "the agent stopped".into())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver, Sender};

    /// A session that answers each prompt with "echo: <prompt>" (auto) or with whatever the test pushes.
    struct Fake {
        tx: Sender<Option<Event>>,
        rx: Receiver<Option<Event>>,
        auto: bool,
    }

    impl Session for Fake {
        fn send(&mut self, prompt: &str) -> anyhow::Result<()> {
            if self.auto {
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
        fn stop(&mut self) {}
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
            Box::new(|_| Ok(()))
        }
    }

    #[derive(Default)]
    struct TestHooks {
        auto: bool,
        /// Senders of the manual sessions, in start order.
        manual: Mutex<Vec<Sender<Option<Event>>>>,
        starts: Mutex<Vec<(i64, Option<String>)>>,
        log: Mutex<Vec<(i64, String)>>,
    }

    impl Hooks for TestHooks {
        fn start(&self, _: &AgentKind, cfg: SessionConfig) -> anyhow::Result<Box<dyn Session>> {
            let (tx, rx) = channel();
            self.manual.lock().unwrap().push(tx.clone());
            self.starts.lock().unwrap().push((cfg.cwd.to_string_lossy().parse().unwrap_or(0), cfg.resume));
            Ok(Box::new(Fake { tx, rx, auto: self.auto }))
        }
        fn approve(&self, chat: i64, a: kite_perm::Action) -> bool {
            self.log.lock().unwrap().push((chat, format!("approve {}", a.tool)));
            true
        }
        fn update(&self, chat: i64, u: Update) {
            let line = match u {
                Update::Prompt(p) => format!("prompt {p}"),
                Update::Event(Event::Text(t)) => format!("text {t}"),
                Update::Event(_) => return,
                Update::Status(s) => format!("status {}", s.as_str()),
            };
            self.log.lock().unwrap().push((chat, line));
        }
    }

    fn spec(id: i64, parent: i64, task: &str) -> Spec {
        let cfg = SessionConfig { cwd: id.to_string().into(), ..Default::default() };
        Spec { id, parent, agent: "fake".into(), title: task.into(), model: "Fake High".into(), kind: AgentKind::ClaudeCode, cfg, task: task.into(), preface: "ctx\n".into() }
    }

    fn orchestra(auto: bool, idle_ms: u64) -> (Orchestra, Arc<TestHooks>) {
        let hooks = Arc::new(TestHooks { auto, ..Default::default() });
        (Orchestra::new(hooks.clone(), Duration::from_millis(idle_ms)), hooks)
    }

    const LONG: Duration = Duration::from_secs(5);

    #[test]
    fn start_wait_result() {
        let (o, hooks) = orchestra(true, 1000);
        o.check(1, 2).unwrap();
        o.start(spec(10, 1, "find hotels"));
        o.start(spec(11, 1, "find trains"));
        let mut done = Vec::new();
        while done.len() < 2 {
            for i in o.wait(1, &[], LONG) {
                if i.status == Status::Done && !done.contains(&i.id) {
                    done.push(i.id);
                }
            }
        }
        assert_eq!(o.info(10).unwrap().result, "echo: ctx\nfind hotels");
        assert_eq!(o.info(11).unwrap().depth, 1);
        let i = o.info(10).unwrap();
        assert!(i.started_at > 0 && i.ended_at.is_some_and(|e| e >= i.started_at), "a finished run keeps its times");
        assert_eq!((i.title.as_str(), i.model.as_str(), i.state()), ("find hotels", "Fake High", "done"));
        assert_eq!(o.list(1).len(), 2);
        assert!(o.list(10).is_empty());
        // Everything reported and nothing working: returns at once.
        let t = Instant::now();
        assert_eq!(o.wait(1, &[], LONG).len(), 2);
        assert!(t.elapsed() < Duration::from_secs(1));
        assert!(hooks.log.lock().unwrap().contains(&(10, "status done".into())));
    }

    #[test]
    fn simultaneous_starts_cannot_overbook_a_parent() {
        let (o, _) = orchestra(false, 1000);
        // Every MCP caller can pass its preflight before any child has been registered.
        let barrier = std::sync::Barrier::new(2 * MAX_CHILDREN);
        std::thread::scope(|pool| {
            for i in 0..2 * MAX_CHILDREN {
                let (o, barrier) = (&o, &barrier);
                pool.spawn(move || {
                    o.check(1, 1).unwrap();
                    barrier.wait();
                    o.start(spec(10 + i as i64, 1, "work"));
                });
            }
        });
        let children = o.list(1);
        o.cancel_children(1);
        assert_eq!(children.iter().filter(|s| s.status == Status::Working).count(), MAX_CHILDREN);
        assert_eq!(children.iter().filter(|s| s.status == Status::Error).count(), MAX_CHILDREN);
    }

    #[test]
    fn idle_child_cannot_bypass_the_limit_but_busy_child_can_queue() {
        let (o, hooks) = orchestra(false, 1000);
        o.start(spec(9, 1, "first"));
        let start = Instant::now();
        while hooks.manual.lock().unwrap().is_empty() {
            assert!(start.elapsed() < LONG);
            std::thread::yield_now();
        }
        hooks.manual.lock().unwrap()[0].send(Some(Event::Done { cost_usd: None })).unwrap();
        assert_eq!(o.wait(1, &[9], LONG)[0].status, Status::Done);
        for id in 10..10 + MAX_CHILDREN as i64 {
            o.start(spec(id, 1, "work"));
        }
        let queued = o.send(1, 10, "later");
        let extra = o.send(1, 9, "seventh");
        o.cancel_children(1);
        assert!(queued.is_ok());
        assert!(extra.is_err());
    }

    #[test]
    fn limits_depth_and_count() {
        let (o, _) = orchestra(false, 1000);
        o.check(1, MAX_CHILDREN).unwrap();
        assert!(o.check(1, MAX_CHILDREN + 1).is_err());
        for id in 10..16 {
            o.start(spec(id, 1, "work"));
        }
        assert!(o.check(1, 1).is_err(), "six working");
        // Depth: 1 -> 10 (depth 1) -> 20 (depth 2) -> no deeper.
        o.check(10, 1).unwrap();
        o.start(spec(20, 10, "deeper"));
        assert_eq!(o.info(20).unwrap().depth, 2);
        assert!(o.check(20, 1).unwrap_err().to_string().contains("deep"));
        // A finished one frees a slot.
        o.cancel(15);
        o.check(1, 1).unwrap();
        o.cancel_children(1);
        assert!(o.list(1).iter().all(|i| i.status == Status::Cancelled));
        assert_eq!(o.info(20).unwrap().status, Status::Cancelled, "cancel reaches grandchildren");
    }

    #[test]
    fn permissions_errors_and_cancel() {
        let (o, hooks) = orchestra(false, 1000);
        o.start(spec(10, 1, "t"));
        while hooks.manual.lock().unwrap().is_empty() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let tx = hooks.manual.lock().unwrap()[0].clone();
        let action = kite_perm::Action { agent: "fake".into(), tool: "Bash".into(), args: json!({}), project_root: None };
        tx.send(Some(Event::Permission { id: "p".into(), action })).unwrap();
        tx.send(Some(Event::Error("boom".into()))).unwrap();
        tx.send(Some(Event::Done { cost_usd: None })).unwrap();
        let infos = o.wait(1, &[10], LONG);
        assert_eq!((infos[0].status, infos[0].result.as_str()), (Status::Error, "boom"));
        assert!(hooks.log.lock().unwrap().contains(&(10, "approve Bash".into())));
        assert!(o.send(1, 10, "again").is_ok(), "an ended subagent restarts");
        assert!(o.send(2, 10, "x").is_err(), "only its parent steers it");

        // Cancel while it works: the session is stopped and stays cancelled.
        o.start(spec(11, 1, "long"));
        o.cancel(11);
        let infos = o.wait(1, &[11], LONG);
        assert_eq!(infos[0].status, Status::Cancelled);
        assert!(o.send(1, 11, "more").is_err());
    }

    #[test]
    fn follow_ups_queue_and_resume() {
        let (o, hooks) = orchestra(true, 300);
        o.start(spec(10, 1, "first"));
        o.wait(1, &[10], LONG);
        // While idle (process alive): the same session answers.
        o.send(1, 10, "second").unwrap();
        let i = o.wait(1, &[10], LONG);
        assert_eq!(i[0].result, "echo: second");
        // After the idle time the process ended: a new one resumes the conversation.
        std::thread::sleep(Duration::from_millis(700));
        o.send(1, 10, "third").unwrap();
        let i = o.wait(1, &[10], LONG);
        assert_eq!((i[0].status, i[0].result.as_str()), (Status::Done, "echo: third"));
        let starts = hooks.starts.lock().unwrap().clone();
        assert_eq!(starts, [(10, None), (10, Some("r1".into()))]);
        let prompts: Vec<String> = hooks.log.lock().unwrap().iter().filter(|(_, l)| l.starts_with("prompt")).map(|(_, l)| l.clone()).collect();
        assert_eq!(prompts, ["prompt first", "prompt second", "prompt third"]);
    }
}
