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
	models: { AgentModel }, -- default first; empty: one Default row
	efforts: { string }?, -- default model's supported efforts
	efforts_by_model: { [string]: { string } }?, -- where levels vary by exact model id (Codex)
}
-- A model an agent offers: `id` is what the agent takes (loadouts and `set_model` store it, e.g. "claude-opus-5-5",
-- "gemini-4-hydrogen-low"); `name` is how the UI shows it ("Opus 5.5").
export type AgentModel = { id: string, name: string }

-- `kite.chat`: the open chat (one at a time in the side panel), or nil.
export type Chat = {
	id: number,
	title: string,
	agent: string,     -- AgentInfo.id
	cwd: string,       -- project folder the agent works in (real file system)
	model: string?,    -- picked with `set_model`; nil = the agent's default
	model_used: string?, -- latest model reported by the running agent
	effort: string?,
	status: string,    -- "idle" | "working" | "waiting" (approval pending) | "error"
	messages: { Message },
	pending: Approval?,
	taken_over: boolean?,
	origin: string?,       -- "Tasks from outside Kite" below
	full_access: boolean?,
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
	context: { any }?, -- { { kind, title } } what went with a user message (Composer context below)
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
-- `kite.providers`: { { name: string, base_url: string, model: string, has_key: boolean, models: { AgentModel }, listed: boolean } }
--   OpenAI-compatible. `models`: the endpoint's `GET /models` list (fetched at launch and after `save_provider`),
--   the saved `model` first; only the saved model when the endpoint has no list (or it hasn't come yet).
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

-- ── Kite self-control and outside agents (added before implementation) ───────────────────────────────────────────
-- `kite.open_settings`: { id: number, section: string, provider: string? }? set when an agent asks Kite to show
--   Settings (kite-mcp `kite_open_settings`, `kite_add_provider`): open Settings on `section` ("providers" | "agents"
--   | "mcp" | "permissions" | "import") and, for "providers", on that provider (to paste its API key). A new id each time.
-- `kite.external`: { ["claude-code"]: boolean, codex: boolean } whether Claude Code / Codex outside Kite are set up
--   to use it (Kite's MCP bridge and the kite-browser skill in their own config).
-- `kite.chat.pending.category` can also be "kite_settings" (an agent changing Kite: providers, imports, settings).
-- Actions:
--   connect_external     arg: { agent: "claude-code" | "codex" } one click "Use Kite with Claude Code / Codex";
--                        ends with a `kite.notice` and a new `kite.external`
--   disconnect_external  arg: { agent: "claude-code" | "codex" }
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
-- kind: "alert" | "confirm" | "prompt" | "beforeunload" | "auth" (a site's sign-in; message: "host: realm")
-- `kite.zoom`: { ui: number (1 = 100%), sites: { [string]: number } } `ui`: the whole app's zoom (Kite's UI and every
--   page with it); `sites`: a site's own page zoom percent on top of it (absent = 100).
-- `kite.private`: { tabs: { number }, locked: boolean } ids of private tabs (no history, cookies in memory, never
--   seen by agents). `locked`: Kite was in the background over a minute; the page stays hidden until `unlock_private`.
-- Actions:
--   toggle_adblock   arg: string? (site; nil = the active tab's) blocking off/on for that site
--   save_boost       arg: { host: string, css: string, js: string } (empty parts are removed)
--   remove_boost     arg: string (host);  toggle_boost arg: string (host)
--   cancel_download, open_download, reveal_download   arg: number (download id);  clear_downloads no arg
--   respond_dialog   arg: { tab: number, accept: boolean, text: string?, password: string? } (auth: text = user name)
--   zoom_in, zoom_out, zoom_reset   no arg; the whole app, in steps 67..200%
--   page_zoom_in, page_zoom_out, page_zoom_reset   no arg; the active page alone, remembered for its site
--   set_ui_zoom      arg: number (0.67..2)
--   new_private_tab  arg: string? (URL or search text)
--   unlock_private   no arg; Touch ID or the login password
-- Commands: zoom_in (⌘= / ⌘+), zoom_out (⌘-), zoom_reset (⌘0), page_zoom_in (⌥⌘=), page_zoom_out (⌥⌘-),
--   page_zoom_reset (⌥⌘0), new_private_tab (⌘⇧N)
-- ── Spaces, pins, folders, archive, split, peek, switcher, tidy (feat/tabs) ─────────────────────────────────────
-- More `kite.tabs` fields (Tab above):
--   space    number, the space the tab belongs to (pinned or not)
--   pinned   boolean
--   folder   number?, the Folder it is in
--   bookmark number?, the bookmark it was opened from (action `open_bookmark { id, url }`: that bookmark's tab in the
--            current space is selected, or opened in the space's profile); the bookmark's row stands for it
--   visible  boolean, in the current space
--   folded   boolean, a closed folder above it hides it
--   used     number, unix seconds it was last shown (auto-archive counts from it)
--   preview  "host:preview<id>": the page's last screenshot, for a hover card (any tab not active that was shown once)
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
-- `kite.folders`: { Folder }. pinned: in its space's pinned area. color set: a tab group (tinted).
export type Folder = { id: number, name: string, space: number, pinned: boolean, parent: number?, color: string?, open: boolean }
-- `kite.archive`: { Archived }, newest first: unpinned tabs closed after `kite.archive_hours` (number, 0 = never;
--   default 12) unused. Separate from sleep.
export type Archived = { url: string, title: string, closed: number }
-- `kite.split`: { tabs: { number }, ratios: { number }, shown: boolean, gap: number } tabs side by side (2..4) with
--   their shares of the width; shown while the active tab is one of them. Panes are `gap` points apart; a divider
--   between pane i and i+1 sits at the sum of ratios[1..i] of the (width - gaps).
export type Split = { tabs: { number }, ratios: { number }, shown: boolean, gap: number }
-- `kite.peek`: { id: number, url: string, title: string, loading: boolean }? a link ⇧-clicked, shown over the page
--   (the page itself is hidden meanwhile); Rust insets it 20 points from the content's edges and 74 from its top,
--   where the UI puts the peek's bar. Esc in it closes it.
export type Peek = { id: number, url: string, title: string, loading: boolean }
-- `kite.switcher`: { tabs: { number }, index: number }? the ⌃Tab switcher (tabs in MRU order, index 0-based is the
--   pick). While it is up the pages are hidden so the UI can draw it over the content; releasing ⌃ picks.
export type Switcher = { tabs: { number }, index: number }
-- `kite.tidying`: boolean, tidy_tabs is waiting for the agent.

-- Actions:
--   new_space        arg: { name: string?, icon: string?, color: string? } (switches to it)
--   edit_space       arg: { id: number, name: string?, icon: string?, color: string? }
--   delete_space     arg: number (its unpinned tabs close, its pinned ones go to the first space left; never the last space)
--   switch_space     arg: number (selects its most recent tab, or opens one)
--   space_step       arg: 1 | -1 (next / previous space, wrapping; the sidebar's swipe)
--   space_index      arg: number 1..9 (⌃1–9)
--   move_to_space    arg: { tab: number, space: number } (first among its tabs, out of folders, unpinned)
--   pin_tab          arg: { id: number?, pinned: boolean? } (nil id: the active tab; nil pinned: toggle; pinned: last
--                    in the grid)
--   new_folder       arg: { name: string?, pinned: boolean?, parent: number?, color: string?, tabs: { number }? }
--                    in the current space: its pinned area (pinned) or its tabs; color makes it a tab group
--   edit_folder      arg: { id: number, name: string?, color: string | false | nil, open: boolean? } (open: fold)
--   delete_folder    arg: number (its tabs and folders go to its parent)
--   move_to_folder   arg: { tab: number, folder: number? } (a pinned-area folder pins the tab; nil: out of folders)
--   move_tab         arg: { tab: number, before: number } (a tab dropped on tab `before`: just before it, in its
--                    folder, space or the pinned grid)
--   restore_archived arg: number (0-based index in `kite.archive`; reopens it as a tab)
--   clear_archive    no arg
--   set_archive_hours arg: number (0 = never)
--   split_tabs       arg: { number }? (2..4 tab ids; nil: the active tab and the most recent other one)
--   close_split      no arg
--   split_beside     arg: { tab: number, side: "left" | "right" } (a tab dropped on the page: a pane at that end of
--                    the active tab's split, or a split of the two; not the active tab itself, at most 4 panes)
--   split_preview    arg: boolean (a tab is dragged over the page: the pages keep their size while the card eases)
--   hold_pages       arg: { w: number, h: number } how much wider and taller the page card is about to ease (the
--                    sidebar folding): the pages take the larger size now and are resized once when it is done
--   split_new_tab    no arg (⌘\: a new tab to the right of the active one, focused; in a split: closes it)
--   set_divider      arg: { index: number, at: number } (0-based divider; at: 0..1 of the content width)
--   open_peek        arg: string (URL)
--   close_peek, peek_to_tab   no arg (peek_to_tab keeps the page: it becomes the active tab)
--   switch_tab, switch_tab_back   no arg (⌃Tab / ⌃⇧Tab: open or move the switcher)
--   switcher_pick    arg: number (tab id; closes the switcher on it)
--   switcher_cancel  no arg
--   tidy_tabs        no arg: the default agent (Claude Code's cheapest model, else the first OpenAI-compatible
--                    provider) groups the current space's loose tabs into tab groups; ends with a `kite.notice`
-- Commands Rust runs from a page's keys: switch_tab (⌃Tab), switch_tab_back (⌃⇧Tab), space_1 … space_9 (⌃1–9).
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
	trigger: Trigger?,    -- run only when it fires; `schedule` is then how often it is checked
	trigger_state: string?, -- the trigger's last page hash or check answer ("yes" | "no")
}
-- page_change: fires when the page's text (or `selector`'s text) changes; the first look only records it.
--   login false: fetched without cookies (`web_read`); true: with the user's session, from a tab on the site.
-- check: a one-shot yes/no question to the cheapest agent; fires when the answer turns to "yes".
export type Trigger = { kind: string, url: string?, selector: string?, login: boolean?, prompt: string? }
-- `kite.mcp_servers`: { { name: string, command: string, url: string, env_keys: { string } } } the user's MCP
--   servers (command "" = http url). Env values are never published. Their tools ask before each use
--   (rememberable per tool).
-- `kite.skills`: { { name: string, description: string, enabled: boolean, builtin: boolean } } ~/Kite/skills
--   (enabled) and ~/Kite/skills-disabled.
-- `kite.memory`: see "Memory files" at the end.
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
--   set_ai_enabled     arg: boolean

local M = {}
M.actions = { "new_tab", "close_tab", "select_tab", "navigate", "back", "forward", "reload", "stop", "focus_page",
	"toggle_panel", "new_chat", "open_chat", "send_message", "stop_agent", "answer_approval", "pick_folder",
	"save_provider", "remove_provider", "set_write_in_project", "set_permission_mode", "toggle_sidebar", "set_model", "import_browser", "suggest",
	"connect_external", "disconnect_external" }
for _, name in {
	"take_over", "hand_back", "summarize_page", "ask_about_page", "create_automation", "update_automation",
	"pause_automation", "run_automation_now", "delete_automation", "confirm_automation", "save_mcp_server",
	"remove_mcp_server", "set_skill_enabled",
	"set_ai_enabled",
} do
	table.insert(M.actions, name)
end
M.commands = { "new_tab", "close_tab", "focus_omnibox", "reload", "back", "forward", "toggle_panel", "new_chat", "toggle_sidebar" }

-- ── Projects, subagents, agent tabs (added before implementation) ────────────────────────────────────────────────
-- `kite.projects`: { Project }, newest first. The `open` project's folder is the default folder of new chats, and
--   new chats join it. Its instructions, folder, notes and recent board posts go before every prompt of its chats.
export type Project = {
	id: number,
	name: string,
	folder: string,       -- default cwd of its chats
	instructions: string,
	created: number,
	open: boolean,        -- the open project (at most one)
	chats: { number },    -- ids of its chats (subagent chats included)
	notes: { { id: number, text: string, created: number } }, -- the newest 20, oldest first (agents add them)
}
-- `kite.chat` also has:
--   project   number? the chat's project id
--   parent    number? the chat whose agent started this one as a subagent
--   children  { ChildChat } the subagents it started, as a tree (subagents nest at most 2 deep)
-- A subagent's own chat shows its status in `status` ("working" | "done" | "error" | "cancelled") and its saved
-- messages; approvals from subagents name them in the card's "Agent" row ("claude · subagent 12: <task>").
export type ChildChat = {
	id: number,
	title: string,        -- its task, first line
	agent: string,        -- AgentInfo.id
	status: string,       -- "working" | "done" | "error" | "cancelled"
	children: { ChildChat },
}
-- `kite.chats[]` also has `project: number?` and `parent: number?` (subagent chats have a parent).
-- `kite.tabs[]` also has (not in `Tab` above, which stays as is):
--   agent_chat  number? the chat whose agent opened the tab (group these tabs under it); nil = the user's tab
--   agent_done  boolean that chat finished its turn: the tab stays open, shown as done
export type TabAgent = { agent_chat: number?, agent_done: boolean? }
-- Actions:
--   new_project              arg: { name: string, folder: string? } (folder nil = ~/Kite/Projects/<name>); opens it
--   open_project             arg: number? (project id; nil = no open project)
--   set_project_instructions arg: { id: number, instructions: string }
--   move_chat_to_project     arg: { chat: number, project: number? } (nil = out of any project)
for _, name in { "new_project", "open_project", "set_project_instructions", "move_chat_to_project" } do
	table.insert(M.actions, name)
end
-- Chats run at the same time: opening or closing a chat never stops its agent; `stop_agent` stops only the open
-- chat (and its subagents). An approval waits in its own chat's `kite.chat.pending` until that chat is open.
-- `send_message` in a subagent's chat sends it a follow-up (it steers the subagent).
-- `kite.running`: { RunningChat } chats whose agent works or waits for an approval (subagents included), oldest first.
-- `kite.pending_count`: number, approvals waiting in all chats (a global badge).
export type RunningChat = {
	chat: number,
	title: string,
	agent: string,            -- AgentInfo.id
	status: string,           -- "working" | "waiting"
	pending_approval: boolean, -- open the chat to answer it
	origin: string?,          -- "Tasks from outside Kite" below
}
for _, name in { "set_check", "set_appearance", "set_shortcut_preset", "set_show_click_target", "bin_refresh",
	"bin_restore", "bin_empty", "import_cookies", "dictation_start", "dictation_stop" } do
	table.insert(M.actions, name)
end
for _, name in { "toggle_adblock", "save_boost", "remove_boost", "toggle_boost", "cancel_download", "open_download",
	"reveal_download", "clear_downloads", "respond_dialog", "zoom_in", "zoom_out", "zoom_reset", "page_zoom_in", "page_zoom_out", "page_zoom_reset", "set_ui_zoom", "new_private_tab",
	"unlock_private" } do
	table.insert(M.actions, name)
end
for _, name in { "zoom_in", "zoom_out", "zoom_reset", "page_zoom_in", "page_zoom_out", "page_zoom_reset", "new_private_tab" } do
	table.insert(M.commands, name)
end
for _, name in { "new_space", "edit_space", "delete_space", "switch_space", "space_step", "space_index", "move_to_space",
	"pin_tab", "new_folder", "edit_folder", "delete_folder", "move_to_folder", "move_tab", "restore_archived", "clear_archive",
	"set_archive_hours", "split_tabs", "close_split", "split_beside", "split_preview", "hold_pages", "split_new_tab", "set_divider", "open_peek", "close_peek", "peek_to_tab",
	"switch_tab", "switch_tab_back", "switcher_pick", "switcher_cancel", "tidy_tabs" } do
	table.insert(M.actions, name)
end
for _, name in { "switch_tab", "switch_tab_back", "space_1", "space_2", "space_3", "space_4", "space_5", "space_6", "space_7",
	"space_8", "space_9" } do
	table.insert(M.commands, name)
end

-- ── Board and subagent cancel ───────────────────────────────────────────────────────────────────────────────────
-- `kite.board`: { project: number?, posts: { BoardPost } } the board of the open chat's project, else of the open
--   project (project nil: no board, posts empty). The newest 100 posts, oldest first, direct ones included; live.
export type BoardPost = {
	id: number,
	chat: number,   -- the chat whose agent posted it
	agent: string,  -- AgentInfo.id of that chat
	to: number?,    -- a direct message to this chat; nil = to everyone
	text: string,
	at: number,     -- unix seconds
}
-- Actions:
--   cancel_subagent  arg: { chat: number } stops that subagent and its subagents; their approvals are refused
--   take_tab         arg: { tab: number } an agent's tab becomes the user's (agent_chat cleared; the agent stops using it)
table.insert(M.actions, "cancel_subagent")
table.insert(M.actions, "take_tab")

-- ── Profiles (sub-profiles: separate sign-ins side by side) ─────────────────────────────────────────────────────
-- `kite.profiles`: { Profile }, "default" first (never deleted). Each profile has its own cookies and storage (a
--   persistent CEF context); signing in inside a profile is just browsing in it. Private tabs are apart from all.
export type Profile = { id: string, name: string, color: string, source: string? } -- color: a Tabtools colour name
-- `kite.tabs[]` also has `profile: string` (Profile id; popups and peeks join their tab's).
-- `kite.chat` also has `profile: string`: the profile its agent browses in (`open`, `request`, its subagents);
--   `kite.running[]` also has `profile: string`. Chats on different profiles run side by side.
-- `import_cookies` arg also takes `profile: string?` (nil = "default"): the profile the sign-ins go to.
-- Actions:
--   new_profile         arg: { name: string, color: string?, open: boolean? } (open: a new tab in it)
--   edit_profile        arg: { id: string, name: string?, color: string? }
--   delete_profile      arg: string (id; its tabs close, its chats go back to "default", its data goes)
--   new_tab_in_profile  arg: string (id) | { profile: string, url: string? }
--   set_chat_profile    arg: string (id) the open chat's profile (no chat open: a new chat in it)
for _, name in { "new_profile", "edit_profile", "delete_profile", "new_tab_in_profile", "set_chat_profile" } do
	table.insert(M.actions, name)
end

-- ── Queue, triggers, notifications, uploads (agent gaps) ───────────────────────────────────────────────────────
-- `kite.chat.queue`: { { id: number, text: string } } messages that run, oldest first, each as its own turn after
--   the running one ends (send_message while working still steers). Stopping the chat drops them.
-- `kite.notifications`: boolean (default true) macOS notifications while Kite is not the frontmost app: an
--   automation finished (its name and the first line of its answer), an approval waits, a subagent finished.
--   Clicking one opens that chat.
-- create_automation / update_automation also take `trigger: Trigger | false` (false clears it).
-- Approval categories also: "upload" (files from the project put on a site; remembered per site; from outside the
--   project it is "send") and "submit_new_site" (a form submitted on a site with no visit before today;
--   remembered per site).
-- Actions:
--   queue_message    arg: string; runs after the open chat's current turn (no turn running: sent now)
--   unqueue_message  arg: number (queue id) in the open chat
--   set_notifications arg: boolean
for _, name in { "queue_message", "unqueue_message", "set_notifications" } do
	table.insert(M.actions, name)
end
-- ── Composer context (wa/composer) ──────────────────────────────────────────────────────────────────────────────
-- The active tab goes with the next message unless its chip is removed (for that message only; private tabs never).
-- Typing `@` in the composer searches what else can go with it. Tabs and history pages are read when the message is
-- sent (readable text, url, selection) and reach the agent fenced as untrusted page content.
export type Attachment = {
	kind: string,     -- "tab" | "history" | "memory" | "file"
	ref: string,      -- tab: the tab id; history: the url; memory: the matching text; file: its absolute path
	title: string,
	detail: string?,  -- host, the memory file and heading, or the path in the chat's folder
}
-- `kite.mentions`: { q: string, items: { Attachment } } for the last `mention_search` (open tabs, history, memory,
--   then files of the chat's folder by name; files only when q is not empty).
-- Message gains `context: { { kind: string, title: string } }?` on user messages: what went with it (kind can
--   also be "selection").
-- Actions:
--   send_message      arg may also be { text: string, context: { Attachment } }
--   mention_search    arg: string (typed after `@`)
--   selection_action  arg: { kind: "summarize" | "translate", text: string } a new chat with the selection, answered
--                     by the cheapest agent; translate goes to the user's language (macOS preferred languages).
--                     Pages offer the same on selected text: a small popup and the context menu.
-- The composer keeps one draft per tab, in memory (UI only).
table.insert(M.actions, "mention_search")
table.insert(M.actions, "selection_action")
-- ── Memory files (wb/memory) ────────────────────────────────────────────────────────────────────────────────────
-- Memory is Markdown files under ~/Kite/memory: MEMORY.md (a short index that goes into every agent's first
-- prompt), preferences.md, people/*.md, projects/*.md, sites/*.md, episodic/YYYY-MM-DD.md. After a chat sits idle
-- for two minutes (or the user leaves it) the cheapest agent distills what was said into edits of these files; lines
-- that look like secrets are dropped. This replaces the old note list (memory_list / memory_add / memory_edit).
export type MemoryFile = { file: string, size: number, modified: number } -- path under the folder; bytes; unix seconds
export type MemoryChange = {
	id: number,
	file: string,
	kind: string,          -- "created" | "edited" | "deleted"
	at: number,            -- unix seconds
	chat: number?,         -- the chat it was distilled from (or whose agent wrote it); nil: edited in Settings
	chat_title: string?,
	removed: { string },   -- lines the change took out and put in (at most 12 each; `more`: how many are not listed)
	added: { string },
	more: number,
}
export type Memory = {
	enabled: boolean,      -- off: nothing is distilled, agents get no memory and their memory tools fail
	retention: number,     -- days episodic files are kept: 0 (forever) | 30 | 90
	files: { MemoryFile }, -- by path
	open: { file: string, text: string }?, -- the file last asked for with memory_open (nil: none, or it is gone)
	changes: { MemoryChange }, -- newest first
}
-- `kite.memory`: Memory.
-- `kite.chat` also has `remember: boolean` (false: "don't remember this chat"; what is said in it stays out).
-- Actions:
--   memory_open          arg: string (file) → `kite.memory.open`
--   memory_save          arg: { file: string, text: string } writes the file (new or not); it becomes `open`
--   memory_delete        arg: string (file)
--   memory_revert        arg: number (change id) the file goes back to what it was before that change
--   memory_forget_all    no arg; deletes every memory file and the change log
--   set_memory_enabled   arg: boolean
--   set_memory_retention arg: number (0 | 30 | 90)
--   set_chat_memory      arg: boolean (false: don't remember the open chat)
for _, name in { "memory_open", "memory_save", "memory_delete", "memory_revert", "memory_forget_all", "set_memory_enabled",
	"set_memory_retention", "set_chat_memory" } do
	table.insert(M.actions, name)
end
-- ── Tasks from outside Kite: the `kite` CLI and outside agents' `run_task` (wb/cli) ─────────────────────────────
-- `kite "task"` in a terminal, or an agent on `kite mcp` calling `run_task`, starts a normal chat here.
-- `kite.chat`, `kite.chats[]` and `kite.running[]` gain `origin: string?`: who started it ("CLI", "Claude Code",
--   "Codex", or another MCP client's name), shown as "via <origin>"; nil: the user, in Kite.
-- `kite.chat` gains `full_access: boolean`: nothing this chat's agent does is asked (the Full Access mode, or a
--   CLI task run with `--permission full-access`).
-- `kite.cli_full_access`: boolean (default false) Settings › Permissions "Allow CLI to request Full Access". Off:
--   `kite run --permission full-access` is refused.
-- `kite.cli_installed`: boolean, `~/.local/bin/kite` links to this Kite.
-- Approval category "tasks": an outside client wants to run tasks ("Let Claude Code run tasks in Kite?"); asked once
--   per client (and per folder it names), kept until Kite quits (so its card is never `rememberable`).
-- Actions:
--   install_cli          no arg; links ~/.local/bin/kite to Kite's binary, ends with a `kite.notice`
--   set_cli_full_access  arg: boolean
table.insert(M.actions, "install_cli")
table.insert(M.actions, "set_cli_full_access")

-- ── Agent activity (wb/activity) ────────────────────────────────────────────────────────────────────────────────
-- `kite.activity`: { ActivityTab } every tab an agent controls (`kite.tabs[].agent_chat`), in tab order.
-- `kite.activity_open`: boolean, the Activity view is shown where the page is (Rust hides the pages meanwhile);
--   selecting a tab closes it.
-- `kite.timeline`: { TimelineStep } the open chat's tool calls, oldest first (the newest 200; empty with no chat).
-- An agent's cursor (an orange arrow that glides to what it clicks, types in, hovers or selects) is drawn in its
-- pages by kite-automation; it goes when the tab is taken or the turn ends.
export type ActivityTab = {
	tab: number,
	chat: number,
	title: string,     -- the chat's title
	agent: string,     -- AgentInfo.id
	profile: string,   -- Profile id of the tab
	step: string?,     -- the chat's last tool call, one line ("click e12"); nil before the first
	status: string,    -- "working" | "waiting" (an approval) | "done" (its turn ended) | "idle"
	frame: string?,    -- "host:cast<tab>": the page live (a screencast, about 5 frames a second); nil until the
	                   -- first frame (show the tab's `preview` / `screenshot` meanwhile)
	steps: { TimelineStep }, -- the chat's last few steps, oldest first, without `shot` (the card's hover)
}
export type TimelineStep = {
	id: number,
	tool: string,      -- the tool's name as the agent calls it ("mcp__kite__click", "Bash")
	summary: string,   -- one line: the command, path, URL or ref it acts on
	at: number,        -- unix seconds
	shot: string?,     -- a browser step: the path of a small JPEG of the page after it (`ui.image { src }`)
}
-- Actions:
--   toggle_activity  no arg; opens or closes the Activity view
--   focus_agent_tab  arg: { tab: number } closes the view, selects the tab and gives it the keyboard
-- A card's Take over is open_chat + take_over + focus_agent_tab; its Stop is open_chat + stop_agent.
table.insert(M.actions, "toggle_activity")
table.insert(M.actions, "focus_agent_tab")
-- ── Passwords: saved logins, autofill, save offers (wc/vault) ──────────────────────────────────────────────────
-- Saved logins are sealed (AES-256-GCM) with a key in the macOS Keychain. No password ever reaches Luau except the
-- one the user revealed in Settings, for 30 s (`kite.password_revealed`). Private tabs autofill but never save.
-- An origin is "https://site" (that origin only) or "https://*.site" (the site and its subdomains).
-- `kite.autofill`: { AutofillTab } pages that show a password field and have saved logins for their origin.
export type AutofillTab = { tab: number, origin: string, logins: { { id: number, username: string } } }
-- `kite.save_login`: { tab: number, origin: string, username: string, update: boolean }? a login the user just sent
--   on that tab: offer "Save login for <site>?" (update: "Update password?", that username is saved).
-- `kite.passwords`: { entries: { SavedLogin }, never: { string } (origins never offered), touch_id: boolean,
--   secure: { SecureCredential } }. No value, reveal, or export for secure-input items.
export type SecureCredential = { id: string, version: number, profile: string, origin: string, label: string, archived: boolean }
export type SavedLogin = {
	id: number,
	origin: string,
	username: string,
	note: string,
	created: number,   -- unix seconds
	updated: number,
	last_used: number, -- 0 = never filled
}
-- `kite.password_revealed`: { id: number, secret: string }? after `password_reveal` and Touch ID; nil again after 30 s
--   or `password_hide`.
-- Actions:
--   autofill_fill          arg: { tab: number, id: number } types that login into the tab's form (Touch ID first when
--                          `touch_id`)
--   save_login_answer      arg: "save" | "never" | "later"
--   passwords_refresh      no arg
--   secure_credential_replace / secure_credential_delete   arg: { id: string, version: number }
--     Opens a native user confirmation; replacement input never enters Luau.
--   password_reveal        arg: number (id);  password_hide  no arg
--   password_save          arg: { id: number?, origin: string, username: string, password: string?, note: string? }
--                          (no id: a new login, password needed; with id: password nil/"" keeps it)
--   password_delete        arg: number (id)
--   passwords_import_csv   no arg; a file picker for a Chrome / Edge / Brave password export (CSV)
--   passwords_import_browser arg: { from: string } a Chromium-family id (`kite.browsers` with cookies); macOS asks once
--   passwords_export       no arg; Touch ID, then a save panel (plain-text CSV; the UI confirms first)
--   set_autofill_touch_id  arg: boolean (turning it off asks for Touch ID)
--   password_never_remove  arg: string (origin)
for _, name in { "autofill_fill", "save_login_answer", "passwords_refresh", "password_reveal", "password_hide",
	"secure_credential_replace", "secure_credential_delete",
	"password_save", "password_delete", "passwords_import_csv", "passwords_import_browser", "passwords_export",
	"set_autofill_touch_id", "password_never_remove" } do
	table.insert(M.actions, name)
end

-- ── Context awareness (wc/aware) ────────────────────────────────────────────────────────────────────────────────
-- Off by default. When on, Kite keeps what the user had on screen in kite.db (`captures`, FTS5) on this Mac: the
-- visible tab's readable text (cut at 8 KB), url, title and time, at load and every 60 s while it stays on screen
-- (identical text per url kept once); with `desktop` also the frontmost app's name and window title every 30 s
-- (macOS Accessibility; no screenshots or OCR; other browsers: name only). Pages only while Kite is in front. Never: private tabs, profiles in `skip_profiles`, sites on the
-- blocklist, URLs with secrets in the query string, pages while a password / card / one-time-code field is focused
-- or filled, password manager apps. Raw captures are kept `retention` days. With `summary` (and Memory on), once an
-- hour the cheapest agent turns that hour into a line or two of episodic/YYYY-MM-DD.md (logged, revertable).
-- Agents: `history_search {query, since?}` (captures while on, plus browsing history) and `history_read {id}`.
export type Awareness = {
	enabled: boolean,
	paused_until: number,  -- unix seconds; capture is paused until then (0 or past: not paused)
	desktop: boolean,      -- also the frontmost app and window title
	accessibility: string, -- "granted" | "denied" (asked, not given) | "not_asked"
	summary: boolean,      -- hourly summary into episodic memory (default false: it sends captures to the agent's provider)
	retention: number,     -- days raw captures are kept: 1 | 7 | 30
	blocklist: { string }, -- hosts (subdomains too), "*.bank", "*mandiri*"
	skip_profiles: { string }, -- profile ids never captured
	today: number,         -- captures since local midnight
	bytes: number,         -- what all captures hold
}
-- `kite.awareness`: Awareness.
-- Actions:
--   set_awareness               arg: boolean (also ends a pause)
--   pause_awareness             arg: number (seconds; 0 resumes)
--   set_awareness_desktop       arg: boolean
--   request_accessibility       no arg; macOS's own prompt for Accessibility access
--   open_accessibility_settings no arg; System Settings › Privacy & Security › Accessibility
--   set_awareness_summary       arg: boolean
--   set_awareness_retention     arg: number (1 | 7 | 30)
--   set_awareness_blocklist     arg: { string }
--   set_awareness_profile       arg: { profile: string, capture: boolean }
--   delete_all_captures         no arg
for _, name in { "set_awareness", "pause_awareness", "set_awareness_desktop", "request_accessibility", "open_accessibility_settings",
	"set_awareness_summary", "set_awareness_retention", "set_awareness_blocklist", "set_awareness_profile", "delete_all_captures" } do
	table.insert(M.actions, name)
end

-- ── Computer use (wc/computer) ──────────────────────────────────────────────────────────────────────────────────
-- Agents of Kite's chats can drive other Mac apps through Accessibility (kite-mcp `computer_*`: apps, snapshot,
-- press, type, key, scroll, click, screenshot, open_app, menu). Off by default. Every action asks (approval category
-- "computer": the card's `preview` is a cropped picture of the target, its rows name the app and the element) unless
-- the user allowed that app for the session (answer with remember "session"; "project" counts as the session).
-- Never: Kite, terminals and script runners, Keychain Access, System Settings, macOS password prompts, password
-- managers, and the user's own additions — refused even with Full Access.
-- `kite.computer`: Computer.
export type ComputerControl = {
	chat: number,
	title: string,       -- the chat's title
	app: string,         -- the app it controls, as the Dock names it
	bundle_id: string,
	step: string,        -- its last action, one line ("press Send")
	frame: string?,      -- "host:computer<chat>": the app's window after the last action (needs Screen Recording)
}
export type Computer = {
	enabled: boolean,           -- Settings › Computer Use
	accessibility: boolean,     -- macOS lets Kite use Accessibility (needed for anything)
	screen_recording: boolean,  -- macOS lets Kite see windows (screenshots, the card's picture, the live preview)
	deny: { string },           -- the user's additions to the denylist (bundle ids or app names)
	active: { ComputerControl }, -- agents controlling an app now; empty when none (the red banner shows while not)
}
-- Actions:
--   computer_set_enabled  arg: boolean (turning it on asks macOS for Accessibility when Kite has none)
--   computer_permission   arg: "accessibility" | "screen_recording" (asks macOS, opens that System Settings pane)
--   computer_stop         arg: { chat: number? } ends that chat's turn (nil: every agent controlling an app); the
--                         banner's Stop, a card's Take over, and Esc twice in any app do this
--   computer_deny_add     arg: string (bundle id or app name);  computer_deny_remove  arg: string
--   computer_refresh      no arg (republish `kite.computer`)
for _, name in { "computer_set_enabled", "computer_permission", "computer_stop", "computer_deny_add", "computer_deny_remove",
	"computer_refresh" } do
	table.insert(M.actions, name)
end
-- ── New tab and the search palette (fx/newtab) ──────────────────────────────────────────────────────────────────
-- A new tab (`new_tab` with no arg, ⌘T, the last tab closed) is "about:blank": Rust keeps its page hidden and
-- titles it "New Tab"; the UI draws the new-tab view where the page is (features/newtab.luau): one field, a mic and
-- a Search | Agent toggle. Search navigates this tab (with `kite.suggestions` under the field); Agent starts a chat
-- with what was typed (`new_chat`, then `send_message`). The mode is the UI-only persisted `newtab_mode`
-- ("search" | "agent"); Tab switches it, ⌘↵ always asks the agent.
-- `kite.closed`: { ClosedTab } recently closed tabs, newest first, the last 25 (kept in the saved session; private
--   tabs and new tabs never).
export type ClosedTab = { url: string, title: string, profile: string, closed: number } -- closed: unix seconds
-- `kite.palette`: PaletteResults for the last `palette_search` (best first in each list). An empty q gives other
--   open tabs (most recent first), recently closed tabs and recent chats; bookmarks and history need a query.
export type PaletteResults = {
	q: string,
	tabs: { { id: number, title: string, url: string } },        -- open tabs but the active one (Switch to tab)
	closed: { { index: number, title: string, url: string, closed: number } }, -- index into `kite.closed` (Reopen)
	chats: { { id: number, title: string, agent: string, updated: number } },   -- top-level chats (open_chat)
	bookmarks: { { title: string, url: string } },
	history: { { title: string, url: string } },
}
-- `kite.open_palette`: number, a new value each time `open_palette` asks the UI to open the palette.
-- Actions:
--   open_palette     no arg; opens the search palette (the sidebar's search button)
--   reopen_closed    arg: number? (0-based index in `kite.closed`; nil = the newest) reopens it in its profile
--   palette_search   arg: { q: string } → `kite.palette`
-- Commands: open_palette (⇧⌘A, unless the shortcut preset gives it to toggle_panel), quick_search (⌘K),
--   reopen_closed (⇧⌘T). Only tabs the user closes (`close_tab`) are remembered, not agents' or deleted ones.
for _, name in { "open_palette", "reopen_closed", "palette_search" } do
	table.insert(M.actions, name)
end
for _, name in { "open_palette", "reopen_closed" } do
	table.insert(M.commands, name)
end

-- ── Full-screen chat and live subagents (fx/fullagent) ─────────────────────────────────────────────────────────
-- `kite.fullscreen`: { number } ids of the chats shown full-screen (kept across launches). While the open chat is one
--   of them the content area is the conversation: chats on the left, the transcript in the middle, the page its agent
--   uses on the right (the "web" host view), with a tab per agent tab of the chat and its subagents.
-- `kite.chat.children[]` (ChildChat) also has `step: string?` (its last tool call, one line: "open https://n8n.io")
--   and `tabs: { number }` (the tabs its agent opened, oldest first).
-- ChildChat also has `model: string?` (what it runs, as the UI names it: "Opus High"), `started_at: number?` and
--   `ended_at: number?` (its current run, unix ms; nil after a relaunch), `summary: string?` (its result's first line)
--   and `status` "waiting" (working, an approval pending). `title` is the one the parent gave, else a few words of the
--   task.
-- Message gains `calls: { { tool: string, text: string } }?` on a tool message of Claude Code's own subagent tool
--   (`tool` "Agent" or "Task"): the calls that subagent made, in order (they get no rows of their own).
-- Block kind "subagent" (on an assistant message, added when a subagent finishes a turn):
--   { id: number (its chat), title: string, agent: string, status: "done" | "error", result: string (markdown) }
-- Actions:
--   agent_fullscreen  arg: boolean? (nil toggles) the open chat full-screen or not; going full-screen selects the
--                     newest tab of the chat's agent or its subagents
-- Commands: agent_fullscreen (⌘⇧F); Esc leaves full-screen, and so does opening a new tab page.
table.insert(M.actions, "agent_fullscreen")
table.insert(M.commands, "agent_fullscreen")

-- ── Agent panel: loadouts, effort, per-chat confirmation, history (fx/panel) ────────────────────────────────────
-- A loadout: a named preset of an agent, a model and a reasoning effort, picked from the composer's model pill
-- (⌥1..⌥9, ⌥⇥ cycles) and edited in Settings › Models. Saved in prefs.json; until saved, Kite offers a few from the
-- agents it found (Opus High, Sonnet Medium, Codex High).
export type Loadout = {
	name: string,
	agent: string,     -- AgentInfo.id
	model: string?,    -- nil = the agent's default
	effort: string?,   -- one of the agent's `efforts`; nil = the agent's default
}
-- `kite.loadouts`: { Loadout } in the user's order.
-- `kite.agents[]` also has `efforts: { string }`: the efforts it takes (Claude Code `--effort`, Codex
--   `model_reasoning_effort`: its default model's own levels, e.g. low … xhigh, max, ultra; an ACP agent's own `thought_level` values, e.g. Antigravity's
--   "low" | "medium" | "high" | "xhigh"); empty: no reasoning slider. A loadout's `effort` is one of its agent's.
-- `kite.chat` also has `model_used: string?`: the model id the agent reports it is running (may differ from `model`
--   when that is nil, the agent's default).
-- `kite.chat` also has `effort: string?` and `chat_full_access: boolean` (the composer's confirmation toggle is on
--   for this chat; `full_access` is also true in the global Full Access mode).
-- `kite.chats[]` also has `preview: string?`: the first thing the agent said (the history's hover card; the newest
--   60 chats).
-- The panel opens on the chat open last (also after a restart), with every saved message.
-- Actions:
--   refresh_agent_models  no arg; refresh ACP offers older than 10 minutes on opening a picker
--   set_chat_model        arg: { agent: string, model: string?, effort: string? } the open chat's agent, model and
--                         effort (no chat: a new one). Another agent continues from the transcript. Refused (a
--                         notice) while the agent works.
--   set_effort            arg: string? the open chat's effort (nil = default)
--   set_chat_full_access  arg: boolean  skip confirmations in the open chat only (until Kite quits)
--   save_loadouts         arg: { Loadout } the whole list, in order
--   agent_fullscreen      no arg; the full-screen agent view (fx/fullagent implements it)
-- `kite.dictation` also has `target: string` ("composer" | "newtab"): who started it; only that one takes the words.
--   `dictation_start` takes arg `{ target: string }` (nil = "composer").
for _, name in { "refresh_agent_models", "set_chat_model", "set_effort", "set_chat_full_access", "save_loadouts" } do
	table.insert(M.actions, name)
end


-- ── Sidebar: width, badges, bookmarks, space profiles, extensions, page tools (fx/sidebar) ─────────────────────
-- `kite.sidebar_width`: number, the sidebar's width in points (160..480, default 210), kept across launches.
-- `kite.tabs[]` also has `badge: string?`: the unread count a page puts in its title ("(12) Inbox" → "12"; over
--   99 → "99+").
-- `kite.bookmarks`: { Bookmark } by folder, then position. Folder "Bookmarks Bar" (or "") is the top level;
--   "Bookmarks Bar/Dev" shows as "Dev". `icon`: "host:bfav_<host>", the site's favicon once Kite has it.
export type Bookmark = { id: number, url: string, title: string, folder: string, icon: string?, profile: string? }
-- `kite.space_profiles`: { [string]: string } space id (as text) → the profile new tabs of that space open in
--   (`new_tab`); a space not listed opens them in "default".
-- `kite.extensions`: { Extension } unpacked Chrome extensions some profile has (INTERFACES.md "Extensions per profile").
--   popup / options: chrome-extension:// URLs. icon: "host:ext_<id>". enabled: on in "default" (a UI shows
--   profiles[<the active tab's profile>]); profiles: on per profile id; loaded: false until Kite restarts.
--   `kite.extensions_restart`: number of extensions waiting for a restart.
export type Extension = {
	id: string,
	name: string,
	version: string,
	icon: string?,
	popup: string?,
	options: string?,
	enabled: boolean,
	profiles: { [string]: boolean },
	loaded: boolean,
}
-- `kite.site_info`: SiteInfo? the active tab's, as of the last `site_info`.
export type SiteInfo = {
	tab: number,
	url: string,
	host: string,
	security: string, -- "secure" (https) | "insecure" (http) | "local" (files, extensions, Kite's pages)
	devtools: boolean, -- DevTools are open for the tab
}
-- Actions:
--   set_sidebar_width       arg: number? (nil: the default)
--   toggle_bookmark         no arg: bookmark the active page (top level), or remove its bookmarks
--   add_bookmark            arg: { tab: number } or { url: string, title: string? }; either also accepts
--                           folder: string?, index: number? (0-based; nil: last). Tab drops resolve natively.
--   remove_bookmark         arg: number (id)
--   move_bookmark           arg: { id: number, folder: string, index: number? } (0-based; nil: last)
--   rename_bookmark_folder  arg: { from: string, to: string } (the folder's last part; its subfolders follow)
--   set_space_profile       arg: string (profile id) for the current space's new tabs
--   site_info               no arg (publishes `kite.site_info`)
--   (the site's permissions: `kite.site_permissions` for `host`; Reset is `reset_site_permission`, fx/platform)
--   open_devtools, share_page (macOS share menu), screenshot_page (PNG in ~/Downloads), reader_mode (toggles)
--   extension_open          arg: string (id) or { id, profile } its popup in a peek in that profile (default: the
--                           active tab's), else its options page in a tab
--   extension_toggle, extension_remove   arg: same; on/off in that profile at once, remove takes it out of that profile
--   extensions_import       arg: { from: string } a `kite.browsers` Chromium id (chrome, arc, aside, ask, …), into the
--                           active tab's profile
--   extensions_reveal       no arg: the extensions folder in Finder
-- Commands: bookmark_page (⌘D)
for _, name in { "set_sidebar_width", "toggle_bookmark", "add_bookmark", "remove_bookmark", "move_bookmark",
	"rename_bookmark_folder", "set_space_profile", "site_info", "open_devtools", "share_page",
	"screenshot_page", "reader_mode", "extension_open", "extension_toggle", "extension_remove", "extensions_import",
	"extensions_reveal" } do
	table.insert(M.actions, name)
end
table.insert(M.commands, "bookmark_page")

-- ── Site permissions (fx/platform) ──────────────────────────────────────────────────────────────────────────────
-- A page asks for the camera, microphone, screen, location, notifications or the clipboard (CEF's permission
-- handler). With no saved answer for its site, Kite asks over the page (`kite.permission_prompt`); Allow and Block are
-- kept per site in permissions.json (a block of any kind asked blocks the request). Camera and microphone also need
-- macOS's consent: Kite asks for it before the site gets them (refused: a notice and the System Settings pane).
export type PermissionPrompt = {
	id: number,
	tab: number,
	site: string,      -- host without www. ("meet.google.com")
	kinds: { string }, -- "camera" | "microphone" | "screen" | "location" | "notifications" | "clipboard"
}
export type SitePermission = { site: string, kind: string, allow: boolean }
-- `kite.permission_prompt`: { PermissionPrompt } open questions, at most one per tab.
-- `kite.site_permissions`: { SitePermission } the saved answers (site info lists the active site's).
-- Actions:
--   answer_permission      arg: { id: number, allow: boolean, remember: boolean? } (remember defaults to true)
--   reset_site_permission  arg: { site: string, kind: string? } forget one kind, or all of the site's (kind nil)
for _, name in { "answer_permission", "reset_site_permission" } do
	table.insert(M.actions, name)
end

-- ── Import everything (fx/platform) ─────────────────────────────────────────────────────────────────────────────
-- `import_all`: every profile of a browser: bookmarks (Arc: pinned tabs and Favorites from StorableSidebar.json; Ask:
-- app.json), history (copied first, with the WAL; visits already there are skipped), saved passwords (into the vault)
-- and sign-ins (cookies, into a Kite profile) with one Keychain question for that browser's key, and its extensions
-- (copied into `kite.extensions`, loaded at the next launch). Safari, Firefox and Zen: bookmarks and history.
-- Values are never shown, only counts.
export type ImportProgress = {
	from: string,
	name: string,
	running: boolean,
	step: string, -- "bookmarks" | "history" | "extensions" | "passwords" | "cookies" ("" when done)
	counts: { bookmarks: number?, history: number?, passwords: number?, cookies: number?, extensions: number? }, -- new ones
	errors: { [string]: string }, -- kind -> why it was not imported
	extensions: { { id: string, name: string } },
}
-- `kite.import`: ImportProgress? the running or last import (a notice also says the summary when it ends).
-- Actions:
--   import_all  arg: { from: string, profile: string? } (`kite.browsers` id; profile: where sign-ins go, nil = "default")
for _, name in { "import_all" } do
	table.insert(M.actions, name)
end

-- ── Assistant and capabilities (fx/platform) ────────────────────────────────────────────────────────────────────
-- Settings › Assistant: what goes before every agent's first prompt (chats, subagents, automations): its name, the
-- language of answers ("system": the Mac's first language), a tone and the user's own instructions; and the agent
-- and folder new chats start with ("" = Kite's choice: the first agent found, ~/Kite).
export type Assistant = {
	name: string,
	language: string,        -- "system" | a `languages` code
	system_language: string, -- the Mac's, by name ("Indonesian")
	tone: string,            -- "balanced" | "concise" | "friendly" | "formal"
	instructions: string,
	default_agent: string,   -- an agent id (`kite.agents`) or ""
	default_folder: string,  -- an absolute folder or ""
	languages: { { code: string, name: string } },
}
-- Settings › Capabilities. Off, a capability's Kite tools are hidden from every agent (tools/list) and refused;
-- `outside_files` off refuses reads and writes outside the chat's folder without asking. Memory, computer use,
-- context awareness and notifications are switched with their own actions (set_memory_enabled,
-- computer_set_enabled, set_awareness, set_notifications); memory and computer use off hide their tools too.
export type Capabilities = { browser: boolean, web: boolean, subagents: boolean, outside_files: boolean }
-- `kite.assistant`: Assistant.  `kite.capabilities`: Capabilities.
-- Actions:
--   set_assistant          arg: { name: string?, language: string?, tone: string?, instructions: string?,
--                          default_agent: string?, default_folder: string? } (the fields given change)
--   pick_assistant_folder  no arg; a folder picker for default_folder
--   set_capability         arg: { name: "browser" | "web" | "subagents" | "outside_files", on: boolean }
for _, name in { "set_assistant", "pick_assistant_folder", "set_capability" } do
	table.insert(M.actions, name)
end

-- ── Split rows and pinned close (fx/splitrow) ───────────────────────────────────────────────────────────────────
-- The sidebar shows a split as one row of its tabs side by side (a pinned one also keeps its tile). The ⌃Tab
-- switcher lists a split once: `kite.switcher.tabs` holds only its most recent pane. Closing a pane (close_tab)
-- leaves the others split while two or more are left.
-- close_tab on a pinned tab (⌘W, its ×) keeps it pinned: its page unloads (`sleeping`, no screenshot), it leaves a
--   split, and its next select opens its home (the address it was pinned on). Unpin first to close it for real.
-- Actions:
--   unsplit_tab      arg: number (that tab leaves the split, keeping its place and pin; one left closes the split)
--   move_split       arg: { before: number } (the split's tabs go just before that tab, in split order, as move_tab
--                    does; tabs in the pinned grid stay there)
for _, name in { "unsplit_tab", "move_split" } do
	table.insert(M.actions, name)
end

-- ── Import wizard (fx/impui, fx/impengine) ──────────────────────────────────────────────────────────────────────
-- - action `scan_import_sources` → `kite.import_sources`: { { browser: string, name: string, icon: string (host image key of the browser's real app icon), profiles: { { id: string, name: string, email: string?, avatar: string?, counts: { bookmarks, history, passwords, cookies, extensions, pinned, spaces, open_tabs: number }, needs: string? ("full_disk_access" | "keychain") } } } }
-- - action `import_profiles { items: { { browser, profile, target: "new" | <kite profile id>, name: string?, kinds: { bookmarks, history, passwords, cookies, extensions, pins, spaces, open_tabs: boolean } } } }`
-- - `kite.import_progress`: { running, current: { browser, profile, kind, done, total }?, results: { { browser, profile, kite_profile, counts, errors: { string } } } }
-- - action `cancel_import`; `kite.profiles[]` gains `source: string?`.
-- Engine (fx/impengine): `kite.bookmarks[]` gain `profile` (the Kite profile an import put them in; "default"
--   otherwise); history and saved logins are tagged the same way and autofill offers the tab's profile's logins first.
--   A new profile from an import gets `source` ("arc · Work");
--   importing the same source into "new" again reuses it. The profile gets a space named after it, with its Favorites pinned; each
--   source space becomes a Kite space (its new tabs open in the profile) with its pinned tabs, folders and open tabs
--   (asleep); open tabs outside a space go to the profile's space. Nothing is added twice.
--   `current.kind` is a `kinds` key; `done`/`total` count its items. `new_tab` with an `x-apple.systempreferences:`
--   URL opens that System Settings pane instead of a tab.
for _, name in { "scan_import_sources", "import_profiles", "cancel_import" } do
	table.insert(M.actions, name)
end

-- ── The agent at work (fx/working) ──────────────────────────────────────────────────────────────────────────────
-- `kite.chat` also has:
--   run      { started_at: number, ended_at: number?, activity: string }? the current (or last) turn: unix ms, and
--            its last step as one line ("open https://google.com", "" before the first). nil before a turn ran since
--            the chat was loaded.
--   question { id: string, questions: { Question } }? the agent's `ask_user` call waits on these (status "waiting");
--            answer with answer_question. kite-mcp's `ask_user` tool (every agent has it) blocks until then and
--            returns "Q: … / A: …" lines; a skipped one reads "(skipped)". With `form` (kite-mcp `ask_form`), the card
--            is a form instead (`questions` is empty): answer_question with one answer per field and `save`; no
--            answers is Cancel. Fields come pre-filled from the vault's saved details of its kind.
--   temporary        boolean  "Temporary chat": in no chat list, not remembered, deleted once another chat opens
--                             (or Kite quits)
--   personalization  boolean  false: its agents start without the assistant's and memory's preamble (from the next
--                             agent process on; until Kite quits)
-- Message gains `kind: string?` on tool messages: "read" | "search" | "browse" | "code" | "edit" | "question"
--   (`ask_user`: the step list's "Asked you") | "subagents" | "other".
-- `kite.running[]` also has `question: boolean` (it waits on a question; `pending_approval` is true then too).
-- `kite.chats[]` also has `archived: boolean`.
-- Control (derived in the UI, features/agent/control.luau): the tabs the open chat's agent and its subagents drive
--   are the `kite.activity` entries of those chats whose status is "working" or "waiting", unless the chat is
--   `taken_over`. The panel's control pill, the page's control bar and the pages' glow show from it.
export type Question = { question: string, options: { string }, allow_text: boolean }
export type AgentForm = { title: string, kind: string, site: string, saved: boolean, private: boolean?,
	fields: { { key: string, label: string, optional: boolean, value: string, secure: boolean? } } }
-- private (kite-mcp `card_add`): the values go to Kite's vault, never to the agent; no save switch; secure fields
-- are hidden as typed.
-- Actions:
--   secure_input_action       arg: { id: string, action: "open" | "cancel" }. Status-only question.secure
--                             { state: "preparing" | "ready" | "working" | "selecting" | "committing" }.
--                             No editable fields or answers: only AppKit can approve or supply a value.
--   answer_question           arg: { id: string, answers: { string | false }, save: boolean? } one per question (or form
--                             field), in order (false or "" skips it); save: a form's "Save to Kite Vault"
--   set_chat_temporary        arg: boolean (the open chat; none open: a new one)
--   set_chat_personalization  arg: boolean (the open chat; none open: a new one)
--   archive_chat              arg: { chat: number, archived: boolean? } (archived defaults to true)
for _, name in { "secure_input_action", "answer_question", "set_chat_temporary", "set_chat_personalization", "archive_chat" } do
	table.insert(M.actions, name)
end

-- ── Tab management: Bookmarks height, agent tab groups, live reorder (fx/tabmgmt) ─────────────────────────────────
-- `kite.bookmarks_height`: number, the Bookmarks section's height in points (its divider sets it; 0: as tall as its
--   rows, up to a few), kept across launches. The sidebar keeps it between two rows and 60% of its height.
-- `kite.tabs[]` also has `agent_group: number?`: the top chat of `agent_chat`'s tree (a subagent's tabs share their
--   parent's). The sidebar shows a group's tabs as one row (the chat, "N tabs"), folded unless opened.
-- Agent tabs are released once their group is done (no chat of the tree works and every tab is `agent_done`): each
--   goes to sleep once (`sleeping`; selecting it wakes it, as any tab), and one the user never selected closes
--   `KITE_AGENT_TAB_CLOSE_MINUTES` (30) after. A tab on screen or taken over (`take_over`) is never touched; one
--   handed off (`take_tab`, `tabs_handoff`) is the user's.
-- Actions:
--   set_bookmarks_height  arg: number? (nil or 0: as tall as its rows)
--   close_agent_tabs      arg: { chat: number } closes every tab of that group (`agent_group`)
--   move_tab              also takes { tab: number, after: number } (just after that tab, as `before` does)
for _, name in { "set_bookmarks_height", "close_agent_tabs" } do
	table.insert(M.actions, name)
end

-- ── Group reorder, the foot menu's Quit ─────────────────────────────────────────────────────────────────────────────
-- Actions:
--   move_folder  arg: { folder: number, before: number } or { folder: number, after: number } (a folder or tab group
--                dragged just before / after a sibling folder: same space or pinned area, same parent; else nothing)
--   quit         no arg (as ⌘Q)
for _, name in { "move_folder", "quit" } do
	table.insert(M.actions, name)
end


-- ── Settings › General and Appearance: browser prefs (settings phase 2, group A) ───────────────────────────────────
-- `kite.browser`: { startup: "restore" | "newtab", after_close: "next" | "recent", download_dir: string ("" =
--   ~/Downloads), download_ask: boolean, confirm_quit: boolean }, in prefs.json. startup "newtab": only pinned tabs
--   and tabs in folders come back, with a new tab in front. after_close "recent": closing the active tab shows the
--   last used one (else the neighbour below). download_ask: macOS's save panel for every download. confirm_quit: ⌘Q,
--   the close button and the foot menu's Quit ask "Quit Kite?" first.
-- `kite.appearance` also has full_url: boolean (the omnibox shows the whole address at rest) and reduce_motion:
--   boolean (as the system's Reduce motion: shorter transitions, presses keep still).
-- Actions:
--   set_browser_prefs       arg: any subset of `kite.browser`
--   choose_download_folder  no arg (a folder panel; sets download_dir)
--   open_downloads_folder   no arg (shows the downloads folder in Finder)
for _, name in { "set_browser_prefs", "choose_download_folder", "open_downloads_folder" } do
	table.insert(M.actions, name)
end

-- ── Remembered answers (Settings › Permissions) ────────────────────────────────────────────────────────────────────
-- `kite.remembered`: { { category: string, subject: string, allow: boolean } } answers kept in rules.json (Allow for
--   this project, or an allow in a "First time" category). subject: the command, path(s), site or tool it matches.
-- Actions:
--   forget_rule  arg: { category: string, subject: string } the next such action asks again
export type RememberedRule = { category: string, subject: string, allow: boolean }
table.insert(M.actions, "forget_rule")

-- ── Skills folder (Settings › Skills) ──────────────────────────────────────────────────────────────────────────────
-- Actions:
--   skills_refresh  no arg: republish `kite.skills` (Settings › Skills opens; folders added by hand show up)
--   skills_reveal   no arg: ~/Kite/skills in Finder
for _, name in { "skills_refresh", "skills_reveal" } do
	table.insert(M.actions, name)
end

-- ── Sleeping tabs, memory mode, duplicates (settings phase 2, group b) ────────────────────────────────────────────
-- `kite.tab_sleep`: TabSleep, saved in prefs.json. Hidden tabs sleep after `minutes` (0: the memory mode's time:
--   lenient 6 hours, balanced 20 minutes, aggressive 5 minutes) unless `enabled` is false; pinned ones too unless
--   `keep_pinned`. Tabs on screen, playing sound or using the camera or microphone never sleep.
export type TabSleep = { enabled: boolean, minutes: number, keep_pinned: boolean, mode: string }
-- Actions:
--   set_tab_sleep         arg: { enabled: boolean?, minutes: number?, keep_pinned: boolean?, mode: string? } (each optional)
--   sleep_other_tabs      no arg: every awake tab not on screen sleeps now (but those that stay awake)
--   close_duplicate_tabs  no arg: the current space's unpinned tabs on one url keep the copy used last; a `kite.notice`
--   set_space_profile     also takes { space: number, profile: string }
for _, name in { "set_tab_sleep", "sleep_other_tabs", "close_duplicate_tabs" } do
	table.insert(M.actions, name)
end

-- ── Privacy and About (settings-c) ──────────────────────────────────────────────────────────────────────────────────
-- `kite.privacy`: { block_ads: boolean (default true; off: no site is filtered, `kite.adblock.off` aside),
--   gpc: boolean (default false; every request says `Sec-GPC: 1`), private_erase: boolean (default true; the private
--   session's cookies and cache go once the last private tab closes, else they last until Kite quits),
--   offer_save_logins: boolean (default true; `kite.save_login` offers) } kept in prefs.json.
-- `kite.version`: string, Kite's version (Cargo's).
-- Actions:
--   set_privacy          arg: { block_ads: boolean?, gpc: boolean?, private_erase: boolean?, offer_save_logins: boolean? }
--   clear_browsing_data  arg: { history: boolean?, cookies: boolean?, cache: boolean? } every profile's (private tabs
--                        keep theirs); ends with a `kite.notice`
for _, name in { "set_privacy", "clear_browsing_data" } do
	table.insert(M.actions, name)
end

-- ── Updates (update.rs) ───────────────────────────────────────────────────────────────────────────────────────────
-- `kite.update`: Update? The newer version the update feed names (signed by Kite's release key); nil: none.
--   state "available", then after install_update "downloading" (progress 0..1), "installing" (Kite quits, the new
--   app takes its place and opens) or "failed" (error says why; install_update tries again).
export type Update = { version: string, notes: string, state: string, progress: number, error: string? }
-- Actions:
--   check_update    no arg: read the feed now; a `kite.notice` says when Kite is the latest
--   install_update  no arg: download `kite.update`, swap the app and restart
for _, name in { "check_update", "install_update" } do
	table.insert(M.actions, name)
end

-- ── Loadout instructions and default (settings-d1) ──────────────────────────────────────────────────────────────
-- `kite.loadouts[]` (Loadout, `save_loadouts`) also has `instructions: string?` (≤ 2000 characters; put before the
--   agent's first prompt while a chat runs on that loadout's agent, model and effort) and `default: boolean?` (at
--   most one: new chats start on it, its agent replacing Settings › Assistant's default agent).

return M
