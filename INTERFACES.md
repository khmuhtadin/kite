# Kite crate contracts

Read PLAN.md first. Keep code stupid simple: no fallbacks, no backward compatibility, no speculative abstractions.
Every crate builds and tests on its own (`cargo test -p <crate>`). Only `kite-app` links CEF and zgx.
Shared build dir: `.cargo/config.toml` points every worktree to `~/Projects/kite-target` (disk is tight: never set another target dir, never `cargo clean`).

```
kite-app ──> kite-agents ──> kite-perm
   │    └──> kite-mcp ─────> kite-automation (trait Cdp)
   │    └──> kite-store
   └── CEF (cef crate) + zgx/Luau UI
```

## kite-perm (pure, no I/O except rules file)
```rust
pub enum Category { Read, WriteInProject, WriteOutside, Shell, ShellDestructive, Send, Pay, Signin, Browse }
pub struct Action { pub agent: String, pub tool: String, pub args: serde_json::Value, pub project_root: Option<PathBuf> }
pub enum Decision { Allow, Ask, Deny }
pub enum Scope { Once, Session, Project }          // what "remember" means
pub struct Policy { .. }                            // defaults + remembered rules
impl Policy {
  pub fn load(path: &Path) -> anyhow::Result<Policy>;   // rules.json, missing file = defaults
  pub fn save(&self, path: &Path) -> anyhow::Result<()>;
  pub fn decide(&self, a: &Action) -> (Category, Decision);
  pub fn remember(&mut self, a: &Action, allow: bool, scope: Scope); // Pay is never remembered
}
pub fn classify(a: &Action) -> Category;
pub fn describe(a: &Action) -> Card;                // headline + rows for the approval UI
```
Tool names it must classify: Claude Code (`Read`, `Write`, `Edit`, `MultiEdit`, `Bash`, `Glob`, `Grep`, `WebFetch`, `NotebookEdit`, `mcp__kite__*`), Codex (`commandExecution`, `fileChange`), ACP (`kind`: read/edit/delete/move/search/execute/think/fetch/other), Kite's own (`read_file`, `write_file`, `edit_file`, `list`, `grep`, `bash`, browser tools from kite-mcp).

## kite-automation (browser automation over CDP, no CEF dependency)
```rust
pub trait Cdp: Send + Sync { fn send(&self, method: &str, params: Value) -> anyhow::Result<Value>; }
pub struct Page<'a> { cdp: &'a dyn Cdp, refs: RefMap }
// snapshot (Accessibility.getFullAXTree -> compact text tree with refs "e12"), click/type/fill/select/press/
// scroll/hover/wait/eval/text/screenshot/navigate(with load wait + one retry). Input via Input.dispatch* (trusted).
```
Integration tests run against a real Chrome/Chromium launched headless with `--remote-debugging-port` (websocket Cdp impl in tests or behind a `ws` feature).

## kite-mcp (MCP server, JSON-RPC 2.0, protocol 2025-06-18)
```rust
pub trait Browser: Send + Sync {            // implemented by kite-app on CEF tabs
  fn tabs(&self) -> Vec<TabInfo>;
  fn open(&self, url: &str) -> anyhow::Result<TabId>;
  fn cdp(&self, tab: TabId) -> anyhow::Result<Arc<dyn kite_automation::Cdp>>;
  fn close(&self, tab: TabId) -> anyhow::Result<()>;
}
pub trait Approver: Send + Sync { fn approve(&self, a: kite_perm::Action) -> bool; } // blocks until user answers
pub trait Memory: Send + Sync { fn search(&self, q: &str) -> anyhow::Result<Vec<(String, String)>>; fn write(&self, text: &str, tags: &str) -> anyhow::Result<()>; }
pub fn serve_stdio(b: Arc<dyn Browser>, ap: Arc<dyn Approver>, mem: Arc<dyn Memory>) -> anyhow::Result<()>;
pub fn serve_http(addr: SocketAddr, token: String, b: .., ap: .., mem: ..) -> anyhow::Result<()>; // Streamable HTTP, Bearer token
```
Tools: tabs, open, navigate, snapshot, click, type, fill, select, press, scroll, hover, wait, eval, text, screenshot, close, back, forward, `memory_search`, `memory_write` (kite-store memory; kite-perm: Read / WriteInProject), and `approve` (Claude `--permission-prompt-tool` contract: input `{tool_name, input}`, output text JSON `{"behavior":"allow","updatedInput":..}` or `{"behavior":"deny","message":..}`).
Also a `kite mcp` stdio→HTTP bridge mode so external agents can use a running Kite (port+token read from `~/Library/Application Support/Kite/mcp.json`).

