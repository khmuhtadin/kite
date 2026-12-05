//! Projects: a folder and instructions that chats share (kite-store `projects`). The open project's folder is
//! the default folder of new chats, and new chats join it. Before every prompt of a chat in a project go the
//! project's instructions, folder, notes and recent board posts. Publishes `kite.projects`.
use crate::{agent_runner, store_glue};
use anyhow::Context;
use serde_json::{json, Value as Json};
use std::{collections::HashMap, path::PathBuf, sync::Mutex};
use zgx_script::ScriptHost;

/// The open project (new chats join it).
static OPEN: Mutex<Option<i64>> = Mutex::new(None);

pub const ACTIONS: &[&str] = &["new_project", "open_project", "set_project_instructions", "move_chat_to_project"];

pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| agent_runner::invoke(name, &arg));
    }
    publish();
}

/// One of ACTIONS (from agent_runner::invoke). False: not a projects action.
pub fn invoke(name: &str, arg: &Json) -> bool {
    match name {
        "new_project" => {
            let Some(name) = arg["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) else { return true };
            let folder = match arg["folder"].as_str() {
                Some(f) => PathBuf::from(f),
                None => PathBuf::from(std::env::var("HOME").unwrap()).join("Kite/Projects").join(name.replace('/', "-")),
            };
            let _ = std::fs::create_dir_all(&folder);
            if let Some(id) = store_glue::with(|s| s.create_project(name, &folder.to_string_lossy())) {
                *OPEN.lock().unwrap() = Some(id);
            }
        }
        "open_project" => *OPEN.lock().unwrap() = arg.as_i64(),
        "set_project_instructions" => {
            if let (Some(id), Some(text)) = (arg["id"].as_i64(), arg["instructions"].as_str()) {
                store_glue::with(|s| s.set_project_instructions(id, text));
            }
        }
        "move_chat_to_project" => {
            if let Some(chat) = arg["chat"].as_i64() {
                store_glue::with(|s| s.set_chat_project(chat, arg["project"].as_i64()));
                agent_runner::publish_chats();
                agent_runner::publish();
            }
        }
        _ => return false,
    }
    publish();
    true
}

/// The open project's folder, for a new chat.
pub fn default_cwd() -> Option<PathBuf> {
    OPEN.lock().unwrap().and_then(folder)
}

/// A new chat joins the open project.
pub fn attach_new_chat(chat: i64) {
    let open = *OPEN.lock().unwrap();
    if open.is_some() {
        store_glue::with(|s| s.set_chat_project(chat, open));
        publish();
    }
}

pub fn folder(project: i64) -> Option<PathBuf> {
    store_glue::with(|s| s.project(project)).map(|p| PathBuf::from(p.folder)).filter(|f| !f.as_os_str().is_empty())
}

fn chat_project(chat: i64) -> Option<kite_store::Project> {
    let id = store_glue::with(|s| s.chat(chat))?.project_id?;
    store_glue::with(|s| s.project(id))
}

/// Put before a prompt of `chat`: its project's instructions, folder, notes and recent board posts.
pub fn context(chat: i64) -> String {
    let Some(p) = chat_project(chat) else { return String::new() };
    let mut s = format!("<kite_project>\nThis chat belongs to the project \"{}\" (folder {}).\n", p.name, p.folder);
    if !p.instructions.trim().is_empty() {
        s.push_str(&format!("Project instructions:\n{}\n", p.instructions.trim()));
    }
    let notes = store_glue::with(|s| s.project_notes(p.id, 10)).unwrap_or_default();
    if !notes.is_empty() {
        s.push_str("Project notes:\n");
        for n in notes {
            s.push_str(&format!("- {}\n", n.text));
        }
    }
    let posts = store_glue::with(|s| s.board_read(&format!("project:{}", p.id), chat, 0, 10)).unwrap_or_default();
    if !posts.is_empty() {
        s.push_str("Recent board posts (board_read for more):\n");
        for post in posts {
            s.push_str(&format!("- #{} chat {}: {}\n", post.id, post.chat_id, agent_runner::clip(&post.text, 300)));
        }
    }
    s.push_str("</kite_project>\n\n");
    s
}

/// `project_info`.
pub fn info(chat: i64) -> String {
    match chat_project(chat) {
        Some(p) => {
            let notes = store_glue::with(|s| s.project_notes(p.id, 50)).unwrap_or_default();
            let notes: Vec<Json> = notes.iter().map(|n| json!({"id": n.id, "text": n.text, "chat": n.chat_id})).collect();
            serde_json::to_string_pretty(&json!({
                "id": p.id, "name": p.name, "folder": p.folder, "instructions": p.instructions, "notes": notes,
            }))
            .unwrap()
        }
        None => "This chat is in no project.".into(),
    }
}

/// `project_note_add`.
pub fn add_note(chat: i64, text: &str) -> anyhow::Result<String> {
    let p = chat_project(chat).context("this chat is in no project")?;
    let id = store_glue::with(|s| s.add_project_note(p.id, Some(chat), text)).context("cannot save the note")?;
    crate::main_thread::run(publish);
    Ok(format!("saved note {id} to project {}", p.name))
}

/// `kite.projects`, newest first.
pub fn publish() {
    let open = *OPEN.lock().unwrap();
    let projects = store_glue::with(|s| s.list_projects()).unwrap_or_default();
    let chats = store_glue::with(|s| s.list_chats()).unwrap_or_default();
    let list: Vec<Json> = projects
        .iter()
        .map(|p| {
            let notes = store_glue::with(|s| s.project_notes(p.id, 20)).unwrap_or_default();
            json!({
                "id": p.id,
                "name": p.name,
                "folder": p.folder,
                "instructions": p.instructions,
                "created": p.created_at,
                "open": open == Some(p.id),
                "chats": chats.iter().filter(|c| c.project_id == Some(p.id)).map(|c| c.id).collect::<Vec<_>>(),
                "notes": notes.iter().map(|n| json!({"id": n.id, "text": n.text, "created": n.created_at})).collect::<Vec<_>>(),
            })
        })
        .collect();
    agent_runner::set_shared("kite.projects", Json::Array(list));
    publish_board();
}

/// `kite.board`: the newest 100 posts of the open chat's project's board, else of the open project's.
pub fn publish_board() {
    let chat_project = agent_runner::open_id().and_then(|c| store_glue::with(|s| s.chat(c))).and_then(|c| c.project_id);
    let project = chat_project.or(*OPEN.lock().unwrap());
    let posts = project.and_then(|p| store_glue::with(|s| s.board_all(&format!("project:{p}"), 100))).unwrap_or_default();
    let mut agents: HashMap<i64, String> = HashMap::new();
    let list: Vec<Json> = posts
        .iter()
        .map(|p| {
            let agent = agents
                .entry(p.chat_id)
                .or_insert_with(|| store_glue::with(|s| s.chat(p.chat_id)).map(|c| c.agent).unwrap_or_default());
            json!({"id": p.id, "chat": p.chat_id, "agent": agent, "to": p.to_chat, "text": p.text, "at": p.created_at})
        })
        .collect();
    agent_runner::set_shared("kite.board", json!({"project": project, "posts": list}));
}
