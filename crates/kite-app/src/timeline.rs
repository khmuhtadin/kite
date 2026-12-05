//! A chat's timeline: its tool calls with their time, and for browser steps a small picture of the page after
//! the action. Kept under the data dir as `sessions/<chat>/steps/steps.json` and `<step id>.jpg`, the newest
//! 200 steps per chat; a chat that is gone takes its steps with it (`prune`).
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{LazyLock, Mutex},
};

const CAP: usize = 200;

/// contract.luau `TimelineStep` (there `shot` is the picture's path).
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Step {
    pub id: u64,
    pub tool: String,
    pub summary: String,
    /// Unix seconds.
    pub at: u64,
    pub shot: bool,
}

pub struct Timeline {
    root: PathBuf,
    /// The chats read from disk so far.
    chats: HashMap<i64, Vec<Step>>,
}

impl Timeline {
    /// `root` is the data dir.
    pub fn new(root: PathBuf) -> Timeline {
        Timeline { root, chats: HashMap::new() }
    }

    fn dir(&self, chat: i64) -> PathBuf {
        self.root.join("sessions").join(chat.to_string()).join("steps")
    }

    fn shot_path(&self, chat: i64, id: u64) -> PathBuf {
        self.dir(chat).join(format!("{id}.jpg"))
    }

    /// The chat's steps, oldest first.
    pub fn steps(&mut self, chat: i64) -> &mut Vec<Step> {
        let file = self.dir(chat).join("steps.json");
        self.chats.entry(chat).or_insert_with(|| {
            std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
        })
    }

    fn save(&mut self, chat: i64) {
        let dir = self.dir(chat);
        let steps = serde_json::to_vec(self.steps(chat)).unwrap();
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(dir.join("steps.json"), steps)) {
            eprintln!("kite: timeline of chat {chat}: {e}");
        }
    }

    /// A tool call at `at`. Beyond `CAP` the oldest steps go, with their pictures.
    pub fn push(&mut self, chat: i64, tool: &str, summary: &str, at: u64) {
        let steps = self.steps(chat);
        let id = steps.last().map_or(1, |s| s.id + 1);
        steps.push(Step { id, tool: tool.into(), summary: summary.into(), at, shot: false });
        let extra = steps.len().saturating_sub(CAP);
        let dropped: Vec<Step> = steps.drain(..extra).collect();
        for old in dropped.iter().filter(|s| s.shot) {
            let _ = std::fs::remove_file(self.shot_path(chat, old.id));
        }
        self.save(chat);
    }

    /// The page after the chat's latest `tool` call (kite-mcp's name: "click"; the agent's may be
    /// "mcp__kite__click"). False: the chat has no such step waiting for its picture.
    pub fn add_shot(&mut self, chat: i64, tool: &str, jpeg: &[u8]) -> bool {
        let Some(id) = self.steps(chat).iter().rev().find(|s| !s.shot && crate::agent_runner::short_tool(&s.tool) == tool).map(|s| s.id) else {
            return false;
        };
        if let Err(e) = std::fs::write(self.shot_path(chat, id), jpeg) {
            eprintln!("kite: timeline picture of chat {chat}: {e}");
            return false;
        }
        self.steps(chat).iter_mut().find(|s| s.id == id).unwrap().shot = true;
        self.save(chat);
        true
    }

    /// `kite.timeline` for the chat.
    pub fn json(&mut self, chat: i64) -> Json {
        let steps = self.steps(chat).clone();
        let list = steps.iter().map(|s| {
            let shot = s.shot.then(|| self.shot_path(chat, s.id).to_string_lossy().into_owned());
            json!({"id": s.id, "tool": s.tool, "summary": s.summary, "at": s.at, "shot": shot})
        });
        Json::Array(list.collect())
    }

    /// Delete the steps of every chat not in `keep`.
    pub fn prune(&mut self, keep: &[i64]) {
        self.chats.retain(|chat, _| keep.contains(chat));
        let Ok(entries) = std::fs::read_dir(self.root.join("sessions")) else { return };
        for entry in entries.flatten() {
            let chat: Option<i64> = entry.file_name().to_str().and_then(|n| n.parse().ok());
            if chat.is_some_and(|c| !keep.contains(&c)) {
                let _ = std::fs::remove_dir_all(entry.path().join("steps"));
            }
        }
    }
}