## kite-agents
```rust
pub enum AgentKind { ClaudeCode, Codex, Acp { name: String, command: Vec<String> }, OpenAi { base_url: String, model: String } }
pub struct Installed { pub kind: AgentKind, pub path: PathBuf, pub version: String, pub signed_in: Option<bool> }
pub fn detect() -> Vec<Installed>;
pub struct SessionConfig { pub cwd: PathBuf, pub mcp_url: String, pub mcp_token: String, pub model: Option<String>, pub api_key: Option<String>,
                          pub resume: Option<String>, pub plugin_dir: Option<PathBuf> }  // resume: claude --resume / codex thread/resume
pub fn codex_models() -> anyhow::Result<Vec<String>>;   // codex app-server model/list, default first
pub enum Event { Text(String), Thinking(String), ToolCall { id, name, input: Value }, ToolResult { id, output: String, is_error: bool },
                 Permission { id: String, action: kite_perm::Action }, Done { cost_usd: Option<f64> }, Error(String) }
pub trait Session: Send {
  fn send(&mut self, prompt: &str) -> anyhow::Result<()>;
  fn next_event(&mut self) -> Option<Event>;           // blocking; None when process ended
  fn respond(&mut self, permission_id: &str, allow: bool) -> anyhow::Result<()>;
  fn stop(&mut self);
  fn stopper(&self) -> Box<dyn Fn() + Send>;           // stop from another thread while next_event blocks
  fn resume_id(&self) -> Option<String> { None }      // Claude session id, Codex thread id
}
pub fn start(kind: &AgentKind, cfg: SessionConfig) -> anyhow::Result<Box<dyn Session>>;
```
Agents are spawned through the user's login shell (`$SHELL -lic '"$0" "$@"' claude ...`, own process group, only fds 0-2) so shell functions and rc env apply.
Rules: never pass bypass modes (`bypassPermissions`, `--dangerously-*`, `--yolo`, `danger-full-access`). Native file/shell tools stay ON; every approval goes through `Event::Permission`.
- Claude: `claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --mcp-config <json with kite http server> --permission-prompt-tool mcp__kite__approve --add-dir <cwd>` (cwd = project folder). Approvals then arrive at kite-mcp's `approve` tool; kite-app routes them into the same UI.
- Codex: `codex app-server` JSON-RPC (initialize, thread/start with cwd + mcp server config, turn/start); approval requests → Event::Permission.
- ACP: `session/new {cwd, mcpServers}`, `session/prompt`, `session/request_permission` → Event::Permission; implement client `fs/read_text_file`, `fs/write_text_file` (each through kite-perm) and `terminal/*`.
- OpenAi: minimal loop on `/v1/chat/completions` with streaming + tools (`read_file`, `write_file`, `edit_file`, `list`, `grep`, `bash` rooted at cwd, plus browser tools fetched from the MCP server via `tools/list` / `tools/call`), max 50 rounds; each tool call emits Event::Permission when kite-perm says Ask.

## kite-store (rusqlite, bundled)
One file `kite.db`: tables `history(url,title,visited_at)`, `bookmarks`, `tabs/spaces session`, `chats(id, title, agent, cwd, created_at)`, `messages`, `memory` with FTS5 (`memory_search`, `memory_write`). Simple functions, no ORM.

## kite-app
CEF (Chrome runtime) + zgx window + Luau UI in `ui/` (tokens from PLAN.md §1.2). Implements `Browser` and `Approver`, owns the tab list, runs kite-mcp HTTP server on 127.0.0.1 random port with random token, writes `mcp.json`.
