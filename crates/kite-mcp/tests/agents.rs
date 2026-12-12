//! The agent tools (agents_*, board_*, project_*, tabs_handoff) and agent tabs, with a fake Orchestra.
mod common;
use common::{Notes, Recorder};
use kite_mcp::agents::{Orchestra, NAMES};
use kite_mcp::{Browser, Server, TabId, TabInfo};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

/// Tab 3 is in profile "work", as are chat 7's tabs; `open` records the profile asked for.
#[derive(Default)]
struct Tabs(Mutex<Vec<String>>);

impl Browser for Tabs {
    fn tabs(&self) -> Vec<TabInfo> {
        let profile = |id| if id == 3 { "work" } else { "default" };
        (1..=3).map(|id| TabInfo { id, url: format!("https://t{id}/"), title: String::new(), active: id == 1, profile: profile(id).into() }).collect()
    }
    fn open(&self, _: &str, profile: &str) -> anyhow::Result<TabId> {
        self.0.lock().unwrap().push(profile.into());
        anyhow::bail!("no browser")
    }
    fn chat_profile(&self, chat: Option<&str>) -> String {
        if chat == Some("7") { "work" } else { "default" }.into()
    }
    fn cdp(&self, _: TabId) -> anyhow::Result<Arc<dyn kite_automation::Cdp>> {
        anyhow::bail!("no browser")
    }
    fn close(&self, _: TabId) -> anyhow::Result<()> {
        anyhow::bail!("no browser")
    }
}

/// Records calls; chat 7 owns work tab 3.
#[derive(Default)]
struct Fake(Mutex<Vec<(i64, String, Value)>>);

impl Orchestra for Fake {
    fn call(&self, chat: i64, tool: &str, args: &Value) -> anyhow::Result<String> {
        self.0.lock().unwrap().push((chat, tool.into(), args.clone()));
        Ok(format!("ran {tool}"))
    }
    fn tab_opened(&self, _: i64, _: TabId) {}
    fn owns(&self, chat: i64, tab: TabId) -> bool {
        chat == 7 && tab == 3
    }
}

/// The one Orchestra of this test process (set once).
fn fake() -> Arc<Fake> {
    static FAKE: std::sync::OnceLock<Arc<Fake>> = std::sync::OnceLock::new();
    FAKE.get_or_init(|| {
        let f = Arc::new(Fake::default());
        kite_mcp::agents::set_orchestra(f.clone());
        f
    })
    .clone()
}

fn call(server: &Server, chat: Option<&str>, name: &str, args: Value) -> Value {
    let msg = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}});
    server.handle(&msg, chat).unwrap()["result"].clone()
}

#[test]
fn agent_tools() {
    let fake = fake();
    let rec = Arc::new(Recorder::default());
    let server = Server::new(Arc::new(Tabs::default()), rec.clone(), Arc::new(Notes::default()), Arc::new(NoControl));

    let listed = server.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}), None).unwrap();
    let names: Vec<&str> = listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    for n in NAMES {
        assert!(names.contains(n), "{n} listed");
    }

    let out = call(&server, Some("7"), "agents_start", json!({"tasks": [{"task": "find hotels"}]}));
    assert_eq!(out["content"][0]["text"], "ran agents_start");
    let calls = fake.0.lock().unwrap().clone();
    let (chat, tool, args) = calls.iter().find(|c| c.0 == 7).unwrap();
    assert_eq!((*chat, tool.as_str()), (7, "agents_start"));
    assert_eq!(args["tasks"][0]["task"], "find hotels");
    // Every call goes through the Approver with the chat.
    let seen = rec.seen.lock().unwrap().last().unwrap().clone();
    assert_eq!(seen.tool, "agents_start");
    assert_eq!(rec.chats.lock().unwrap().last().unwrap().as_deref(), Some("7"));

    // An agent from outside Kite (no chat) cannot use them.
    let out = call(&server, None, "board_read", json!({}));
    assert_eq!(out["isError"], true);

    // `tabs` with mine: only the chat's tabs.
    let out = call(&server, Some("7"), "tabs", json!({"mine": true}));
    let tabs: Vec<TabInfo> = serde_json::from_str(out["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(tabs.iter().map(|t| t.id).collect::<Vec<_>>(), [3]);
    let out = call(&server, Some("7"), "tabs", json!({}));
    let tabs: Vec<TabInfo> = serde_json::from_str(out["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0].profile, "work");
}

#[test]
fn denied_agent_tools_do_not_run() {
    let fake = fake();
    let rec = Arc::new(Recorder { deny: vec!["agents_cancel".into()], ..Default::default() });
    let server = Server::new(Arc::new(Tabs::default()), rec, Arc::new(Notes::default()), Arc::new(NoControl));
    let out = call(&server, Some("9"), "agents_cancel", json!({"id": 3}));
    assert_eq!(out["isError"], true);
    assert!(out["content"][0]["text"].as_str().unwrap().contains("denied"));
    assert!(!fake.0.lock().unwrap().iter().any(|c| c.0 == 9));
}

#[test]
fn chats_open_tabs_in_their_profile() {
    let tabs = Arc::new(Tabs::default());
    let server = Server::new(tabs.clone(), Arc::new(Recorder::default()), Arc::new(Notes::default()), Arc::new(NoControl));
    call(&server, Some("7"), "open", json!({"url": "https://a.com/"}));
    call(&server, None, "open", json!({"url": "https://a.com/"}));
    // `request` reuses a tab on the site only in the chat's profile: none here, so it opens one in "work".
    call(&server, Some("7"), "request", json!({"url": "https://t1/x"}));
    assert_eq!(*tabs.0.lock().unwrap(), ["work", "default", "work"]);
    let out = call(&server, Some("7"), "tabs", json!({}));
    let listed: Vec<TabInfo> = serde_json::from_str(out["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].profile, "work");
}

struct NoControl;
impl kite_mcp::KiteControl for NoControl {
    fn run(&self, tool: &str, _args: &serde_json::Value) -> anyhow::Result<String> {
        anyhow::bail!("no kite control in this test: {tool}")
    }
}
