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
}
export type Message = {
	id: number,
	role: string,      -- "user" | "assistant" | "tool" | "error"
	text: string,      -- markdown for assistant; for tool: one-line summary
	tool: string?,     -- tool name for role "tool"
	detail: string?,   -- tool input/output, shown when expanded
	streaming: boolean?,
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

-- ── Pages: ad blocking, boosts, downloads, dialogs, zoom, private tabs (added before implementation) ──────────────
-- `kite.adblock`: { off: { string }, blocked: { { tab: number, count: number } }, rules: number }
--   Ads and trackers are blocked everywhere except the sites in `off`; `blocked` counts per tab since its page loaded.
-- `kite.boosts`: { Boost } the user's CSS/JS per site, injected as its pages load.
export type Boost = { host: string, css: string, js: string, enabled: boolean }
-- `kite.downloads`: { Download } newest first.
export type Download = {
	id: number,
	name: string,
	path: string,
	url: string,
	received: number,  -- bytes
	total: number,     -- bytes; 0 when unknown
	state: string,     -- "progress" | "done" | "canceled" | "failed"
}
-- `kite.dialogs`: { PageDialog } a page's alert/confirm/prompt/leave-page, one per tab at most; the page is frozen
--   until it is answered with `respond_dialog`.
export type PageDialog = { tab: number, kind: string, message: string, default: string, url: string }
-- kind: "alert" | "confirm" | "prompt" | "beforeunload"
-- `kite.zoom`: { ui: number (1 = 100%), sites: { [string]: number } } page zoom percent per site (absent = 100).
-- `kite.private`: { tabs: { number }, locked: boolean } ids of private tabs (no history, cookies in memory, never
--   seen by agents). `locked`: Kite was in the background over a minute; the page stays hidden until `unlock_private`.
-- Actions:
--   toggle_adblock   arg: string? (site; nil = the active tab's) blocking off/on for that site
--   save_boost       arg: { host: string, css: string, js: string } (empty parts are removed)
--   remove_boost     arg: string (host);  toggle_boost arg: string (host)
--   cancel_download, open_download, reveal_download   arg: number (download id);  clear_downloads no arg
--   respond_dialog   arg: { tab: number, accept: boolean, text: string? }
--   zoom_in, zoom_out, zoom_reset   no arg; the active page, remembered for its site
--   set_ui_zoom      arg: number (0.25..5)
--   new_private_tab  arg: string? (URL or search text)
--   unlock_private   no arg; Touch ID or the login password
-- Commands: zoom_in (⌘= / ⌘+), zoom_out (⌘-), zoom_reset (⌘0), new_private_tab (⌘⇧N)

local M = {}
M.actions = { "new_tab", "close_tab", "select_tab", "navigate", "back", "forward", "reload", "stop", "focus_page",
	"toggle_panel", "new_chat", "open_chat", "send_message", "stop_agent", "answer_approval", "pick_folder",
	"save_provider", "remove_provider", "set_write_in_project", "set_permission_mode", "toggle_sidebar", "set_model", "import_browser", "suggest",
	"toggle_adblock", "save_boost", "remove_boost", "toggle_boost", "cancel_download", "open_download", "reveal_download",
	"clear_downloads", "respond_dialog", "zoom_in", "zoom_out", "zoom_reset", "set_ui_zoom", "new_private_tab", "unlock_private" }
M.commands = { "new_tab", "close_tab", "focus_omnibox", "reload", "back", "forward", "toggle_panel", "new_chat", "toggle_sidebar",
	"zoom_in", "zoom_out", "zoom_reset", "new_private_tab" }
return M
