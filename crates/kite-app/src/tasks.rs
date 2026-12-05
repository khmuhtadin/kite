//! kite-mcp's `Tasks`: chats started from outside Kite with `run_task` (an agent on `kite mcp`, or the `kite`
//! CLI), on MCP server threads after kite-perm allowed the caller. The chats are agent_runner's, like any other.
use crate::{agent_runner, control::on_main, profiles};
use anyhow::bail;
use kite_mcp::tasks::{Session, Task};
use std::time::Duration;

pub struct KiteTasks;

impl kite_mcp::tasks::Tasks for KiteTasks {
    fn run(&self, task: Task) -> anyhow::Result<i64> {
        if let Some(p) = &task.profile {
            let ids: Vec<String> = profiles::list().into_iter().map(|p| p.id).collect();
            if !ids.contains(p) {
                bail!("no profile {p}; profiles: {}", ids.join(", "));
            }
        }
        // Right after launch (the CLI started Kite) the installed agents are still being looked for.
        for _ in 0..100 {
            if on_main(agent_runner::detected) {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        on_main(move || agent_runner::run_task(task))
    }

    fn next_agent(&self, after: &str) -> Option<String> {
        let after = after.to_string();
        on_main(move || agent_runner::next_agent(&after))
    }

    fn full_access_allowed(&self) -> bool {
        on_main(agent_runner::cli_full_access)
    }

    fn session(&self, id: i64) -> anyhow::Result<Session> {
        on_main(move || agent_runner::task_session(id))
    }

    fn list(&self) -> anyhow::Result<Vec<Session>> {
        Ok(on_main(agent_runner::task_sessions))
    }

    fn steer(&self, id: i64, message: &str) -> anyhow::Result<()> {
        let message = message.to_string();
        on_main(move || agent_runner::task_message(id, message, false))
    }

    fn queue(&self, id: i64, message: &str) -> anyhow::Result<()> {
        let message = message.to_string();
        on_main(move || agent_runner::task_message(id, message, true))
    }

    fn stop(&self, id: i64) -> anyhow::Result<()> {
        on_main(move || {
            agent_runner::task_session(id)?;
            agent_runner::stop_chat(id);
            Ok(())
        })
    }
}
