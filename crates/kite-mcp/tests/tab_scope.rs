//! Synthetic chats and private handoffs. No account, mailbox or network.
mod common;
use common::{Kite, Notes, Recorder};
use kite_mcp::{Browser, Panel, Server, TabId, TabInfo};
use serde_json::{json, Value};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

struct Tabs(Mutex<Vec<TabInfo>>);

impl Default for Tabs {
    fn default() -> Self {
        let tabs = (1..=3).map(|id| TabInfo {
            id,
            title: format!("Tab {id}"),
            url: format!("https://test{id}.example/verify?code=fixture-private"),
            active: id == 1,
            profile: if id == 3 { "work" } else { "default" }.into(),
        }).collect();
        Self(Mutex::new(tabs))
    }
}

impl Browser for Tabs {
    fn tabs(&self) -> Vec<TabInfo> {
        self.0.lock().unwrap().clone()
    }
    fn chat_profile(&self, chat: Option<&str>) -> String {
        if chat == Some("3") { "work" } else { "default" }.into()
    }
    fn open(&self, _: &str, _: &str) -> anyhow::Result<TabId> {
        panic!("unexpected new tab")
    }
    fn cdp(&self, _: TabId) -> anyhow::Result<Arc<dyn kite_automation::Cdp>> {
        panic!("no CDP access expected")
    }
    fn close(&self, _: TabId) -> anyhow::Result<()> {
        panic!("unexpected close")
    }
    fn sms_codes(&self, _: i64) -> anyhow::Result<String> {
        panic!("private handoff must never touch Messages")
    }
    fn dialog(&self, tab: TabId) -> Option<String> {
        Some(format!("tab {tab} dialog"))
    }
}

fn server(tabs: Arc<Tabs>) -> Server {
    Server::new(tabs, Arc::new(Recorder::default()), Arc::new(Notes::default()), Arc::new(Kite::default()))
}

fn call(server: &Server, chat: &str, name: &str, args: Value) -> Value {
    let msg = json!({"jsonrpc":"2.0", "id":1, "method":"tools/call", "params":{"name":name, "arguments":args}});
    server.handle(&msg, Some(chat)).unwrap()["result"].clone()
}

#[test]
fn parallel_chats_do_not_borrow_tabs_or_cross_profiles() {
    let tabs = Arc::new(Tabs::default());
    let server = server(tabs.clone());
    let listed = call(&server, "1", "tabs", json!({}));
    assert!(!listed.to_string().contains("fixture-private"));
    assert!(!listed.to_string().contains("test3.example"));
    let dialog = |chat, args| call(&server, chat, "dialog", args)["content"][0]["text"].as_str().unwrap().to_owned();
    assert!(dialog("1", json!({"tab":2})).contains("tab 2 dialog"));
    assert!(dialog("2", json!({})).contains("tab 1 dialog"));
    assert!(dialog("3", json!({})).contains("tab 3 dialog"));
    assert!(dialog("1", json!({})).contains("tab 2 dialog"));

    for name in ["click", "network", "dialog", "autofill", "request", "verify_in_tab"] {
        let r = call(&server, "1", name, json!({"tab":3,"url":"https://test3.example/path"}));
        assert_eq!(r["isError"], true, "{name}: {r}");
        assert!(r["content"][0]["text"].as_str().unwrap().contains("profile"));
    }
    let bad = call(&server, "1", "dialog", json!({"tab":"3"}));
    assert_eq!(bad["isError"], true);
    assert!(dialog("1", json!({})).contains("tab 2 dialog"));
    tabs.0.lock().unwrap().retain(|t| t.id != 2);
    assert_eq!(call(&server, "1", "dialog", json!({}))["isError"], true, "no fallback after close");
    assert!(dialog("1", json!({"tab":1})).contains("tab 1 dialog"));
}

struct PrivatePanel {
    questions: mpsc::Sender<Value>,
    answers: Mutex<mpsc::Receiver<Option<String>>>,
}

impl Panel for PrivatePanel {
    fn show(&self, _: Option<&str>, _: &str, _: Value) -> anyhow::Result<()> {
        unreachable!()
    }
    fn propose_automation(&self, _: Option<&str>, _: Value) -> anyhow::Result<String> {
        unreachable!()
    }
    fn ask(&self, _: Option<&str>, questions: Value) -> anyhow::Result<Vec<Option<String>>> {
        self.questions.send(questions).unwrap();
        Ok(vec![self.answers.lock().unwrap().recv_timeout(Duration::from_secs(3))?])
    }
}

#[test]
fn private_handoff_is_exclusive_and_never_echoes_a_code_or_link() {
    let tabs = Arc::new(Tabs::default());
    let server = Arc::new(server(tabs.clone()));
    let (questions, rx) = mpsc::channel();
    let (tx, answers) = mpsc::channel();
    kite_mcp::set_panel(Arc::new(PrivatePanel { questions, answers: Mutex::new(answers) }));
    let list = server.handle(&json!({"jsonrpc":"2.0", "id":1, "method":"tools/list"}), Some("1")).unwrap();
    let tools = list["result"]["tools"].as_array().unwrap();
    for name in ["sms_codes", "verify_in_tab"] {
        assert!(tools.iter().any(|t| t["name"] == name), "{name} remains available");
    }
    for (answer, redirect) in [(Some("Done"), false), (Some("Stop"), false), (None, false), (Some("fixture-private"), false), (Some("Done"), true)] {
        let worker = server.clone();
        let step = std::thread::spawn(move || call(&worker, "1", "verify_in_tab", json!({"tab":2})));
        let q = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let prompt_ids = || kite_mcp::tabs_for_prompt(&tabs.tabs(), "default").iter().map(|t| t.id).collect::<Vec<_>>();
        assert!(kite_mcp::is_verifying(2));
        assert!(!kite_mcp::is_verifying(1));
        assert_eq!(prompt_ids(), [1], "no private or other-profile metadata in a parallel chat prompt");
        assert_eq!(q[0]["allow_text"], false);
        assert_eq!(q[0]["options"], json!(["Done","Stop"]));
        assert!(!q.to_string().contains("fixture-private"));
        assert!(q.to_string().contains("https://test2.example"));
        assert_eq!(call(&server, "2", "dialog", json!({"tab":2}))["isError"], true);
        let recording = call(&server, "2", "network", json!({"tab":2, "seconds":0}));
        assert_eq!(recording["isError"], true);
        assert!(recording.to_string().contains("tab is busy"));
        assert_ne!(call(&server, "2", "dialog", json!({"tab":1}))["isError"], true);
        if redirect {
            tabs.0.lock().unwrap()[1].url = "https://other.example/".into();
        }
        tx.send(answer.map(String::from)).unwrap();
        let r = step.join().unwrap();
        assert!(!kite_mcp::is_verifying(2));
        assert_eq!(prompt_ids(), [1, 2], "release privacy guard on completion, cancel or redirect");
        assert_eq!(r["isError"] == true, answer != Some("Done") || redirect);
        assert!(!r.to_string().contains("fixture-private"));
    }
}
