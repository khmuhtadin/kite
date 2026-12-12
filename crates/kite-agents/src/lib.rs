//! kite-agents: detect and drive the AI agents installed on this Mac. See INTERFACES.md.
//!
//! Every driver turns its agent's protocol into [`Event`]s. Each turn started with
//! [`Session::send`] ends with [`Event::Done`]; failures emit [`Event::Error`] before it.
//! Every action that needs approval is an [`Event::Permission`]; the agent waits for
//! [`Session::respond`]. The app asks kite-perm (or the user) and responds.
use serde_json::Value;
use std::path::PathBuf;

mod acp;
pub mod bin;
mod claude;
mod codex;
mod detect;
pub mod external;
mod mcp;
mod oneshot;
mod openai;
pub mod orchestra;
mod proc;
pub mod sessions;

pub use acp::{offer as acp_offer, AcpOffer};
pub use claude::MODELS as CLAUDE_MODELS;
pub use codex::models as codex_models;
pub use detect::detect;
pub use oneshot::one_shot;

#[derive(Debug, Clone, PartialEq)]
pub enum AgentKind {
    ClaudeCode,
    Codex,
    Acp { name: String, command: Vec<String> },
    OpenAi { base_url: String, model: String },
}

#[derive(Debug, Clone)]
pub struct Installed {
    pub kind: AgentKind,
    pub path: PathBuf,
    pub version: String,
    pub signed_in: Option<bool>,
}

/// A model an agent offers (ui/host/contract.luau `AgentModel`): `id` is what the agent takes, `name` how the UI
/// shows it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AgentModel {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub struct SessionConfig {
    /// Project folder the agent works in.
    pub cwd: PathBuf,
    /// Kite MCP server (Streamable HTTP). Empty = no browser tools.
    pub mcp_url: String,
    pub mcp_token: String,
    /// A model id the agent offers. ACP: `session/set_model` (or the `model` config option); an id the agent
    /// rejects fails the start. None: the agent's default.
    pub model: Option<String>,
    /// Reasoning effort, one of `efforts(kind)` ("low" | "medium" | "high" | "max") or, for ACP agents, of their
    /// `AcpOffer.efforts` (Antigravity's "xhigh"). Claude `--effort`, Codex `model_reasoning_effort` (its own levels,
    /// as is), ACP the `thought_level` option as is (agents without one ignore it). None: the agent's default.
    pub effort: Option<String>,
    /// Instructions (a loadout's) for this session. Only ACP reads it: Antigravity gets them appended to its
    /// system prompt (`_meta.antigravity.systemPrompt.append`), other ACP agents before the first prompt.
    /// Other drivers ignore it; their caller puts instructions in the prompt.
    pub system_prompt: String,
    pub api_key: Option<String>,
    /// Continue this conversation (`Session::resume_id` of an earlier process).
    pub resume: Option<String>,
    /// This chat's session folder (`sessions/<chat id>/`): Claude's MCP config file (0600) goes here,
    /// so the token is not in argv. Removed when the session stops.
    pub session_dir: PathBuf,
    /// A Claude Code plugin folder (Kite's `~/Kite` with `skills/<name>/SKILL.md`), passed as `--plugin-dir`.
    pub plugin_dir: Option<PathBuf>,
    /// Kite is in Full Access (kite-perm Mode::Full). Launch flags stay the same: Kite's approver
    /// answers allow by itself. Only Codex reads this, to widen its own sandbox (see codex.rs).
    pub full_access: bool,
    /// The user's own MCP servers (Settings), given to the agent next to Kite's.
    pub mcp_servers: Vec<McpServer>,
}

/// A user MCP server: a stdio command (`command` non-empty) or a Streamable HTTP `url`.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct McpServer {
    pub name: String,
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub env: Vec<(String, String)>,
}

/// Sends a prompt from any thread, also while `next_event` blocks. During a turn the prompt steers it.
pub type Sender = Box<dyn Fn(&str) -> anyhow::Result<()> + Send>;

#[derive(Debug, Clone)]
pub enum Event {
    Text(String),
    Thinking(String),
    /// `parent`: the tool call this one runs under (Claude Code's own `Agent` / `Task` subagent), else None.
    ToolCall { id: String, name: String, input: Value, parent: Option<String> },
    ToolResult { id: String, output: String, is_error: bool },
    /// The agent waits until [`Session::respond`] is called with this id.
    Permission { id: String, action: kite_perm::Action },
    Done { cost_usd: Option<f64> },
    /// The model the agent says it runs (its full id).
    Model(String),
    Error(String),
}

pub trait Session: Send {
    fn send(&mut self, prompt: &str) -> anyhow::Result<()>;
    /// Blocking. None when the agent process (or loop) ended.
    fn next_event(&mut self) -> Option<Event>;
    fn respond(&mut self, permission_id: &str, allow: bool) -> anyhow::Result<()>;
    /// Allow with the user's edited input (Kite runs the tool itself: the OpenAI loop, ACP fs writes).
    /// Agents that run their own tools ignore `input`; Kite marks rows editable only where it is used.
    fn respond_edited(&mut self, permission_id: &str, allow: bool, input: Option<Value>) -> anyhow::Result<()> {
        let _ = input;
        self.respond(permission_id, allow)
    }
    fn stop(&mut self);
    /// Stops the session from another thread while `next_event` blocks.
    fn stopper(&self) -> Box<dyn Fn() + Send>;
    /// Sends prompts from another thread. A prompt sent while a turn runs steers it: Claude gets it as a
    /// new user message on stdin, Codex as `turn/steer`, ACP cancels the turn and prompts again (an extra
    /// Done), the OpenAI loop adds it before its next round.
    fn sender(&self) -> Sender;
    /// The id a later process can resume this conversation with (Claude session, Codex thread), once known.
    fn resume_id(&self) -> Option<String> {
        None
    }
}

/// The efforts Claude Code and Codex take (`SessionConfig.effort`); empty: none. An ACP agent's efforts are its
/// own, read from it: `acp_offer(..).efforts`.
pub fn efforts(kind: &AgentKind) -> &'static [&'static str] {
    match kind {
        AgentKind::ClaudeCode | AgentKind::Codex => &["low", "medium", "high", "max"],
        _ => &[],
    }
}

pub fn start(kind: &AgentKind, cfg: SessionConfig) -> anyhow::Result<Box<dyn Session>> {
    Ok(match kind {
        // By name: the login shell resolves it, functions included (proc::spawn).
        AgentKind::ClaudeCode => Box::new(claude::ClaudeSession::start(std::path::Path::new("claude"), cfg)?),
        AgentKind::Codex => Box::new(codex::CodexSession::start(std::path::Path::new("codex"), cfg)?),
        AgentKind::Acp { name, command } => Box::new(acp::AcpSession::start(name, command, cfg)?),
        AgentKind::OpenAi { base_url, model } => Box::new(openai::OpenAiSession::start(base_url, model, cfg)?),
    })
}

fn action(agent: &str, tool: &str, args: Value, cfg: &SessionConfig) -> kite_perm::Action {
    kite_perm::Action { agent: agent.into(), tool: tool.into(), args, project_root: Some(cfg.cwd.clone()) }
}
