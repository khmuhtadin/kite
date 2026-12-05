--!strict
-- The host contract: every shared key Rust publishes and every action it accepts. This file is authoritative;
-- crates/kite-app/src/main.rs (`actions`) and src/tabs.rs (`publish`) implement it. Add, don't rename.
-- Ids are numbers. Features read state through `host/init.luau` (`require("@host")`), never `ui.shared` directly.

-- ── Keys (Rust → Luau, `ui.shared`) ──────────────────────────────────────────────────────────────────────────────

-- `kite.live`: boolean. True when the Rust host runs the script; false under a plain `zgx run ui/` (the mock).

-- `kite.tabs`: { Tab }, in sidebar order. Exactly one tab is `active` once any exists.
--   `title`     the page's title, or its URL until it has one
--   `favicon`   "host:fav<id>" (an image Rust registered with ScriptHost::image) or nil
--   `progress`  0..1, the main frame's load progress (meaningful while `loading`)
--   `sleeping`  true when the tab's page is closed to save memory (idle tabs sleep; selecting one wakes it)
--   `screenshot` "host:shot<id>" (the page as last shown) while asleep or waking, else nil
export type Tab = {
	id: number,
	title: string,
	url: string,
	favicon: string?,
	loading: boolean,
	progress: number,
	active: boolean,
	can_back: boolean,
	can_forward: boolean,
	sleeping: boolean,
	screenshot: string?,
}

-- ── Actions (Luau → Rust, `ui.invoke(name, arg)`) ───────────────────────────────────────────────────────────────
--   new_tab     arg: string? (URL or search text; nil opens the start page). The new tab becomes active.
--   close_tab   arg: number? (tab id; nil closes the active tab). Closing the last tab opens a fresh one.
--   select_tab  arg: number (tab id)
--   navigate    arg: string (what was typed in the omnibox: a URL, a host, or search text) in the active tab
--   back, forward, reload, stop   no arg; act on the active tab
--   focus_page  no arg; gives the keyboard to the active page

-- ── Commands (Luau, `ui.command`) Rust runs by id ───────────────────────────────────────────────────────────────
-- While a page has the keyboard, CEF hands Kite's shortcuts to Rust first (tabs.rs `shortcut`), which runs the
-- command with the same id: new_tab (⌘T), close_tab (⌘W), focus_omnibox (⌘L), reload (⌘R), back (⌘[), forward (⌘]).

-- ── Agent, chat, approvals, settings (Phase integration; added before implementation) ───────────────────────────

-- `kite.agents`: { AgentInfo }, what kite-agents `detect()` found plus configured OpenAI-compatible providers.
export type AgentInfo = {
	id: string,        -- "claude-code" | "codex" | "acp:<name>" | "openai:<provider name>"
	name: string,      -- display name, e.g. "Claude Code"
	version: string?,
	signed_in: boolean?,
	kind: string,      -- "claude" | "codex" | "acp" | "openai"
	models: { string }, -- models a chat can pick (`set_model`), the default first for Codex; empty: no picker
}

-- `kite.chat`: the open chat (one at a time in the side panel), or nil.
export type Chat = {
	id: number,
	title: string,
	agent: string,     -- AgentInfo.id
	cwd: string,       -- project folder the agent works in (real file system)
	model: string?,    -- picked with `set_model`; nil = the agent's default
	status: string,    -- "idle" | "working" | "waiting" (approval pending) | "error"
	messages: { Message },
	pending: Approval?,
	taken_over: boolean?,
}
export type Message = {
	id: number,
	role: string,      -- "user" | "assistant" | "tool" | "error"
	text: string,      -- markdown for assistant; for tool: one-line summary
	tool: string?,     -- tool name for role "tool"
	detail: string?,   -- tool input/output, shown when expanded
	streaming: boolean?,
	steer: boolean?,
	blocks: { any }?,  -- { Block } (Agent UX below)
	math: { any }?,    -- { MathSpan }
}
export type Approval = {
	id: string,
	category: string,  -- kite-perm Category in snake_case: read, read_outside, write_in_project, write_outside, write_config, shell, shell_destructive, send, pay, signin, browse, script
	headline: string,
	rows: { { label: string, value: string } },
	rememberable: boolean, -- kite-perm Policy::rememberable: false for shell_destructive, send, pay, write_config, sensitive files
}

