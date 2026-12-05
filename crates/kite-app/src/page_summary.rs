//! Page summary: the active tab's text (kite-automation) to a one-shot run of the cheapest agent
//! (Claude haiku, a Codex mini model, a provider, else an ACP agent; the next one when it fails), shown in the panel as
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
    let agents = agent_runner::one_shot_agents();
    if agents.is_empty() {
        agent_runner::notice(json!({"text": "No agent to summarize with", "kind": "error"}));
        return;
    }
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
            one_shot_any(&agents, &prompt).map(|(reply, by)| reply + &answered_by(&agents, &by))
        });
        main_thread::run(move || match result {
            Ok(text) => publish("done", &text),
            Err(e) => publish("error", &format!("{e:#}")),
        });
    });
}

/// The first agent's reply; when it fails (an error, or nothing said: a rate limit), the second agent's, once.
/// Ok: the reply and the index of the agent that gave it.
pub fn first_answer<A>(agents: &[A], ask: impl Fn(&A) -> anyhow::Result<String>) -> anyhow::Result<(String, usize)> {
    let mut failed = Vec::new();
    for (i, a) in agents.iter().take(2).enumerate() {
        match ask(a) {
            Ok(reply) if !reply.trim().is_empty() => return Ok((reply, i)),
            Ok(_) => failed.push("no answer".to_string()),
            Err(e) => failed.push(format!("{e:#}")),
        }
    }
    anyhow::ensure!(!failed.is_empty(), "no agent to answer with");
    anyhow::bail!("{}", failed.join("; then: "))
}

/// `prompt` to the cheapest agent, else the next one (`agents`: `agent_runner::one_shot_agents()`). Ok: the reply,
/// and the name of the agent that gave it when that was not the first.
pub fn one_shot_any(agents: &[agent_runner::OneShotAgent], prompt: &str) -> anyhow::Result<(String, Option<String>)> {
    let (reply, i) = first_answer(agents, |a| {
        let r = one_shot((a.kind.clone(), a.api_key.clone(), a.model.clone()), prompt);
        if let Err(e) = &r {
            eprintln!("kite: one-shot with {}: {e:#}", a.name);
        }
        r
    })?;
    Ok((reply, (i > 0).then(|| agents[i].name.clone())))
}

/// " (answered by Codex: Claude Code failed)" when a fallback agent answered, else "".
pub fn answered_by(agents: &[agent_runner::OneShotAgent], by: &Option<String>) -> String {
    match (by, agents.first()) {
        (Some(by), Some(first)) => format!("\n\n_Answered by {by}: {} failed._", first.name),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::first_answer;

    #[test]
    fn the_next_agent_answers_once_when_the_first_fails() {
        let ok = first_answer(&["claude", "codex"], |a| Ok(format!("hi from {a}"))).unwrap();
        assert_eq!(ok, ("hi from claude".to_string(), 0));
        let limited = |a: &&str| if *a == "claude" { anyhow::bail!("rate limited") } else { Ok(format!("hi from {a}")) };
        assert_eq!(first_answer(&["claude", "codex", "acp"], limited).unwrap(), ("hi from codex".to_string(), 1));
        // An empty reply counts as a failure; only one other agent is tried.
        let tried = std::cell::RefCell::new(Vec::new());
        let e = first_answer(&["claude", "codex", "acp"], |a| {
            tried.borrow_mut().push(*a);
            if *a == "claude" { Ok(" ".into()) } else { anyhow::bail!("{a} down") }
        })
        .unwrap_err();
        assert_eq!(*tried.borrow(), ["claude", "codex"]);
        assert_eq!(format!("{e}"), "no answer; then: codex down");
        assert!(first_answer::<&str>(&[], |_| Ok("x".into())).is_err());
    }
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
