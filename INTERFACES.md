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
pub enum Category { Read, ReadOutside, WriteInProject, WriteOutside, WriteConfig, Shell, ShellDestructive, Send, Pay, Signin, Browse, Script, KiteSettings, Request, Upload, SubmitNewSite, Tasks }
pub struct Action { pub agent: String, pub tool: String, pub args: serde_json::Value, pub project_root: Option<PathBuf> }
pub enum Decision { Allow, Ask, Deny }
pub enum Scope { Once, Session, Project }          // what "remember" means
pub struct Policy { pub mode: Mode, .. }            // defaults + remembered rules; mode Guard (default) | Full: decide() = Allow for all (still classified), saved in rules.json
impl Policy {
  pub fn load(path: &Path) -> anyhow::Result<Policy>;   // rules.json, missing file = defaults
  pub fn save(&self, path: &Path) -> anyhow::Result<()>;
  pub fn decide(&self, a: &Action) -> (Category, Decision);
  pub fn remember(&mut self, a: &Action, allow: bool, scope: Scope); // no-op unless rememberable
  pub fn rememberable(a: &Action) -> bool;          // the approval card's `rememberable`
}
pub fn classify(a: &Action) -> Category;
pub fn describe(a: &Action) -> Card;                // headline + rows for the approval UI
```
Categories and defaults:
- `read` (allow): files in the project or `~/Kite`, browser reads, read-only shell commands whose paths stay in the project. A command is never read-only with `\`, `$`, backticks, `<`, `>`, `<(`/`>(`, newlines, a leading `VAR=`, `cwd` outside the project, non-empty `env`, or run/write flags (git `-c`/`--output`/`--ext-diff`, rg `--pre`/`--pre-glob`, find `-fprint*`/`-fls`); `sed`, `tree`, `env`, `printenv`, `set` are not read-only.
- `read_outside` (ask, remembered per folder): reads outside the project. Sensitive files ask every time and are never remembered: `~/.ssh`, `~/.aws`, `~/.gnupg`, `~/.config/gh`, `.netrc`, `Keychains`, `*.pem`, `*.key`, `.env*`, browser profiles (`Application Support/{Google,Arc,Aside,AskBrowser,Kite,BraveSoftware}`).
- `write_in_project` (allow, or ask), `write_outside` (ask), `shell` (ask; rule = exact command, or the tool name for unknown tools).
- `write_config` (always ask, never remembered): kite-mcp's `boost_save`; any path with a `.claude/`, `.git/`, `.codex/`, `.gemini/`, `.opencode/`, `.vscode/` or `LaunchAgents/` component, `.mcp.json`, shell rc files, sensitive files. A shell redirect into one is `shell_destructive`.
- `shell_destructive`, `send`, `pay` (always ask, never remembered). The destructive check also runs on the command with all quotes and backslashes stripped and splits on subshells/substitutions.
- `kite_settings` (ask): the mutating `kite_*` tools; remembered per tool, for the session only (a "project" answer is kept for the session). `kite_set_write_in_project` is never remembered. Read-only `kite_*` tools are `read`.
- `tasks` (ask): `run_task`, `session_status`, `session_steer`, `session_queue`, `session_stop`, `session_list` from outside Kite. The rule is the calling client (`Action.agent`: "CLI", "Claude Code", ...), plus the folder when `run_task` names a `cwd` (allowing a folder also allows the client itself). An allow is kept for the session whatever scope was picked (`answer_scope`), never in rules.json; a deny is not kept. Card: "Let <client> run tasks in Kite?".
- `browse` (allow; WebFetch and ACP fetch too), `script` (`eval`, ask), `signin` (ask): rules match the site origin of the action's `url` (kite-mcp adds the tab's url), never the element label. Enter / submit in a message, comment, reply, post, tweet or chat field is `send`.
- `upload` {ref, paths}: files all in the project (none sensitive) are `upload` (ask, remembered per site origin); otherwise `send`. The card lists the paths.
- `submit_new_site` (ask, remembered per site): a click/press with `submits: true` (kite-mcp: a form's submit button, or Enter in a form's text field) and `new_site: true` (kite-app's approver: kite-store has no visit to the origin before local midnight; it overwrites any `new_site` the agent sent). Pay/Send labels win.
- `request` (kite-mcp `request`, HTTP with the user's session): GET/HEAD (or no method) is `browse`; any other method is `request` (ask, remembered per site origin + method, e.g. `https://a.com POST`); a non-GET to a path with a word like checkout, pay, payment(s), order(s), purchase or billing is `pay`. `network` is `read`, `web_read` is `browse`. kite-mcp passes `url` and the upper-cased `method` in args.
- Rules with an empty subject are never made, and stored rules are ignored for actions that are not rememberable. ACP's `kind` in args is only honoured for agents named `acp:<name>`.
- Paths: `~` expanded, relative to the project (or the command's `cwd`), symlinks resolved by canonicalizing the deepest existing ancestor; a `..` after it means outside.

Agent tools (kite-mcp `agents.rs`): `agents_available`, `agents_wait`, `agents_list`, `agents_result`, `board_read`, `project_info` are `read`; `agents_start`, `agents_send`, `agents_cancel`, `board_post`, `tabs_handoff` are `browse` (allowed; kite-app limits subagents); `project_note_add` is `write_in_project`. None of them changes permissions: a subagent's own actions are classified on their own.

Tool names it must classify: Claude Code (`Read`, `Write`, `Edit`, `MultiEdit`, `Bash`, `Glob`, `Grep`, `WebFetch`, `NotebookEdit`, `mcp__kite__*`), Codex (`commandExecution`, `fileChange`), ACP (`kind`: read/edit/delete/move/search/execute/think/fetch/other), Kite's own (`read_file`, `write_file`, `edit_file`, `list`, `grep`, `bash`, browser tools from kite-mcp).

## kite-automation (browser automation over CDP, no CEF dependency)
```rust
pub trait Cdp: Send + Sync { fn send(&self, method: &str, params: Value) -> anyhow::Result<Value>;
                             fn subscribe(&self, event: &str, listener: Listener) {} } // optional: events to a listener (it must not `send`)
pub struct Page<'a> { cdp: &'a dyn Cdp, refs: RefMap }
// snapshot (Accessibility.getFullAXTree -> compact text tree with refs "e12"), click/type/fill/select/press/
// scroll/hover/wait/eval/text/screenshot/navigate(with load wait + one retry). Input via Input.dispatch* (trusted).
// upload(ref, paths): DOM.setFileInputFiles on the ref's file input (itself, its label's control, or the nearest one
//   around it). submits(ref?, enter) -> bool: the click / Enter would submit a form.
// click/hover: check an exposed point in an isolated world, recheck after cursor motion and before a press.
// wait: at most 60,000 ms per requested wait, including unconditional sleeps.
// net.rs: request(&net::Request) -> Value  // same-origin fetch, isolated world, 15 s abort signal:
//          {status, url, redirected, headers, body (json | text | base64, cut at 100 KB), truncated}
//          network(seconds, reload) -> Vec<Value> // hooks fetch/XHR in the page (Cdp has no events), returns and
//          clears {type, method, url, status, content_type, request_headers (common auth/cookie/token headers redacted),
//          request_body, response} (bodies cut at 2000 chars). reload: hook via addScriptToEvaluateOnNewDocument, reload, remove.
```
Integration tests run against a real Chrome/Chromium launched headless with `--remote-debugging-port` (websocket Cdp impl in tests or behind a `ws` feature).

## kite-mcp (MCP server, JSON-RPC 2.0, protocol 2025-06-18)
```rust
pub trait Browser: Send + Sync {            // implemented by kite-app on CEF tabs
  fn tabs(&self) -> Vec<TabInfo>;
  fn open(&self, url: &str) -> anyhow::Result<TabId>;
  fn cdp(&self, tab: TabId) -> anyhow::Result<Arc<dyn kite_automation::Cdp>>;
  fn close(&self, tab: TabId) -> anyhow::Result<()>;
  fn dialog(&self, tab: TabId) -> Option<String>;                                  // the page's open alert/confirm/prompt
  fn answer_dialog(&self, tab: TabId, accept: bool, text: Option<String>) -> anyhow::Result<()>;
  fn save_boost(&self, host: &str, css: &str, js: &str) -> anyhow::Result<()>;      // (these three default to none/errors)
}
pub trait Approver: Send + Sync { fn approve(&self, chat: Option<&str>, a: kite_perm::Action) -> bool; } // blocks until user answers; chat from `?chat=<id>`
pub trait Memory: Send + Sync { fn search(&self, q: &str) -> anyhow::Result<Vec<(String, String, String)>> /* file, heading, snippet */; fn write(&self, text: &str, file: Option<&str>, chat: Option<&str>) -> anyhow::Result<()>; }
pub trait Panel: Send + Sync { fn show(&self, chat: Option<&str>, kind: &str, data: Value) -> anyhow::Result<()>; fn propose_automation(&self, chat: Option<&str>, spec: Value) -> anyhow::Result<String>; }
pub fn set_panel(p: Arc<dyn Panel>);   // once, by the app; `show` / `automation_propose` fail without it
pub trait KiteControl: Send + Sync { fn run(&self, tool: &str, args: &Value) -> anyhow::Result<String>; } // the kite_* tools, after approval
pub fn serve_stdio(b: Arc<dyn Browser>, ap: Arc<dyn Approver>, mem: Arc<dyn Memory>, kite: Arc<dyn KiteControl>) -> anyhow::Result<()>;
pub fn serve_http(listener: TcpListener, token: String, b: .., ap: .., mem: .., kite: ..) -> anyhow::Result<()>; // Streamable HTTP, Bearer token, already bound
```
Tools: tabs, open, navigate, snapshot, click, type, fill, select, press, scroll, hover, wait, eval, text, screenshot, close, back, forward, `memory_search`, `memory_write {text, file?}` (the memory files; kite-perm: Read / WriteInProject), Kite itself: `kite_status`, `kite_list_providers`, `kite_list_importable`, `kite_open_settings`, `kite_bookmarks`, `kite_history_search` (read) and `kite_add_provider` (no API key argument), `kite_remove_provider`, `kite_import_browser`, `kite_set_write_in_project` (kite_settings). No tool changes the permission mode or rules, or reads API keys.
`kite_mcp::watch_text(browser, url, selector?, login)`: what automations' page_change trigger hashes (web_read text, or the selector's text fetched from a tab on the site, with the session when `login`).
Browser calls use the selected profile. An implicit tab belongs to a chat (or named external client), not the whole server. A stale or cross-profile tab needs an explicit new selection. Concurrent tools on an occupied tab fail without queuing another input. Other tabs can still run.

`verify_in_tab {tab}` is an additional private path; the existing `sms_codes` tool and its permission checks remain available. The Kite panel offers Done / Stop only: the user handles sign-in, account selection, reset links, MFA or CAPTCHA privately on the site. Acknowledgement is not proof of success or permission for another action. A closed tab, changed profile or origin, or skipped response stops the handoff. The private handoff never calls a message reader. A saved login must be unambiguous within the selected profile; otherwise use the private handoff.

payload tools in `net.rs`: `request` {url, method?, headers?, body? (string or JSON), as?: text|json|base64, tab?} runs in `tab` on that origin and profile, else a matching tab already on the URL's origin (current first), else a new tab opened on that origin; `network` {seconds? (default 2), reload?, tab?}; `web_read` {url} (ureq GET, no cookies, title + JSON-LD + text from HTML, cut at 50 KB), and `approve` (Claude `--permission-prompt-tool` contract: input `{tool_name, input}`, output text JSON `{"behavior":"allow","updatedInput":..}` or `{"behavior":"deny","message":..}`).
Page tools in `src/pages.rs`: `dialog` (kite-perm: browse), `boost_save` (kite-perm: write_config, always asked).
Panel tools: `show {kind: comparison|products|sources|checklist|table, data}` and `automation_propose {name, prompt, schedule, agent?}` (to the Panel; kite-perm: Read).
Agents Kite starts get `/mcp?chat=<chat id>`; kite-app sets each action's `project_root` to that chat's folder (no chat: no project). Browser actions carry the tab's `url` in args.
Agent tools (`agents.rs`; kite-app implements `pub trait Orchestra { fn call(&self, chat: i64, tool: &str, args: &Value) -> Result<String>; fn tab_opened(&self, chat: i64, tab: TabId); fn owns(&self, chat: i64, tab: TabId) -> bool; }`, set once with `kite_mcp::agents::set_orchestra`): `agents_available`, `agents_start {tasks:[{task, agent?, cwd?, model?}]}`, `agents_wait {ids?, timeout_s?}`, `agents_list`, `agents_result {id}`, `agents_send {id, message}`, `agents_cancel {id}`, `board_post {text, to?}`, `board_read {since?}`, `project_info`, `project_note_add {text}`, `tabs_handoff {tab}`. Each goes through the Approver first and needs `?chat=` (outside agents get an error). `open` tells the Orchestra the tab is the chat's; `tabs {mine: true}` lists only the chat's tabs.
Also a `kite mcp` stdio→HTTP bridge mode so external agents can use a running Kite (port+token read from `~/Library/Application Support/Kite/mcp.json`): `bridge(config, memory)`. It sends its client's `clientInfo.name` with every call as `/mcp?client=<name>`, so cards name the caller even with several clients connected ("claude-code" shows as "Claude Code", "codex-mcp-client" as "Codex"). `memory` (`kite mcp --memory`): only `memory_search` and `kite_history_search` are listed and callable (filtered in the bridge).
Tasks from outside (`tasks.rs`; kite-app implements `pub trait Tasks { fn run(&self, Task) -> Result<i64>; fn session(&self, id) -> Result<Session>; fn list(&self) -> Result<Vec<Session>>; fn steer(&self, id, &str); fn queue(&self, id, &str); fn stop(&self, id); }`, set once with `kite_mcp::tasks::set_tasks`): `run_task {task, agent?, model?, profile?, cwd? (absolute), title?}` -> `{id}` at once, `session_status {id, since?}` -> `{status, last_step, steps, next, approval?, answer?, error?}`, `session_steer`, `session_queue`, `session_stop`, `session_list`. Only for callers without `?chat=` (listed for them only); each goes through the Approver (kite-perm `tasks`). `Task.origin` is the client's name; `Task.full_access` comes from the hidden `permission: "full-access"` argument, accepted from the client "CLI" only. `tasks::status(&Session)`: pending approval -> `waiting`, turn running -> `working`, last message an error -> `error`, an assistant message after the last user message -> `done` (that message is the `answer`), else `stopped`.
The `kite` command (`cli.rs`): `cli::main(args) -> Option<i32>` (None: no command, start the browser), `parse(args) -> Result<Cmd, String>`, `call(cfg, tool, args)` (a `tools/call` as the client "CLI"), `run(cfg, &Run, out, err) -> i32` (run_task, then session_status every 300 ms). Exit codes: 0 done, 1 failed / stopped / timeout, 2 bad usage. `kite run` starts Kite with `open -g <bundle>` when `mcp.json` is missing or its server does not answer.

## kite-agents
```rust
pub enum AgentKind { ClaudeCode, Codex, Acp { name: String, command: Vec<String> }, OpenAi { base_url: String, model: String } }
pub struct Installed { pub kind: AgentKind, pub path: PathBuf, pub version: String, pub signed_in: Option<bool> }
pub fn detect() -> Vec<Installed>;
pub struct SessionConfig { pub cwd: PathBuf, pub mcp_url: String, pub mcp_token: String, pub model: Option<String>, pub api_key: Option<String>,
                          pub resume: Option<String>, pub plugin_dir: Option<PathBuf>, pub session_dir: PathBuf, pub full_access: bool,
                          pub mcp_servers: Vec<McpServer> }
pub struct McpServer { pub name: String, pub command: Vec<String>, pub url: String, pub env: Vec<(String, String)> } // user's; stdio when command non-empty
pub type Sender = Box<dyn Fn(&str) -> anyhow::Result<()> + Send>;  // resume: claude --resume / codex thread/resume; session_dir: sessions/<chat id>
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
  fn sender(&self) -> Sender;   // prompts from any thread; mid-turn they steer: Claude stdin user message, Codex turn/steer
                                // (expectedTurnId), ACP session/cancel + session/prompt (extra Done), OpenAI loop before its next round
}
pub fn start(kind: &AgentKind, cfg: SessionConfig) -> anyhow::Result<Box<dyn Session>>;

// orchestra.rs: subagents. Ids are chat ids (the app makes the chat). One worker thread per subagent owns its
// session: task, then queued follow-ups; the last turn's text is the result. Idle `idle` → process ends; the next
// follow-up resumes (`resume_id`). MAX_CHILDREN = 6 working per parent, MAX_DEPTH = 2.
pub trait Hooks: Send + Sync { fn start(..) -> Result<Box<dyn Session>>; fn approve(&self, chat: i64, a: Action) -> bool; fn update(&self, chat: i64, u: Update); }
pub enum Update<'a> { Prompt(&'a str), Event(&'a Event), Status(Status) }   // Status: Working | Done | Error | Cancelled
pub struct Orchestra;  // new(hooks, idle); check(parent, n); start(Spec); send(caller, id, msg); cancel(id) (and its subtree);
                       // cancel_children(parent); wait(caller, ids, timeout) -> Vec<Info>; list(parent); all(); info(id)

// sessions.rs: the chats' agent processes keyed by chat id, so chats run at the same time. One pump thread per
// process for its whole life; one turn at a time per chat; later turns and steers go through the process's
// `Sender`; events after a Done (a steered turn ran on) make the chat work again; an idle process serves the next
// turn until reaped; stop() drops what the old process still sends (generations).
pub trait Hooks: Send + Sync { fn start(..) -> Result<Box<dyn Session>>; fn approve(&self, chat: i64, a: Action) -> bool;
                               fn approve_edited(..) -> (bool, Option<Value>) /* default: approve */; fn event(&self, chat: i64, e: Option<Event>); }
// Queue: queue(chat, prompt) -> Option<id> (None: no turn runs), queued(chat), unqueue(chat, id); when a turn ends the
// oldest goes to Hooks::run_queued(chat, prompt) (default no-op), which starts it as a new turn. stop() drops the queue.
pub struct Sessions;   // new(hooks); send(chat, kind, cfg, prompt); steer(chat, prompt) -> bool (false: no turn runs);
                       // stop(chat); forget(chat); stop_all(); reap(limit) -> Vec<i64>; working(chat); alive(chat); resume(chat); running()
```
Agents are spawned through the user's login shell (`$SHELL -lic '"$0" "$@"' claude ...`, own process group, only fds 0-2) so shell functions and rc env apply. Trust assumption: the user's rc files are trusted not to add bypass flags (Kite cannot see the final command line); agent writes to rc files and agent config are `write_config`.
Rules: never pass bypass modes (`bypassPermissions`, `--dangerously-*`, `--yolo`, `danger-full-access`). One exception: in Full Access (`SessionConfig.full_access`) Codex's sandbox is `danger-full-access` so writes outside the project are not blocked; its approvalPolicy stays `untrusted` and approvals still reach Kite, which allows them. Native file/shell tools stay ON; every approval goes through `Event::Permission`.
- Claude: `claude -p --permission-mode default --input-format stream-json --output-format stream-json --verbose --include-partial-messages --mcp-config <session_dir>/claude-mcp.json (0600, deleted on stop) --permission-prompt-tool mcp__kite__approve --add-dir <cwd>` (cwd = project folder). Approvals then arrive at kite-mcp's `approve` tool; kite-app routes them into the same UI.
  Inside Kite (mcp_url set) also `--disallowedTools Agent,Task`: parallel work goes through `agents_start`. Stream lines with `parent_tool_use_id` (Claude's own subagent, older configs) give `ToolCall { parent: Some(id) }` and their text deltas are dropped; kite-app lists those calls under the `Agent` message (`calls`).
- Codex: `codex app-server` JSON-RPC (initialize, thread/start with cwd + mcp server config, turn/start); approval requests → Event::Permission.
- ACP (agent name `acp:<name>` in actions; terminal/create classified with its `cwd` and `env`): `session/new {cwd, mcpServers}`, `session/prompt`, `session/request_permission` → Event::Permission; implement client `fs/read_text_file`, `fs/write_text_file` (each through kite-perm) and `terminal/*`.
- User MCP servers: Claude `--mcp-config` (merged with kite), Codex `config.mcp_servers.<name>` (its approvals: elicitation as `mcp__<server>`), ACP `mcpServers`, OpenAI loop connects itself (stdio or HTTP; tools `<server>__<tool>`, approvals as `mcp__<server>__<tool>`). kite-perm: unknown tool → Shell/Ask, remembered per tool name.
- OpenAi: minimal loop on `/v1/chat/completions` with streaming + tools (`read_file`, `write_file`, `edit_file`, `list`, `grep`, `bash` rooted at cwd, plus browser tools fetched from the MCP server via `tools/list` / `tools/call`), max 50 rounds; each tool call emits Event::Permission when kite-perm says Ask.

## kite-store (rusqlite, bundled)
One file `kite.db`: tables `history(url,title,visited_at)`, `bookmarks`, `tabs/spaces session`, `chats(id, title, agent, cwd, created_at, project_id, parent_id, origin)` (the last three columns are added to an older kite.db at open; `origin`: who started the chat from outside Kite, `set_chat_origin`), `messages`, memory (see below), `projects(id, name, folder, instructions, created_at)`, `project_notes(id, project_id, chat_id, text, created_at)`, `board(id, scope, chat_id, to_chat, text, created_at)` (scope `project:<id>`, or `chat:<top chat id>` for chats in no project; a post with `to_chat` is read only by it and its author). Simple functions, no ORM.

## kite-app
CEF (Chrome runtime) + zgx window + Luau UI in `ui/` (tokens from PLAN.md §1.2). Implements `Browser`, `Approver` and the agent `Orchestra` (`orchestra.rs`: subagent chats linked by `parent_id`, approval cards name the subagent, agent tabs in `kite.tabs[].agent_chat` / `agent_done`, stopping a chat cancels its subagents; chats run concurrently (kite-agents `Sessions`), opening a chat never stops one, approvals queue per chat (`kite.running`, `kite.pending_count`), writing in a subagent's chat steers it; `projects.rs`: `kite.projects`, the open project's folder is new chats' default cwd, project instructions/notes/board go before each prompt), owns the tab list, runs kite-mcp HTTP server on 127.0.0.1 random port (bound once) with random token, writes `mcp.json`. Provider API keys go to the Keychain through Security.framework (never argv).
CEF (Chrome runtime) + zgx window + Luau UI in `ui/` (tokens from PLAN.md §1.2). Implements `Browser` and `Approver`, owns the tab list, runs kite-mcp HTTP server on 127.0.0.1 random port (bound once) with random token, writes `mcp.json`. Provider API keys go to the Keychain through Security.framework (never argv).

## Safety, import, dictation, appearance (feat/safety)
- kite-perm: `Policy.checks: HashMap<Category, Check>` (`Always` | `FirstTime` | `Never`, rules.json `checks`); wins over `write_in_project` and defaults; `Never` allows, `FirstTime` keeps an allow per subject (even pay/send), `Policy::answer_scope(a, allow, picked)`. `delete_file` is a write.
- kite-mcp `Approver`: `approve_edit(chat, a) -> Option<Value>` (edited args; Claude `updatedInput`) and `preview(chat, a) -> bool` (kite-mcp outlines the element, adds `args.preview` base64 JPEG). Both have defaults.
- kite-automation: `Page::highlight(ref)`, `unhighlight()`, `capture_around(ref, pad) -> JPEG`.
- kite-agents: `bin` (`~/Kite/.bin/<day>/`, 30 days: move_to_bin, list, restore, purge, empty, rm_paths, bin_command); OpenAI loop `delete_file`; `Session::respond_edited(id, allow, input)` (OpenAI loop; ACP fs/write_text_file content). `sessions::Hooks::approve_edited(chat, a) -> (allow, input)` (default: `approve`, no input) feeds it.
- kite-store: `import_more` (Firefox/Zen places.sqlite, Safari History.db and Bookmarks XML), `cookies` (Chromium v10 decrypt with CommonCrypto).

## Memory (wb/memory)
Markdown files under `~/Kite/memory/` are the truth: `MEMORY.md` (index, at most 60 lines), `preferences.md`, `people/*.md`, `projects/*.md`, `sites/*.md`, `episodic/YYYY-MM-DD.md`. kite.db holds only `memory_index` (FTS5 `file, heading, text`, one row per Markdown section), `memory_files(file, mtime, hash)` (a file is indexed again when both changed; an empty index is rebuilt in full), `memory_changes(id, file, before, after, at, chat)` (whole texts, "" = no file, last 500) and `memory_chats(chat, upto, skip)` (the last distilled message id; "don't remember this chat"). The old `memory` table is moved into `preferences.md` once (`memory_migrate`) and dropped.
- kite-store `memory.rs` (every call takes the folder): `memory_path(dir, file)` (relative `.md` only, letters, digits and ` ._/-`, no `..`, no symlink on the way), `memory_files(dir)`, `drop_secret_lines(text)`, `Store::memory_reindex`, `memory_search -> Vec<MemoryHit {file, heading, snippet}>`, `memory_set(dir, file, text, chat)` ("" deletes; logs), `memory_apply(dir, &MemoryEdit {file, op: append|create|replace_section, text}, chat)` (secret lines dropped first; replace_section's text starts with the heading), `memory_changes`, `memory_revert(dir, id)`, `memory_cleanup(dir, cutoff "YYYY-MM-DD")` (older episodic files), `memory_forget(dir)`, `memory_distill_prompt(dir, chat, today) -> Option<(prompt, upto)>` and `memory_distill_apply(dir, chat, upto, reply)` (the model call happens between the two, outside the store lock).
- kite-app `memory.rs`: a turn's end makes the chat due in 2 minutes (`KITE_MEMORY_IDLE_SECS`), leaving the chat makes it due now, a new turn takes it out; a 10 s tick distills one due chat at a time with `cheapest_agent()` + `page_summary::one_shot` (no tools). Tracked chats with undistilled messages are due again at launch (this is how a quit is covered; quitting does not wait for a model). Memory off or a skipped chat: its messages are marked distilled, never read. `memory::preamble()` (MEMORY.md cut at 2 KB, in `<kite_memory>`) goes into the first prompt of chats, subagents and automations. Retention (`prefs.json` `memory_retention`: 0 | 30 | 90 days) runs at launch and every 24 h. `prefs.json` `memory`: on/off (off: the memory tools fail, nothing is distilled, no preamble).
- kite-perm: only `memory_search` / `memory_write` reach the folder without a prompt (Read / WriteInProject). An agent's own file tools on `~/Kite/memory` follow the path rules (a read of `~/Kite`; a write outside the project unless the chat's folder contains it).

## Tasks from outside: the `kite` command and `run_task` (wb/cli)
- kite-app `main.rs` runs `kite_mcp::cli::main` before anything else. Started through the `~/.local/bin/kite` symlink with no command, it opens its bundle (`open -a`) instead of starting CEF from the link.
- kite-app `tasks.rs` (`KiteTasks`): `run_task` makes a normal chat (`agent_runner::run_task`: `chats.origin` set, default folder `~/Kite`, in no project, the user's open chat stays open) and sends its first turn; `session_*` only reach chats with an `origin`. A task that arrives before agent detection finished waits for it (20 s at most).
- `--permission full-access`: `approvals::set_full_access(chat)` (in memory, until Kite quits): `approvals::check_edit` allows everything for that chat and its `SessionConfig.full_access` is set. Refused unless `prefs.json` `cli_full_access` is true (Settings › Permissions, `set_cli_full_access`). Its subagents are not included.
- `install_cli` (kite-app `external.rs`): symlink `~/.local/bin/kite` -> the running binary (a file there that is no symlink is left alone); `kite.cli_installed`. `connect_external` registers the link when it is installed.
- UI keys: `kite.chat.origin` / `full_access`, `kite.chats[].origin`, `kite.running[].origin`, `kite.cli_full_access`, `kite.cli_installed`.
## Agent activity (wb/activity)
- kite-automation: `Cdp::subscribe` (above; `WsCdp` reads events only while a `send` waits). `screencast`: `FRAME`, `params()` (JPEG, at most 640 px), `frame(params) -> (jpeg, session id)`, `Throttle::delay(now)` (acks 200 ms apart = 5 fps). `cursor`: `Page::click/type_text/fill/select/hover` first glide the agent's cursor to the target (`<kite-cursor>`, a closed shadow root made in the isolated world "kite"; fixed, no pointer events, no focus; `path(from, to) -> (points, ms)`), a click ripples; `Page::cursor_position()`, `remove_cursor()`, `cursor::REMOVE_JS`. `Page::thumbnail(width) -> JPEG`.
- kite-mcp: `Browser::acted(chat, tab, tool)` (default no-op) after open, navigate, click, type, fill, select, press, scroll, hover, upload, back, forward.
- kite-app: `cdp.rs` sends events to `subscribe`d listeners (main thread) and has `post(tab, method, params)` (no reply, never wakes a tab). `activity.rs`: `changed()` (any thread) → `sync` on the main thread: screencasts of agent tabs (awake, and in the background or the view open) as `host:cast<tab>`, `kite.activity`, `kite.activity_open` (tabs.rs hides the pages while open; selecting a tab closes it), `kite.timeline`; `casting(tab)` (tabs.rs keeps a cast page drawing while hidden: `was_hidden(false)`), `forget(tab)` (from `cdp::forget`: a new browser is cast again); `drop_cursor(tab)` on take_tab, take_over, Stop and the end of a turn. `timeline.rs`: a chat's tool calls in `sessions/<chat>/steps/steps.json`, a 480 px JPEG per browser step (`<id>.jpg`, from `acted`), the newest 200; steps of chats no longer in kite.db are removed at launch.

## Context awareness (wc/aware)
Opt-in, off by default; everything in `prefs.json` (`awareness*` keys) and kite.db on this Mac.
- kite-store `captures.rs`: `captures(id, kind page|app, url, title, text, hash, at)` + FTS5 `captures_fts(title, url, text)`. `add_capture` (text cut at 8 KB, `drop_secret_lines` on text and title, skipped when the url's latest capture has the same text), `search_captures(query, since, limit)`, `capture(id)`, `captures_between`, `capture_stats(since) -> (count, bytes)`, `delete_captures_before`, `delete_all_captures`, `captures_summary_prompt(from, to)` / `captures_summary_apply(dir, day, label, reply)` (lines appended to `episodic/<day>.md` through `memory_apply`). Policy: `capture_blocked(url, list)` (host + subdomains, `*.x`, `*` globs), `secret_in_url(url)`, `DEFAULT_BLOCKLIST`.
- kite-automation: `Page::capture() -> Option<Readable>`: one eval; None while a password / `cc-*` / one-time-code input is focused or filled (page or same-origin frame).
- kite-mcp: `Memory::history_search(query, since)` / `history_read(id)` (default: errors) behind tools `history_search {query, since?: unix seconds | "6h"/"2d"/"30m"}` and `history_read {id}` (both outputs fenced in `<untrusted_page_text>`, closing tags in any case escaped); kite-perm: both `read`.
- kite-app `awareness.rs`: active tab only (not private, profile not in `awareness_skip_profiles`, live browser, Kite not hidden), at load (+2 s) and every 60 s; desktop apps every 30 s via AX (`AXIsProcessTrusted`, Kite itself and password managers skipped); pages only while Kite is active; other browsers' window titles are not kept; hourly summary (`awareness_summary`, default off: it sends captures to the agent's provider) with `cheapest_agent()` + `one_shot` when Memory and AI are on, lines marked `(seen)`; retention 1/7/30 days, cleaned every 5 minutes; kite.db has `secure_delete` on. UI key `kite.awareness`, actions in contract.luau "Context awareness".

## Computer use (wc/computer)
- kite-perm `computer.rs`: `DENIED_BUNDLES` / `DENIED_NAMES` and `denied(bundle_id, name, extra) -> bool` (bundle id exact or `<id>.` prefix, name whole and case-insensitive; empty both = denied). `runs_file(tool, bundle_id, args, names) -> Option<why>`: an opening gesture (`opens`: double click, press, Return / Enter / ⌘O / ⌘↓ or a typed line break, an "Open…" menu item) on something `runnable` (`RUNNABLE` extensions: scripts, apps, installers, workflows, `.terminal`, ...; or an executable file) is refused, as is one in the Finder when Kite can name nothing it opens; `computer_open_app` never takes a path. kite-app passes the clicked / pressed element, the focused element and the selection (names, values, AXURL), and in the Finder the files those names stand for in the front window's folder or on the Desktop; checked when the card is made and again right before acting. `Category::Computer`: `computer_apps` is `read`, every other `computer_*` asks; a denied app (built-in or `Policy.computer_deny`, in rules.json) is `Deny` even in Full Access; an allow is kept for the app's bundle id for the session only (Project counts as Session; deny and Once keep nothing; checks and project rules never apply).
- kite-mcp `computer.rs`: `trait Computer { ready, apps, target(tool, args) -> Target {app, bundle_id, label, preview JPEG}, run(chat, tool, args) -> Output }`, `set_computer`. Tools `computer_apps|snapshot|press|type|key|scroll|click|screenshot|open_app|menu`, listed and callable only with `?chat=`. The card's `app`/`bundle_id`/`label`/`preview` come from `target`, never the agent; `run` acts on that bundle id. Pure: `format_tree(Node, max)` (`c12: AXButton "Send"`), `parse_keys("cmd+shift+z")`, `to_screen(window, x, y)`, `crop`.
- kite-app `computer.rs` (+ `computer_mac.rs`: AX, CGEvent, CGWindowListCreateImage, NSWorkspace): `prefs.json` `computer_use` (off by default); keys go to the app's pid only, clicks and scrolls only where the app's window is on top; `kite.computer`; Stop (`computer_stop`, Esc twice in any app) ends the chat's turn and aborts the action in flight.

## Extensions per profile (fx/impext)
- kite-app `extensions.rs`: `register_for_profile(profile_id: &str, ext_dirs: &[PathBuf]) -> anyhow::Result<Vec<String>>` (any thread): each dir is an unpacked extension or Chrome's `Extensions/<id>/` (newest version taken); Manifest V3 only, copied once into `<data>/Extensions/<id>/` without `_metadata` (shared by profiles), on in that profile; returns the ids. `installed(browser_profiles) -> Vec<PathBuf>` lists a Chromium browser's `Extensions/<id>/` folders for it. `list(profile_id) -> Vec<Listed {extension, enabled, loaded}>`, `set_enabled(profile, id, on)`, `unregister(profile, id)` (the folder goes when no profile has it), `forget_profile(id)` (profiles.rs on delete), `pending() -> usize` (on somewhere, not loaded yet). Registry: `<data>/extensions.json` `{profile: {id: on}}`.
- Published: `kite.extensions` [{id, name, version, icon, popup, options, enabled (in `default`), profiles: {profile: on}, loaded}], `kite.extensions_restart` (N: "Restart to enable N extensions"). Actions take an id or `{id, profile}` (profile defaults to the active tab's): `extension_open` (popup in a peek in that profile), `extension_toggle`, `extension_remove` (from that profile); `extensions_import {from}` registers into the active tab's profile; importer.rs registers into the import's target profile.
- Mechanism: CEF 158 has no runtime `LoadExtension`. `--load-extension` (every registered folder + Kite's switch extension `<data>/KiteExtension/`, id `dbkppjpjcojjeadgkcpmljkhcghadigj`) loads them into every on-disk profile. The switch extension (permissions `management`, `cookies`) in each profile enables exactly the ids in its profile's cookie `on` (`https://kite-extensions.invalid/`, ids joined by `.`; Kite sets it when the profile's context is up and on each change) and disables every other unpacked one, so on/off is immediate; a newly registered extension needs a restart.
- Evidence (CEF 158.0.8127, a throwaway data dir, test MV3 extensions A and B with a content script that messages its service worker and retitles the page): with only `--load-extension`, A ran in `default` and in `work` (both profiles' Secure Preferences list it, location 8). With the registry `default: A`, `work: B`, example.com in `default` showed `[A:sw-ok]` and example.org in `work` `[B:sw-ok]`; toggling B off in `work` left the next `work` tab untouched while `default` kept A; on again, it ran. A profile made at runtime ran neither (its switch turned both off). Arc's extensions imported into `work`, after a restart: MetaMask's `window.ethereum` was an object in `work` and undefined in `default`; Proton Pass's and B's popups loaded in a `work` peek (popup script ran).
- Works: content scripts (isolated and main world), background service workers and runtime messaging, extension pages and popups (in a peek or tab), options pages, per-profile on/off without restart, in Kite's Alloy-style tabs.
- Does not work: `chrome.tabs` / `chrome.windows` see none of Kite's tabs (`chrome.tabs.query({})` returned 0 from B's page in `work`): Alloy-style browsers are not in a Chrome tab strip, so popups that act on "the current tab" (fill this page, block on this site) and `chrome.action` badges / toolbar buttons don't. Chrome-style tabs would have them, but a Chrome-style browser brings Chrome's own window and toolbar and is not one of Kite's child views; not done. `chrome://extensions` renders blank in an Alloy tab. Private tabs (in-memory contexts) run no extensions (none loaded there in the test). Manifest V2 is skipped. New extensions run only after a restart (Chromium reads `--load-extension` once); at launch, a profile's switch extension may turn another off a moment after it started. An extension with the `cookies` permission on all hosts could rewrite its profile's `on` cookie and turn on another registered extension there. Extensions in `Extensions/` that no profile has (from before this change) are registered for `default`, on, at launch (`load_switch`).
