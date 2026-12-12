//! One question, one answer, no tools: for small jobs like grouping tabs.
//! Claude Code runs its cheapest model (`claude-haiku-5-5`); an OpenAI-compatible
//! provider its configured model.
use crate::{proc, AgentKind};
use serde_json::{json, Value};
use std::io::{Read, Write};

pub fn one_shot(kind: &AgentKind, api_key: Option<&str>, prompt: &str) -> anyhow::Result<String> {
    match kind {
        AgentKind::ClaudeCode => claude(prompt),
        AgentKind::OpenAi { base_url, model } => openai(base_url, model, api_key, prompt),
        _ => anyhow::bail!("one-shot answers need Claude Code or an OpenAI-compatible provider"),
    }
}

fn claude(prompt: &str) -> anyhow::Result<String> {
    let cmd: Vec<String> = ["claude", "-p", "--model", "claude-haiku-5-5", "--tools", "", "--strict-mcp-config", "--permission-mode", "default", "--output-format", "text"]
        .map(String::from)
        .to_vec();
    let mut p = proc::spawn(&cmd, &std::env::temp_dir(), &[])?;
    p.stdin.lock().unwrap().write_all(prompt.as_bytes())?;
    drop(p.stdin); // EOF: the prompt is complete
    let mut out = String::new();
    p.stdout.read_to_string(&mut out)?;
    let status = p.child.wait()?;
    if !status.success() {
        anyhow::bail!("claude: {}", proc::exit_error(&p.stderr));
    }
    Ok(out)
}

fn openai(base_url: &str, model: &str, api_key: Option<&str>, prompt: &str) -> anyhow::Result<String> {
    let url = format!("{}/chat/completions", base_url.trim_end_matches('/'));
    let body = json!({"model": model, "messages": [{"role": "user", "content": prompt}]});
    let http: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
    let mut req = http.post(&url);
    if let Some(k) = api_key {
        req = req.header("Authorization", &format!("Bearer {k}"));
    }
    let resp = req.send_json(&body)?;
    let status = resp.status();
    let text = resp.into_body().read_to_string()?;
    if !status.is_success() {
        anyhow::bail!("{url} {status}: {text}");
    }
    let v: Value = serde_json::from_str(&text)?;
    Ok(v["choices"][0]["message"]["content"].as_str().unwrap_or_default().to_string())
}
