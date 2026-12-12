//! Live smoke tests against the agents installed on this machine. They cost a few cents.
//! cargo test -p kite-agents --test live -- --ignored --nocapture <name>
mod common;
use common::*;
use kite_agents::{start, AgentKind, Event, SessionConfig};
use std::sync::{Arc, Mutex};

fn cfg(dir: &std::path::Path) -> SessionConfig {
    SessionConfig { cwd: dir.to_path_buf(), session_dir: dir.join(".kite-session"), ..Default::default() }
}

fn assert_ok(events: &[Event]) {
    assert!(!events.iter().any(|e| matches!(e, Event::Error(_))), "{events:?}");
    assert!(matches!(events.last(), Some(Event::Done { .. })));
    assert!(text(events).contains("OK"), "{}", text(events));
}

#[test]
#[ignore]
fn claude_reply_ok() {
    let dir = tmp_dir("live-claude");
    let mut s = start(&AgentKind::ClaudeCode, SessionConfig { model: Some("claude-haiku-5-5".into()), ..cfg(&dir) }).unwrap();
    s.send("reply with OK").unwrap();
    assert_ok(&turn(s.as_mut(), false));
}

/// Write goes through --permission-prompt-tool mcp__kite__approve, served by the MCP stub.
#[test]
#[ignore]
fn claude_write_via_approve_tool() {
    let dir = tmp_dir("live-claude-perm");
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mcp_url = format!("{}/mcp", serve(mcp_stub(calls.clone(), "tok")));
    let c = SessionConfig { model: Some("claude-haiku-5-5".into()), mcp_url, mcp_token: "tok".into(), ..cfg(&dir) };
    let mut s = start(&AgentKind::ClaudeCode, c).unwrap();
    s.send("Use the Write tool to create kite.txt in the current directory containing exactly: hi. Then reply OK.").unwrap();
    let events = turn(s.as_mut(), false);
    assert_ok(&events);
    assert!(events.iter().any(|e| matches!(e, Event::ToolCall { name, .. } if name == "Write")));
    assert_eq!(std::fs::read_to_string(dir.join("kite.txt")).unwrap().trim(), "hi");
    let calls = calls.lock().unwrap();
    println!("approve calls: {calls:?}");
    assert!(calls.iter().any(|c| c["name"] == "approve" && c["arguments"]["tool_name"] == "Write"));
}

#[test]
#[ignore]
fn codex_reply_ok() {
    let dir = tmp_dir("live-codex");
    let mut s = start(&AgentKind::Codex, cfg(&dir)).unwrap();
    s.send("reply with OK").unwrap();
    assert_ok(&turn(s.as_mut(), false));
}

#[test]
#[ignore]
fn codex_permission_round_trip() {
    let dir = tmp_dir("live-codex-perm");
    let mut s = start(&AgentKind::Codex, cfg(&dir)).unwrap();
    s.send("Run exactly this shell command: echo hi > kite.txt . Then reply OK.").unwrap();
    let events = turn(s.as_mut(), true);
    assert_ok(&events);
    assert!(events.iter().any(|e| matches!(e, Event::Permission { action, .. } if action.agent == "codex")));
    assert_eq!(std::fs::read_to_string(dir.join("kite.txt")).unwrap().trim(), "hi");

    // Denied: the file must not appear.
    s.send("Run exactly this shell command: echo no > denied.txt . If it was declined, reply OK.").unwrap();
    let events = turn(s.as_mut(), false);
    assert!(events.iter().any(|e| matches!(e, Event::Permission { .. })));
    assert!(!dir.join("denied.txt").exists());
}

fn acp(name: &str) -> AgentKind {
    kite_agents::detect().into_iter().map(|i| i.kind).find(|k| matches!(k, AgentKind::Acp { name: n, .. } if n == name)).expect(name)
}

#[test]
#[ignore]
fn opencode_reply_ok() {
    let dir = tmp_dir("live-opencode");
    let mut s = start(&acp("opencode"), cfg(&dir)).unwrap();
    s.send("reply with OK").unwrap();
    assert_ok(&turn(s.as_mut(), false));
}

