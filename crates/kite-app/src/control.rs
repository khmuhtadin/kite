//! kite-mcp's `KiteControl`: the `kite_*` tools, run on MCP server threads after kite-perm allowed them.
//! Never the permission mode, rules or API keys: agents must not raise their own permissions.
use crate::{agent_runner, approvals, external, library, main_thread, providers, store_glue, tabs};
use anyhow::{bail, Context};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};

pub struct KiteControl;

/// Run `f` on the main thread and wait for its answer.
pub(crate) fn on_main<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> R {
    let (tx, rx) = std::sync::mpsc::channel();
    main_thread::run(move || {
        let _ = tx.send(f());
    });
    rx.recv().unwrap()
}

fn arg<'a>(args: &'a Value, key: &str) -> anyhow::Result<&'a str> {
    args[key].as_str().map(str::trim).filter(|v| !v.is_empty()).with_context(|| format!("missing `{key}`"))
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap()
}

/// Providers without keys: whether one is set is all an agent may know.
fn provider_list() -> Value {
    let list: Vec<Value> = providers::load()
        .iter()
        .map(|p| json!({"name": p.name, "base_url": p.base_url, "model": p.model, "has_key": providers::key(&p.name).is_some()}))
        .collect();
    Value::Array(list)
}

/// `kite.open_settings`: the UI opens Settings on `section` (and the provider, if any). A new id each time.
pub(crate) fn open_settings(section: &str, provider: Option<String>) {
    let section = section.to_string();
    main_thread::run(move || {
        let id = OPENED.fetch_add(1, Ordering::Relaxed);
        agent_runner::set_shared("kite.open_settings", json!({"id": id, "section": section, "provider": provider}));
    });
}

static OPENED: AtomicU64 = AtomicU64::new(1);

impl kite_mcp::KiteControl for KiteControl {
    fn run(&self, tool: &str, args: &Value) -> anyhow::Result<String> {
        match tool {
            "kite_status" => {
                let tab_count = tabs::SNAPSHOT.lock().unwrap().len();
                let (agents, mode, mcp) =
                    on_main(|| (agent_runner::get_shared("kite.agents"), agent_runner::get_shared("kite.permission_mode"), agent_runner::get_shared("kite.mcp")));
                let agents: Vec<Value> = agents.as_array().into_iter().flatten().map(|a| json!({"id": a["id"], "name": a["name"], "version": a["version"]})).collect();
                Ok(pretty(&json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "tabs": tab_count,
                    "profiles": crate::profiles::status(),
                    "agents": agents,
                    "providers": provider_list(),
                    "permission_mode": if mode.is_null() { json!("guard") } else { mode },
                    "write_in_project": approvals::write_in_project(),
                    "mcp_port": mcp["port"],
                    "external": external::state(),
                })))
            }
            "kite_list_providers" => Ok(pretty(&provider_list())),
            "kite_add_provider" => {
                let (name, base_url, model) = (arg(args, "name")?, arg(args, "base_url")?, arg(args, "model")?);
                if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
                    bail!("base_url must start with http:// or https://");
                }
                if !providers::save(providers::Provider { name: name.into(), base_url: base_url.into(), model: model.into() }, None) {
                    bail!("Provider not saved. Use a different provider name or update the URL and key in Settings.");
                }
                main_thread::run(agent_runner::publish_settings);
                open_settings("providers", Some(name.to_string()));
                let key = if providers::key(name).is_some() {
                    "It already has an API key.".to_string()
                } else {
                    format!("Tell the user to paste the API key in Settings → Providers → {name} (now open). Never ask for the key in chat. Local servers like Ollama need none.")
                };
                Ok(format!("Added provider {name} ({base_url}, model {model}). It shows up as an agent for new chats. {key}"))
            }
            "kite_remove_provider" => {
                let name = arg(args, "name")?;
                if !providers::load().iter().any(|p| p.name == name) {
                    bail!("no provider named {name}");
                }
                providers::remove(name);
                main_thread::run(agent_runner::publish_settings);
                Ok(format!("Removed provider {name} and its key."))
            }
            "kite_list_importable" => {
                let list = library::importable();
                if list.as_array().unwrap().is_empty() {
                    return Ok("No other browser with a profile was found on this Mac (Kite reads Chrome, Arc, Brave, Aside and Ask).".into());
                }
                Ok(pretty(&list))
            }
            "kite_import_browser" => {
                let done = library::import_now(arg(args, "from")?)?;
                let notice = json!({"text": done.clone(), "kind": "success"});
                main_thread::run(move || agent_runner::notice(notice));
                Ok(format!("{done}. Cookies and passwords are not imported."))
            }
            "kite_open_settings" => {
                let section = arg(args, "section")?;
                if !["providers", "agents", "mcp", "permissions", "import"].contains(&section) {
                    bail!("unknown section {section}");
                }
                open_settings(section, None);
                Ok(format!("Opened Settings → {section}."))
            }
            "kite_set_write_in_project" => {
                let value = arg(args, "value")?;
                if value != "allow" && value != "ask" {
                    bail!("value must be \"allow\" or \"ask\"");
                }
                approvals::set_write_in_project(value);
                main_thread::run(agent_runner::publish_settings);
                Ok(format!("Writes in the project folder now: {value}."))
            }
            "kite_bookmarks" => {
                let query = args["query"].as_str().unwrap_or("").trim().to_string();
                let found = if query.is_empty() {
                    store_glue::with(|s| s.list_bookmarks(None))
                } else {
                    store_glue::with(|s| s.search_bookmarks(&query, 50))
                };
                let list: Vec<Value> = found.unwrap_or_default().iter().take(50).map(|b| json!({"title": b.title, "url": b.url, "folder": b.folder})).collect();
                Ok(if list.is_empty() { "No bookmarks match.".into() } else { pretty(&Value::Array(list)) })
            }
            "kite_history_search" => {
                let query = args["query"].as_str().unwrap_or("").trim().to_string();
                let found = if query.is_empty() {
                    store_glue::with(|s| s.recent(50))
                } else {
                    store_glue::with(|s| s.search_history(&query, 50))
                };
                let list: Vec<Value> =
                    found.unwrap_or_default().iter().map(|v| json!({"title": v.title, "url": v.url, "visited_at": v.visited_at})).collect();
                Ok(if list.is_empty() { "No history matches.".into() } else { pretty(&Value::Array(list)) })
            }
            _ => bail!("unknown tool {tool}"),
        }
    }
}