/// "click e12" for a step: the tool without its MCP prefix, then what it acts on.
pub fn line(step: &Step) -> String {
    crate::agent_runner::step_line(&step.tool, &step.summary)
}

static TIMELINE: LazyLock<Mutex<Timeline>> = LazyLock::new(|| Mutex::new(Timeline::new(crate::data_dir())));

/// The app's timeline (any thread).
pub fn with<R>(f: impl FnOnce(&mut Timeline) -> R) -> R {
    f(&mut TIMELINE.lock().unwrap())
}

/// A tool call of chat `chat`, now (any thread).
pub fn record(chat: i64, tool: &str, summary: &str) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    with(|t| t.push(chat, tool, summary, now));
    crate::activity::changed();
}

/// At launch: steps of chats that are no longer in kite.db go.
pub fn prune() {
    if let Some(chats) = crate::store_glue::with(|s| s.list_chats()) {
        let keep: Vec<i64> = chats.iter().map(|c| c.id).collect();
        with(|t| t.prune(&keep));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kite-timeline-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn steps_are_kept_on_disk_with_their_pictures() {
        let root = temp("store");
        let mut t = Timeline::new(root.clone());
        t.push(7, "Bash", "ls", 100);
        t.push(7, "mcp__kite__click", "e12", 101);
        t.push(7, "mcp__kite__click", "e13", 102);
        // The picture goes to the latest click without one; a tool the chat never called has no step.
        assert!(t.add_shot(7, "click", b"jpeg-1"));
        assert!(t.add_shot(7, "click", b"jpeg-2"));
        assert!(!t.add_shot(7, "click", b"jpeg-3"));
        assert!(!t.add_shot(7, "hover", b"jpeg"));
        assert_eq!(std::fs::read(root.join("sessions/7/steps/3.jpg")).unwrap(), b"jpeg-1");
        assert_eq!(std::fs::read(root.join("sessions/7/steps/2.jpg")).unwrap(), b"jpeg-2");

        // Read back by a new Timeline (the next launch).
        let mut again = Timeline::new(root.clone());
        let json = again.json(7);
        assert_eq!(json[0], json!({"id": 1, "tool": "Bash", "summary": "ls", "at": 100, "shot": null}));
        assert_eq!(json[2]["shot"], json!(root.join("sessions/7/steps/3.jpg").to_string_lossy()));
        assert_eq!(again.json(8), json!([]));
        assert_eq!(line(&again.steps(7)[1]), "click e12");
        assert_eq!(line(&Step { id: 1, tool: "snapshot".into(), summary: "snapshot".into(), at: 0, shot: false }), "snapshot");
        // Codex's MCP calls: the server prefix goes, the name is not said twice.
        let codex = |tool: &str, summary: &str| line(&Step { id: 1, tool: tool.into(), summary: summary.into(), at: 0, shot: false });
        assert_eq!(codex("mcp__kite__scroll", ""), "scroll");
        assert_eq!(codex("mcp__kite__scroll", "mcp__kite__scroll"), "scroll");
        assert_eq!(codex("mcp__my_server__do__it", "x"), "do__it x");
        assert_eq!(codex("Bash", "ls"), "Bash ls");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_cap_drops_the_oldest_steps_and_their_pictures() {
        let root = temp("cap");
        let mut t = Timeline::new(root.clone());
        t.push(1, "click", "first", 0);
        assert!(t.add_shot(1, "click", b"jpeg"));
        let first = root.join("sessions/1/steps/1.jpg");
        assert!(first.exists());
        for i in 0..CAP as u64 {
            t.push(1, "click", "next", i);
        }
        assert_eq!(t.steps(1).len(), CAP);
        assert_eq!((t.steps(1)[0].id, t.steps(1)[CAP - 1].id), (2, CAP as u64 + 1));
        assert!(!first.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn prune_removes_the_steps_of_chats_that_are_gone() {
        let root = temp("prune");
        let mut t = Timeline::new(root.clone());
        t.push(1, "click", "a", 0);
        t.push(2, "click", "b", 0);
        // What else a chat's session folder holds stays.
        std::fs::write(root.join("sessions/2/claude-mcp.json"), "{}").unwrap();
        t.prune(&[1]);
        assert!(root.join("sessions/1/steps/steps.json").exists());
        assert!(!root.join("sessions/2/steps").exists());
        assert!(root.join("sessions/2/claude-mcp.json").exists());
        assert_eq!(t.json(2), json!([]));
        assert_eq!(t.json(1).as_array().unwrap().len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
}