-- `kite.chats`: { { id: number, title: string, agent: string, updated: number } }, newest first.
-- `kite.panel`: boolean, whether the agent side panel is open.
-- `kite.providers`: { { name: string, base_url: string, model: string, has_key: boolean } } OpenAI-compatible.
-- `kite.mcp`: { port: number, running: boolean } the local MCP server other agents can use (`kite mcp`).
-- `kite.write_in_project`: string, "allow" | "ask" (kite-perm default for writes inside the project folder).
-- `kite.browsers`: { { id: string, name: string } } browsers with a profile on disk that `import_browser` can read.
-- `kite.suggestions`: { Suggestion } for the text last sent with `suggest` (bookmarks first, then history, ≤ 6).
-- `kite.notice`: { id: number, text: string, kind: string }? a toast from Rust (kind "success" | "error" | "info");
--   a new id each time.
export type Suggestion = { title: string, url: string, kind: string } -- kind: "bookmark" | "history"

-- Actions:
--   toggle_panel     no arg
--   new_chat         arg: { agent: string, cwd: string? } (cwd nil = ~/Kite; opens the panel)
--   open_chat        arg: number (chat id)
--   send_message     arg: string (prompt; current tab ids/urls are added as context by Rust)
--   stop_agent       no arg
--   answer_approval  arg: { id: string, allow: boolean, remember: string? } remember: nil | "session" | "project"
--   pick_folder      no arg; native folder dialog, sets the open chat's cwd (or the next new chat's)
--   save_provider    arg: { name: string, base_url: string, model: string, api_key: string? } (key goes to Keychain)
--   remove_provider  arg: string (name)
--   set_write_in_project arg: "allow" | "ask"
--   set_model        arg: string? (one of the agent's `models`; nil = default). The agent restarts with it at the
--                    next message, resuming the conversation.
--   import_browser   arg: { from: "chrome" | "arc" | "aside" | "ask" | "brave" } bookmarks and history of every
--                    profile; ends with a `kite.notice` giving the counts
--   suggest          arg: string (the omnibox text) → `kite.suggestions`
-- Commands: toggle_panel (⌘E), new_chat (⌘⇧E)

-- ── Permission mode and layout (added before implementation) ─────────────────────────────────────────────────────
-- `kite.permission_mode`: "guard" (default: kite-perm decides allow/ask/deny) | "full" (Full Access: every agent
--   action runs with no approval card; meant for testing; the UI shows a persistent warning while it is on).
-- `kite.sidebar`: boolean, whether the left tab sidebar is shown (persisted). Hidden = content takes the full width;
--   hovering the left window edge peeks it in as an overlay.
-- Actions: set_permission_mode arg: "guard" | "full";  toggle_sidebar no arg.
-- Commands: toggle_sidebar (⌘S)

-- ── Agent UX (added before implementation; feat/agentux) ─────────────────────────────────────────────────────────
-- Message gains (all optional; nil = absent):
--   steer       true on a user message sent while the agent worked: it steered the running turn (send_message
--               while status is "working" steers instead of being refused)
--   blocks      { Block } rich answer blocks (the agent's `show` tool); such a message usually has text ""
--   math        { MathSpan } TeX spans in `text` (assistant messages, set when the message finishes streaming)
-- Chat gains: taken_over: boolean?  true after `take_over` until `hand_back`.
export type Block = {
	kind: string, -- "comparison" | "products" | "sources" | "checklist" | "table" | "automation" (a proposal card)
	data: any,
	-- comparison: { title: string?, columns: { string }, rows: { { label: string, values: { string } } } }
	-- products:   { items: { { title: string, url: string, price: string?, image: string?, rating: string?, note: string? } } }
	-- sources:    { items: { { title: string, url: string, snippet: string? } } }
	-- checklist:  { title: string?, items: { { text: string, done: boolean? } } }
	-- table:      { columns: { string }, rows: { { string } } }
	-- automation: { id: number, name: string, prompt: string, schedule: string } (confirm with confirm_automation)
}
-- `$…$` inline / `$$…$$` display; start/stop are 1-based inclusive byte indexes with the delimiters
-- (`string.sub(text, start, stop)`).
export type MathSpan = { start: number, stop: number, display: boolean }

-- `kite.page_summary`: { tab: number, url: string, title: string, status: string, text: string }? the last
--   `summarize_page`; status "working" | "done" | "error" (text is the error). Markdown.
-- `kite.automations`: { Automation }
export type Automation = {
	id: number,
	name: string,
	prompt: string,
	agent: string,        -- AgentInfo.id
	cwd: string?,         -- project folder; nil = ~/Kite
	schedule: string,     -- "every 30 min" | "every 2 hours" | "hourly" | "daily 08:00" | "weekdays 09:30" |
	                      -- "weekends 10:00" | "mon 10:00" | cron "0 8 * * 1-5"
	enabled: boolean,
	proposed: boolean,    -- proposed by an agent (`automation_propose`), waiting for confirm_automation
	next_run: number?,    -- unix seconds
	last_run: number?,
	last_status: string?, -- "running" | "done" | "error"
	last_chat: number?,   -- the chat of the last run (open_chat shows it)
}
-- `kite.mcp_servers`: { { name: string, command: string, url: string, env_keys: { string } } } the user's MCP
--   servers (command "" = http url). Env values are never published. Their tools ask before each use
--   (rememberable per tool).
-- `kite.skills`: { { name: string, description: string, enabled: boolean, builtin: boolean } } ~/Kite/skills
--   (enabled) and ~/Kite/skills-disabled.
-- `kite.memory`: { query: string, entries: { { id: number, text: string, tags: string, created: number } } }
--   after memory_list (newest first, or search results for query).
-- `kite.ai_enabled`: boolean (default true). Off: no agent starts, the MCP server is off (`kite.mcp.running`
--   false), automations wait, `kite.panel` stays false; the UI hides the panel and AI entry points.
-- Actions:
--   take_over        no arg; stops the agent's turn and selects + focuses the tab it last used
--   hand_back        arg: string? what the user did meanwhile; the agent continues with it
--   summarize_page   no arg; the active tab → `kite.page_summary` (opens the panel)
--   ask_about_page   arg: string (question about the active tab). The new-tab page's "Ask about this page" entry
--                    (shown when there is a previous tab) calls this, or summarize_page with no question.
--   create_automation  arg: { name, prompt, schedule, agent: string?, cwd: string?, enabled: boolean? }
--   update_automation  arg: { id, ...same fields, each optional }
--   pause_automation   arg: { id: number, paused: boolean }
--   run_automation_now arg: number (id)
--   delete_automation  arg: number (id)
--   confirm_automation arg: number (id) an agent's proposal starts on its schedule
--   save_mcp_server    arg: { name: string, command: string?, url: string?, env: { [string]: string }? }
--                      (command split on spaces; name: letters, digits, - and _; same name replaces)
--   remove_mcp_server  arg: string (name)
--   set_skill_enabled  arg: { name: string, enabled: boolean }
--   memory_list        arg: string? (search words; "" or nil = newest)
--   memory_add         arg: { text: string, tags: string? }
--   memory_edit        arg: { id: number, text: string, tags: string }
--   memory_delete      arg: number (id)
--   set_ai_enabled     arg: boolean

local M = {}
M.actions = { "new_tab", "close_tab", "select_tab", "navigate", "back", "forward", "reload", "stop", "focus_page",
	"toggle_panel", "new_chat", "open_chat", "send_message", "stop_agent", "answer_approval", "pick_folder",
	"save_provider", "remove_provider", "set_write_in_project", "set_permission_mode", "toggle_sidebar", "set_model", "import_browser", "suggest",
	"take_over", "hand_back", "summarize_page", "ask_about_page", "create_automation", "update_automation",
	"pause_automation", "run_automation_now", "delete_automation", "confirm_automation", "save_mcp_server",
	"remove_mcp_server", "set_skill_enabled", "memory_list", "memory_add", "memory_edit", "memory_delete",
	"set_ai_enabled" }
M.commands = { "new_tab", "close_tab", "focus_omnibox", "reload", "back", "forward", "toggle_panel", "new_chat", "toggle_sidebar" }
return M
