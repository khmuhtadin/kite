//! Page summary: the active tab's text (kite-automation) to a one-shot run of the cheapest agent
//! (Claude haiku, a Codex mini model, the first provider, else an ACP agent), shown in the panel as
//! `kite.page_summary`. Also `ask_about_page`, the new-tab page's "Ask about this page".
use crate::{agent_runner, ai, cdp::TabCdp, main_thread, tabs};
use kite_agents::{AgentKind, Event, SessionConfig};
use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};

static RUN: AtomicU64 = AtomicU64::new(0);

/// `summarize_page`, no arg: the active tab.
pub fn summarize() {
    if !ai::enabled() {
        return;
    }
    let Some(tab) = tabs::SNAPSHOT.lock().unwrap().iter().find(|t| t.active).cloned() else { return };
    let Some(agent) = agent_runner::cheapest_agent() else {
        agent_runner::notice(json!({"text": "No agent to summarize with", "kind": "error"}));
        return;
    };
    let base = json!({"tab": tab.id, "url": tab.url, "title": tab.title});
    let publish = move |status: &str, text: &str| {
        let mut v = base.clone();
        v["status"] = json!(status);
        v["text"] = json!(text);
        agent_runner::set_shared("kite.page_summary", v);
    };
    publish("working", "");
    agent_runner::open_panel();
    std::thread::spawn(move || {
        let result = kite_automation::Page::new(&TabCdp { tab: tab.id }).text().and_then(|text| {
            let text: String = crate::vault::scrub(tab.id, text).chars().take(30_000).collect();
            let prompt = format!(
                "Summarize this web page for the user in at most 6 short bullet points, then one line on what they can do \
                 there. Plain markdown, no preamble. Do not use tools.\n\n<page>\n{text}\n</page>"
            );
            one_shot(agent, &prompt)
        });
        main_thread::run(move || match result {
            Ok(text) => publish("done", &text),
            Err(e) => publish("error", &format!("{e:#}")),
        });
    });
}

/// One prompt, no tools (no MCP; any permission request is refused). Returns the reply text.
pub fn one_shot((kind, api_key, model): (AgentKind, Option<String>, Option<String>), prompt: &str) -> anyhow::Result<String> {
    let n = RUN.fetch_add(1, Ordering::Relaxed);
    let dir = crate::data_dir().join("oneshot");
    std::fs::create_dir_all(&dir)?;
    let cfg = SessionConfig { cwd: dir.clone(), model, api_key, session_dir: dir.join(format!("s{n}")), ..Default::default() };
    let mut s = kite_agents::start(&kind, cfg)?;
    s.send(prompt)?;
    let mut text = String::new();
    loop {
        match s.next_event() {
            Some(Event::Text(t)) => text.push_str(&t),
            Some(Event::Permission { id, .. }) => {
                let _ = s.respond(&id, false);
            }
            Some(Event::Error(e)) => {
                s.stop();
                anyhow::bail!(e);
            }
            Some(Event::Done { .. }) | None => break,
            Some(_) => {}
        }
    }
    s.stop();
    Ok(text.trim().to_string())
}

/// `ask_about_page` arg: string (the question): asks the open chat's agent; the active tab is in its context.
pub fn ask(question: &str) {
    if question.trim().is_empty() {
        return;
    }
    agent_runner::open_panel();
    agent_runner::send_message(format!("About the active tab: {}", question.trim()));
}
