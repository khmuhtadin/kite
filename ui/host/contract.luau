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
	rows: { ApprovalRow },
	rememberable: boolean, -- kite-perm Policy::rememberable: false for shell_destructive, send, pay, write_config, sensitive files
	preview: string?,  -- "host:preview_<id>": a cropped screenshot with the target element outlined (browser actions)
	target: string?,   -- the target element's label, shown with the preview
	bin: boolean?,     -- a plain `rm` that can go to Kite's Bin instead: answer with `to_bin = true`
}
-- `key` set: the user may edit `value` before allowing; send it back in `answer_approval`'s `edits[key]`.
-- Only where Kite can hand the edit to the agent (Claude, Kite's browser tools, OpenAI providers, ACP file writes).
export type ApprovalRow = { label: string, value: string, key: string? }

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

-- ── Safety, import, dictation, appearance (added before implementation) ────────────────────────────────────────
-- answer_approval also takes `edits: { [string]: string }?` (row key -> new value) and `to_bin: boolean?`.
-- import_browser `from` also: "safari" (needs Full Disk Access; the notice explains), "firefox", "zen", "dia",
--   "comet", "helium", "vivaldi", "opera", "edge". `kite.browsers` entries gain `cookies: boolean` (Chromium family).
-- `kite.checks`: { { category: string, check: string, warn: boolean } } per kite-perm category (not read):
--   check "always" (ask) | "first_time" (ask once per site/command/path, then keep the allow) | "never" (check off),
--   what applies now. warn: turning it off is risky (pay, shell_destructive, write_config): show a warning.
-- `kite.bin`: { { id: string, name: string, original: string, deleted_at: number } } newest first: what agents
--   deleted (Kite's delete tool, or an `rm` moved to the Bin), kept 30 days.
-- `kite.show_click_target`: boolean, outline the element and show a preview before every click/type (not only asked ones).
-- `kite.appearance`: { theme: "auto" | "light" | "dark", density: "compact" | "comfortable", text_size: number (11-18),
--   dither: boolean, grain: boolean }
-- `kite.shortcuts`: { preset: string, presets: { string }, keys: { [string]: string } } command id -> key ("cmd+shift+e").
-- `kite.dictation`: { state: "idle" | "listening" | "error", text: string, final: boolean, error: string? } on-device
--   speech to text; `text` grows while listening; final = true once after stop, with the whole text.
-- Actions:
--   set_check              arg: { category: string, check: "always" | "first_time" | "never" }
--   set_appearance         arg: any subset of `kite.appearance`
--   set_shortcut_preset    arg: "kite" | "arc" | "chrome" | "safari"
--   set_show_click_target  arg: boolean
--   bin_refresh            no arg (republish `kite.bin`, e.g. when Settings opens the Bin)
--   bin_restore            arg: string (bin id); a notice tells where it went back
--   bin_empty              no arg
--   import_cookies         arg: { from: string } a Chromium-family id; macOS asks once for its Keychain password
--   dictation_start, dictation_stop   no arg (push to talk)
export type BinItem = { id: string, name: string, original: string, deleted_at: number }
export type CheckSetting = { category: string, check: string, warn: boolean }

local M = {}
M.actions = { "new_tab", "close_tab", "select_tab", "navigate", "back", "forward", "reload", "stop", "focus_page",
	"toggle_panel", "new_chat", "open_chat", "send_message", "stop_agent", "answer_approval", "pick_folder",
	"save_provider", "remove_provider", "set_write_in_project", "set_permission_mode", "toggle_sidebar", "set_model", "import_browser", "suggest" }
M.commands = { "new_tab", "close_tab", "focus_omnibox", "reload", "back", "forward", "toggle_panel", "new_chat", "toggle_sidebar" }
for _, name in { "set_check", "set_appearance", "set_shortcut_preset", "set_show_click_target", "bin_refresh",
	"bin_restore", "bin_empty", "import_cookies", "dictation_start", "dictation_stop" } do
	table.insert(M.actions, name)
end
return M
