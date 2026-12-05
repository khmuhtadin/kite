//! kite-perm: classify agent actions and decide allow / ask / deny. See INTERFACES.md.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category { Read, WriteInProject, WriteOutside, Shell, ShellDestructive, Send, Pay, Signin, Browse }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Action {
    pub agent: String,
    pub tool: String,
    pub args: serde_json::Value,
    pub project_root: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision { Allow, Ask, Deny }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope { Once, Session, Project }
