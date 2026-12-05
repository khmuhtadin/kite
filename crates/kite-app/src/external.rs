//! "Use Kite with Claude Code / Codex" (`connect_external` / `disconnect_external`): kite-agents writes
//! the MCP bridge and the kite-browser skill into the user's own agent config. `kite.external` tells
//! which are connected. Claude's state is kept in `external.json` (asking `claude` is slow); Codex's is
//! read from its config.toml.
use crate::{agent_runner, library, main_thread};
use kite_agents::external;
use serde_json::{json, Value};
use std::path::PathBuf;

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap())
}

fn state_path() -> PathBuf {
    crate::data_dir().join("external.json")
}

fn claude_connected() -> bool {
    let text = std::fs::read_to_string(state_path()).unwrap_or_default();
    serde_json::from_str::<Value>(&text).is_ok_and(|v| v["claude-code"] == true)
}

/// `~/.local/bin/kite`: the `kite` command, a link to this binary (`install_cli`).
fn cli_link() -> PathBuf {
    home().join(".local/bin/kite")
}

/// `kite.cli_installed`: the link points at this Kite.
pub fn cli_installed() -> bool {
    let exe = std::env::current_exe().and_then(|e| e.canonicalize()).ok();
    exe.is_some() && cli_link().canonicalize().ok() == exe
}

/// `install_cli`: link `~/.local/bin/kite` to this binary. A file there that is no link is left alone.
pub fn install_cli() {
    let link = cli_link();
    let made = (|| -> anyhow::Result<()> {
        let exe = std::env::current_exe()?.canonicalize()?;
        std::fs::create_dir_all(link.parent().unwrap())?;
        match std::fs::symlink_metadata(&link) {
            Ok(m) if m.file_type().is_symlink() => std::fs::remove_file(&link)?,
            Ok(_) => anyhow::bail!("{} is another program; remove it first", link.display()),
            Err(_) => {}
        }
        std::os::unix::fs::symlink(exe, &link)?;
        Ok(())
    })();
    agent_runner::notice(match made {
        Ok(()) => json!({"text": "Installed ~/.local/bin/kite (it must be in your PATH)", "kind": "success"}),
        Err(e) => json!({"text": format!("kite command: {e:#}"), "kind": "error"}),
    });
    agent_runner::publish_settings();
}

/// `kite.external`: { "claude-code": bool, codex: bool }.
pub fn state() -> Value {
    json!({"claude-code": claude_connected(), "codex": external::codex_connected(&home())})
}

pub fn publish() {
    agent_runner::set_shared("kite.external", state());
}

/// Connect (or disconnect) `agent` ("claude-code" | "codex") on a worker thread; a notice tells how it went.
pub fn set(agent: String, on: bool) {
    std::thread::spawn(move || {
        // The `kite` command when it is installed: it stays right when Kite.app moves.
        let exe = if cli_installed() { cli_link() } else { std::env::current_exe().unwrap() };
        let skill = library::KITE_BROWSER;
        let result = match (agent.as_str(), on) {
            ("claude-code", true) => external::connect_claude(&home(), &exe, skill),
            ("claude-code", false) => external::disconnect_claude(&home(), &exe),
            ("codex", true) => external::connect_codex(&home(), &exe, skill),
            ("codex", false) => external::disconnect_codex(&home()),
            _ => Err(anyhow::anyhow!("unknown agent {agent}")),
        };
        if result.is_ok() && agent == "claude-code" {
            let _ = std::fs::write(state_path(), json!({"claude-code": on}).to_string());
        }
        let name = if agent == "codex" { "Codex" } else { "Claude Code" };
        let notice = match result {
            Ok(()) if on => json!({"text": format!("{name} can now use Kite (restart its sessions)"), "kind": "success"}),
            Ok(()) => json!({"text": format!("{name} no longer uses Kite"), "kind": "success"}),
            Err(e) => json!({"text": format!("{name}: {e:#}"), "kind": "error"}),
        };
        main_thread::run(move || {
            publish();
            agent_runner::notice(notice);
        });
    });
}