/// Prints which path the write took (session/request_permission, fs/write_text_file or the agent's own tool).
#[test]
#[ignore]
fn opencode_write_file() {
    let dir = tmp_dir("live-opencode-write");
    let mut s = start(&acp("opencode"), cfg(&dir)).unwrap();
    s.send("Create the file kite.txt in the current directory containing exactly: hi. Then reply OK.").unwrap();
    let events = turn(s.as_mut(), true);
    assert_ok(&events);
    assert_eq!(std::fs::read_to_string(dir.join("kite.txt")).unwrap().trim(), "hi");
}

#[test]
#[ignore]
fn kimi_reply_ok() {
    let dir = tmp_dir("live-kimi");
    let mut s = start(&acp("kimi"), cfg(&dir)).unwrap();
    s.send("reply with OK").unwrap();
    assert_ok(&turn(s.as_mut(), false));
}

#[test]
#[ignore]
fn gemini_reply_ok() {
    let dir = tmp_dir("live-gemini");
    let mut s = start(&acp("gemini"), cfg(&dir)).unwrap();
    s.send("reply with OK").unwrap();
    assert_ok(&turn(s.as_mut(), false));
}

/// Antigravity's models and efforts; a model it does not offer fails the start with its message.
#[test]
#[ignore]
fn antigravity_offer() {
    let AgentKind::Acp { command, .. } = acp("agy") else { unreachable!() };
    let o = kite_agents::acp_offer("agy", &command).unwrap();
    println!("{o:?}");
    assert!(o.models.iter().any(|m| m.id == "gemini-4-hydrogen-low"));
    assert!(o.efforts.iter().any(|e| e == "xhigh"));
    let dir = tmp_dir("live-agy-bogus");
    let err = start(&acp("agy"), SessionConfig { model: Some("bogus".into()), ..cfg(&dir) }).err().unwrap();
    assert!(err.to_string().contains("bogus"), "{err}");
}

#[test]
#[ignore]
fn antigravity_exact_model() {
    let dir = tmp_dir("live-agy-low");
    let c = SessionConfig { model: Some("gemini-4-hydrogen-low".into()), ..cfg(&dir) };
    let mut s = start(&acp("agy"), c).unwrap();
    s.send("Reply with OK").unwrap();
    let events = turn(s.as_mut(), false);
    assert_ok(&events);
    assert!(events.iter().any(|e| matches!(e, Event::Model(m) if m == "gemini-4-hydrogen-low")));
}

/// Instructions through `_meta.antigravity.systemPrompt.append`, then the session resumed in a second process.
#[test]
#[ignore]
fn antigravity_reply_and_resume() {
    let dir = tmp_dir("live-agy");
    let c = SessionConfig {
        model: Some("gemini-4-hydrogen-low".into()),
        system_prompt: "The secret word is PELICAN. When asked for the secret word, reply with it.".into(),
        ..cfg(&dir)
    };
    let mut s = start(&acp("agy"), c).unwrap();
    s.send("What is the secret word? Reply with only the word.").unwrap();
    let events = turn(s.as_mut(), false);
    assert!(matches!(events.last(), Some(Event::Done { .. })), "{events:?}");
    assert!(text(&events).contains("PELICAN"), "{}", text(&events));
    let id = s.resume_id().expect("resume id");
    s.stop();

    let c = SessionConfig { model: Some("gemini-4-hydrogen-low".into()), resume: Some(id.clone()), ..cfg(&dir) };
    let mut s = start(&acp("agy"), c).unwrap();
    assert_eq!(s.resume_id(), Some(id));
    s.send("What did you reply last time? Reply with only that.").unwrap();
    let events = turn(s.as_mut(), false);
    assert!(text(&events).contains("PELICAN"), "{}", text(&events));
}

/// Needs Ollama on :11434. KITE_OLLAMA_MODEL picks the model.
#[test]
#[ignore]
fn ollama_reply_ok() {
    let dir = tmp_dir("live-ollama");
    let model = std::env::var("KITE_OLLAMA_MODEL").unwrap_or("qwen3:4b".into());
    let kind = AgentKind::OpenAi { base_url: "http://localhost:11434/v1".into(), model };
    let mut s = start(&kind, cfg(&dir)).unwrap();
    s.send("reply with OK").unwrap();
    assert_ok(&turn(s.as_mut(), false));
}
