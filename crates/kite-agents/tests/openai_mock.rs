//! OpenAI-compatible loop against a local mock provider and MCP stub.
mod common;
use common::*;
use kite_agents::{start, AgentKind, Event, SessionConfig};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

fn sse(chunks: &[Value]) -> String {
    let mut s: String = chunks.iter().map(|c| format!("data: {c}\n\n")).collect();
    s.push_str("data: [DONE]\n\n");
    s
}

fn tool_call(id: &str, name: &str, args: Value) -> String {
    sse(&[
        json!({"choices": [{"index": 0, "delta": {"role": "assistant", "tool_calls": [{"index": 0, "id": id, "type": "function", "function": {"name": name, "arguments": ""}}]}}]}),
        json!({"choices": [{"index": 0, "delta": {"tool_calls": [{"index": 0, "function": {"arguments": args.to_string()}}]}}]}),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]}),
    ])
}

#[test]
fn loop_with_tools_and_permissions() {
    let mcp_calls = Arc::new(Mutex::new(Vec::new()));
    let mcp_url = format!("{}/mcp", serve(mcp_stub(mcp_calls.clone(), "tok")));

    let requests: Arc<Mutex<Vec<Value>>> = Arc::default();
    let reqs = requests.clone();
    let provider = serve(Arc::new(move |r: &Req| {
        assert_eq!(r.path, "/v1/chat/completions");
        assert_eq!(r.auth, "Bearer sk-test");
        let mut reqs = reqs.lock().unwrap();
        reqs.push(r.body.clone());
        let body = match reqs.len() {
            1 => tool_call("call_1", "write_file", json!({"path": "out.txt", "content": "hi"})),
            2 => tool_call("call_2", "tabs", json!({})),
            3 => tool_call("call_3", "bash", json!({"command": "echo nope > denied.txt"})),
            _ => sse(&[json!({"choices": [{"index": 0, "delta": {"content": "O"}}]}), json!({"choices": [{"index": 0, "delta": {"content": "K"}}]})]),
        };
        (200, "text/event-stream", body)
    }));

    let dir = tmp_dir("openai");
    let cfg = SessionConfig {
        cwd: dir.clone(),
        mcp_url,
        mcp_token: "tok".into(),
        model: None,
        api_key: Some("sk-test".into()),
        ..Default::default()
    };
    let kind = AgentKind::OpenAi { base_url: format!("{provider}/v1"), model: "mock".into() };
    let mut s = start(&kind, cfg).unwrap();
    s.send("write hi to out.txt").unwrap();

    let mut events = Vec::new();
    while let Some(e) = s.next_event() {
        if let Event::Permission { id, action } = &e {
            assert_eq!(action.agent, "openai");
            assert_eq!(action.project_root.as_deref(), Some(dir.as_path()));
            // Nothing ran before the answer.
            if id == "call_1" {
                assert!(!dir.join("out.txt").exists());
            }
            s.respond(id, id != "call_3").unwrap();
        }
        let done = matches!(e, Event::Done { .. });
        events.push(e);
        if done {
            break;
        }
    }

    assert_eq!(std::fs::read_to_string(dir.join("out.txt")).unwrap(), "hi");
    assert!(!dir.join("denied.txt").exists());
    assert_eq!(text(&events), "OK");
    let results: Vec<(String, bool)> =
        events.iter().filter_map(|e| if let Event::ToolResult { output, is_error, .. } = e { Some((output.clone(), *is_error)) } else { None }).collect();
    assert_eq!(results[1], ("1 tab: https://example.com".to_string(), false));
    assert_eq!(results[2], ("denied by user".to_string(), true));

    // The browser tool came from MCP; `approve` is not offered to the model.
    let reqs = requests.lock().unwrap();
    let names: Vec<&str> = reqs[0]["tools"].as_array().unwrap().iter().map(|t| t["function"]["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"tabs") && names.contains(&"bash") && !names.contains(&"approve"));
    // Tool results went back to the model.
    let last = reqs.last().unwrap()["messages"].as_array().unwrap();
    assert!(last.iter().any(|m| m["role"] == "tool" && m["tool_call_id"] == "call_3" && m["content"] == "denied by user"));
    assert_eq!(mcp_calls.lock().unwrap().len(), 1);
    s.stop();
}

#[test]
fn provider_error_ends_turn() {
    let provider = serve(Arc::new(|_r: &Req| (401, "application/json", r#"{"error":{"message":"bad key"}}"#.to_string())));
    let kind = AgentKind::OpenAi { base_url: format!("{provider}/v1"), model: "mock".into() };
    let mut s = start(&kind, SessionConfig { cwd: std::env::temp_dir(), ..Default::default() }).unwrap();
    s.send("hi").unwrap();
    let events = turn(s.as_mut(), true);
    assert!(matches!(&events[..], [Event::Error(m), Event::Done { .. }] if m.contains("bad key")));
}
