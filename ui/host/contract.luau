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

-- ── Spaces, pins, folders, archive, split, peek, switcher, tidy (feat/tabs) ─────────────────────────────────────
-- More `kite.tabs` fields (Tab above):
--   space    number, the space the tab belongs to (a pinned tab shows in every space)
--   pinned   boolean
--   folder   number?, the Folder it is in
--   visible  boolean, shown in the current space (pinned, or the space's own)
--   folded   boolean, a closed folder above it hides it
--   used     number, unix seconds it was last shown (auto-archive counts from it)
--   preview  "host:prev<id>": the page's last screenshot, for a hover card (any tab not active that was shown once)
-- `kite.tabs` is in sidebar order: pinned tabs first.
export type TabPlace = {
	space: number,
	pinned: boolean,
	folder: number?,
	visible: boolean,
	folded: boolean,
	used: number,
	preview: string?,
}
-- `kite.spaces`: { Space }; `kite.space`: number, the current space's id.
export type Space = { id: number, name: string, icon: string, color: string }
-- `kite.folders`: { Folder }. space nil: the pinned area (every space). color set: a tab group (tinted).
export type Folder = { id: number, name: string, space: number?, parent: number?, color: string?, open: boolean }
-- `kite.archive`: { Archived }, newest first: unpinned tabs closed after `kite.archive_hours` (number, 0 = never;
--   default 12) unused. Separate from sleep.
export type Archived = { url: string, title: string, closed: number }
-- `kite.split`: { tabs: { number }, ratios: { number }, shown: boolean, gap: number } tabs side by side (2..4) with
--   their shares of the width; shown while the active tab is one of them. Panes are `gap` points apart; a divider
--   between pane i and i+1 sits at the sum of ratios[1..i] of the (width - gaps).
export type Split = { tabs: { number }, ratios: { number }, shown: boolean, gap: number }
-- `kite.peek`: { id: number, url: string, title: string, loading: boolean }? a link ⇧-clicked, shown over the page
--   (the page itself is hidden meanwhile); Rust insets it 32 points from the content's edges and 44 from its top,
--   where the UI puts the peek's bar. Esc in it closes it.
export type Peek = { id: number, url: string, title: string, loading: boolean }
-- `kite.switcher`: { tabs: { number }, index: number }? the ⌃Tab switcher (tabs in MRU order, index 0-based is the
--   pick). While it is up the pages are hidden so the UI can draw it over the content; releasing ⌃ picks.
export type Switcher = { tabs: { number }, index: number }
-- `kite.tidying`: boolean, tidy_tabs is waiting for the agent.

-- Actions:
--   new_space        arg: { name: string?, icon: string?, color: string? } (switches to it)
--   edit_space       arg: { id: number, name: string?, icon: string?, color: string? }
--   delete_space     arg: number (its unpinned tabs close; never the last space)
--   switch_space     arg: number (selects its most recent tab, or opens one)
--   space_step       arg: 1 | -1 (next / previous space, wrapping; the sidebar's swipe)
--   space_index      arg: number 1..9 (⌃1–9)
--   move_to_space    arg: { tab: number, space: number }
--   pin_tab          arg: { id: number?, pinned: boolean? } (nil id: the active tab; nil pinned: toggle)
--   new_folder       arg: { name: string?, pinned: boolean?, parent: number?, color: string?, tabs: { number }? }
--                    pinned: in the pinned area, else in the current space; color makes it a tab group
--   edit_folder      arg: { id: number, name: string?, color: string | false | nil, open: boolean? } (open: fold)
--   delete_folder    arg: number (its tabs and folders go to its parent)
--   move_to_folder   arg: { tab: number, folder: number? } (a pinned-area folder pins the tab; nil: out of folders)
--   move_tab         arg: { tab: number, index: number } (0-based index in the model's order)
--   restore_archived arg: number (0-based index in `kite.archive`; reopens it as a tab)
--   clear_archive    no arg
--   set_archive_hours arg: number (0 = never)
--   split_tabs       arg: { number }? (2..4 tab ids; nil: the active tab and the most recent other one)
--   close_split      no arg
--   set_divider      arg: { index: number, at: number } (0-based divider; at: 0..1 of the content width)
--   open_peek        arg: string (URL)
--   close_peek, peek_to_tab   no arg (peek_to_tab keeps the page: it becomes the active tab)
--   switch_tab, switch_tab_back   no arg (⌃Tab / ⌃⇧Tab: open or move the switcher)
--   switcher_pick    arg: number (tab id; closes the switcher on it)
--   switcher_cancel  no arg
--   tidy_tabs        no arg: the default agent (Claude Code's cheapest model, else the first OpenAI-compatible
--                    provider) groups the current space's loose tabs into tab groups; ends with a `kite.notice`
-- Commands Rust runs from a page's keys: switch_tab (⌃Tab), switch_tab_back (⌃⇧Tab), space_1 … space_9 (⌃1–9).

local M = {}
M.actions = { "new_tab", "close_tab", "select_tab", "navigate", "back", "forward", "reload", "stop", "focus_page",
	"toggle_panel", "new_chat", "open_chat", "send_message", "stop_agent", "answer_approval", "pick_folder",
	"save_provider", "remove_provider", "set_write_in_project", "set_permission_mode", "toggle_sidebar", "set_model", "import_browser", "suggest",
	"new_space", "edit_space", "delete_space", "switch_space", "space_step", "space_index", "move_to_space", "pin_tab",
	"new_folder", "edit_folder", "delete_folder", "move_to_folder", "move_tab", "restore_archived", "clear_archive",
	"set_archive_hours", "split_tabs", "close_split", "set_divider", "open_peek", "close_peek", "peek_to_tab",
	"switch_tab", "switch_tab_back", "switcher_pick", "switcher_cancel", "tidy_tabs" }
M.commands = { "new_tab", "close_tab", "focus_omnibox", "reload", "back", "forward", "toggle_panel", "new_chat", "toggle_sidebar",
	"switch_tab", "switch_tab_back", "space_1", "space_2", "space_3", "space_4", "space_5", "space_6", "space_7", "space_8",
	"space_9" }
return M
