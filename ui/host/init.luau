--!strict
-- The only door to app state. Live in the app (Rust publishes `kite.*`, contract.luau); otherwise (`zgx-run ui/`,
-- the gallery) `mock.luau` publishes the same keys with sample data and implements every action locally.
--
--   local H = require("../host")
--   H.tabs:get()             -- kite.tabs
--   H.active()               -- the active tab (tracked), or nil
--   H.act("select_tab", id)  -- an action
local contract = require("@self/contract")
type Tab = contract.Tab
type Chat = contract.Chat
type Message = contract.Message
type AgentInfo = contract.AgentInfo

local H = {}
H.contract = contract
H.live = ui.shared("kite.live", false):peek() == true
H.tabs = ui.shared("kite.tabs", {} :: { Tab })
H.agents = ui.shared("kite.agents", {} :: { AgentInfo })
H.chat = ui.shared("kite.chat", nil :: Chat?)
H.chats = ui.shared("kite.chats", {} :: { { id: number, title: string, agent: string, updated: number, origin: string? } })
H.panel = ui.shared("kite.panel", false)
H.providers = ui.shared("kite.providers", {} :: { { name: string, base_url: string, model: string, has_key: boolean } })
H.mcp = ui.shared("kite.mcp", { port = 0, running = false })
H.write_in_project = ui.shared("kite.write_in_project", "allow")
H.browsers = ui.shared("kite.browsers", {} :: { { id: string, name: string, cookies: boolean? } })
H.suggestions = ui.shared("kite.suggestions", {} :: { contract.Suggestion })
H.notice = ui.shared("kite.notice", nil :: { id: number, text: string, kind: string }?)
H.sidebar = ui.shared("kite.sidebar", true)
H.permission_mode = ui.shared("kite.permission_mode", "guard")
H.checks = ui.shared("kite.checks", {} :: { contract.CheckSetting })
H.bin = ui.shared("kite.bin", {} :: { contract.BinItem })
H.show_click_target = ui.shared("kite.show_click_target", false)
H.appearance = ui.shared("kite.appearance", { theme = "auto", density = "compact", text_size = 13, dither = true, grain = true,
	full_url = false, reduce_motion = false })
H.browser = ui.shared("kite.browser", { startup = "restore", after_close = "next", download_dir = "", download_ask = false,
	confirm_quit = false })
H.shortcuts = ui.shared("kite.shortcuts", { preset = "kite", presets = { "kite" }, keys = {} :: { [string]: string } })
H.dictation = ui.shared("kite.dictation", { state = "idle", text = "", final = false, error = nil :: string? })
H.adblock = ui.shared("kite.adblock", { off = {}, blocked = {}, rules = 0 } :: { off: { string }, blocked: { { tab: number, count: number } }, rules: number })
H.boosts = ui.shared("kite.boosts", {} :: { contract.Boost })
H.downloads = ui.shared("kite.downloads", {} :: { contract.Download })
H.dialogs = ui.shared("kite.dialogs", {} :: { contract.PageDialog })
H.zoom = ui.shared("kite.zoom", { ui = 1, sites = {} } :: { ui: number, sites: { [string]: number } })
H.private = ui.shared("kite.private", { tabs = {}, locked = false } :: { tabs: { number }, locked: boolean })
H.spaces = ui.shared("kite.spaces", {} :: { contract.Space })
H.space = ui.shared("kite.space", 0)
H.folders = ui.shared("kite.folders", {} :: { contract.Folder })
H.archive = ui.shared("kite.archive", {} :: { contract.Archived })
H.archive_hours = ui.shared("kite.archive_hours", 12)
H.split = ui.shared("kite.split", { tabs = {}, ratios = {}, shown = false, gap = 6 } :: contract.Split)
H.peek = ui.shared("kite.peek", nil :: contract.Peek?)
H.switcher = ui.shared("kite.switcher", nil :: contract.Switcher?)
H.tidying = ui.shared("kite.tidying", false)
H.page_summary = ui.shared("kite.page_summary", nil :: { tab: number, url: string, title: string, status: string, text: string }?)
H.automations = ui.shared("kite.automations", {} :: { contract.Automation })
H.mcp_servers = ui.shared("kite.mcp_servers", {} :: { { name: string, command: string, url: string, env_keys: { string } } })
H.skills = ui.shared("kite.skills", {} :: { { name: string, description: string, enabled: boolean, builtin: boolean } })
H.memory = ui.shared("kite.memory", { enabled = true, retention = 0, files = {}, open = nil, changes = {} } :: contract.Memory)
H.ai_enabled = ui.shared("kite.ai_enabled", true)
H.awareness = ui.shared("kite.awareness", {
	enabled = false, paused_until = 0, desktop = false, accessibility = "not_asked", summary = false, retention = 7,
	blocklist = {}, skip_profiles = {}, today = 0, bytes = 0,
} :: contract.Awareness)
H.projects = ui.shared("kite.projects", {} :: { contract.Project })
H.running = ui.shared("kite.running", {} :: { contract.RunningChat })
H.pending_count = ui.shared("kite.pending_count", 0)
H.notifications = ui.shared("kite.notifications", true)
H.external = ui.shared("kite.external", { ["claude-code"] = false, codex = false } :: { [string]: boolean })
H.cli_full_access = ui.shared("kite.cli_full_access", false)
H.cli_installed = ui.shared("kite.cli_installed", false)
H.open_settings = ui.shared("kite.open_settings", nil :: { id: number, section: string, provider: string? }?)
H.profiles = ui.shared("kite.profiles", {} :: { contract.Profile })
H.board = ui.shared("kite.board", { project = nil, posts = {} } :: { project: number?, posts: { contract.BoardPost } })
H.activity = ui.shared("kite.activity", {} :: { contract.ActivityTab })
H.activity_open = ui.shared("kite.activity_open", false)
H.timeline = ui.shared("kite.timeline", {} :: { contract.TimelineStep })
H.mentions = ui.shared("kite.mentions", { q = "", items = {} } :: { q: string, items: { contract.Attachment } })
H.autofill = ui.shared("kite.autofill", {} :: { contract.AutofillTab })
H.save_login = ui.shared("kite.save_login", nil :: { tab: number, origin: string, username: string, update: boolean }?)
H.passwords = ui.shared("kite.passwords", { entries = {}, never = {}, touch_id = true, secure = {} } :: {
	entries: { contract.SavedLogin }, never: { string }, touch_id: boolean, secure: { contract.SecureCredential },
})
H.password_revealed = ui.shared("kite.password_revealed", nil :: { id: number, secret: string }?)
H.sidebar_width = ui.shared("kite.sidebar_width", 210)
H.bookmarks_height = ui.shared("kite.bookmarks_height", 0)
H.bookmarks = ui.shared("kite.bookmarks", {} :: { contract.Bookmark })
H.space_profiles = ui.shared("kite.space_profiles", {} :: { [string]: string })
H.extensions = ui.shared("kite.extensions", {} :: { contract.Extension })
H.extensions_restart = ui.shared("kite.extensions_restart", 0)
H.tab_sleep = ui.shared("kite.tab_sleep", { enabled = true, minutes = 0, keep_pinned = false, mode = "balanced" } :: contract.TabSleep)
H.site_info = ui.shared("kite.site_info", nil :: contract.SiteInfo?)
H.computer = ui.shared("kite.computer", { enabled = false, accessibility = false, screen_recording = false, deny = {}, active = {} } :: contract.Computer)
H.closed = ui.shared("kite.closed", {} :: { contract.ClosedTab })
H.palette = ui.shared("kite.palette", { q = "", tabs = {}, closed = {}, chats = {}, bookmarks = {}, history = {} } :: contract.PaletteResults)
H.open_palette = ui.shared("kite.open_palette", 0)
H.fullscreen = ui.shared("kite.fullscreen", {} :: { number })
H.loadouts = ui.shared("kite.loadouts", {} :: { contract.Loadout })
H.permission_prompt = ui.shared("kite.permission_prompt", {} :: { contract.PermissionPrompt })
H.site_permissions = ui.shared("kite.site_permissions", {} :: { contract.SitePermission })
H.remembered = ui.shared("kite.remembered", {} :: { contract.RememberedRule })
H.import = ui.shared("kite.import", nil :: contract.ImportProgress?)
-- The import wizard (contract "Import wizard"): browsers and profiles on this Mac, and the running or last import.
H.import_sources = ui.shared("kite.import_sources", {} :: { any })
H.import_progress = ui.shared("kite.import_progress", { running = false, current = nil, results = {} } :: any)
H.assistant = ui.shared("kite.assistant", {
	name = "Kite", language = "system", system_language = "English", tone = "balanced", instructions = "",
	default_agent = "", default_folder = "", languages = {},
} :: contract.Assistant)
H.capabilities = ui.shared("kite.capabilities", { browser = true, web = true, subagents = true, outside_files = true } :: contract.Capabilities)
H.privacy = ui.shared("kite.privacy", { block_ads = true, gpc = false, private_erase = true, offer_save_logins = true })
H.version = ui.shared("kite.version", "")
H.update = ui.shared("kite.update", nil :: contract.Update?)

-- The project with id `id` (tracked), or nil.
function H.project(id: number?): contract.Project?
	for _, p in H.projects:get() do
		if p.id == id then
			return p
		end
	end
	return nil
end

-- Tab ids in sidebar order (tracked): changes only when tabs come, go or move, so a list keyed on it rebuilds no
-- row when a title or progress changes; rows read their tab with `H.tab(id)`.
H.tabIds = ui.computed(function(): { number }
	local ids = {}
	for _, tab in H.tabs:get() do
		table.insert(ids, tab.id)
	end
	return ids
end)

-- The sidebar's rows (tracked), in order: the current space's pinned area, then its tabs. A number is a tab id; a string
-- "f<id>" is a folder's header. Tabs of the other spaces, and tabs under a closed folder, are left out.
H.rows = ui.computed(function(): { any }
	local tabs = H.tabs:get()
	local folders = H.folders:get()
	local space = H.space:get()
	local rows = {}
	local function area(pinned: boolean, parent: number?)
		for _, f in folders do
			if f.pinned == pinned and f.space == space and f.parent == parent then
				table.insert(rows, "f" .. f.id)
				if f.open then
					area(pinned, f.id)
				end
			end
		end
		for _, t in tabs do
			local p = t :: any
			if p.visible ~= false and (p.pinned == true) == pinned and p.folder == parent then
				table.insert(rows, t.id)
			end
		end
	end
	area(true, nil)
	area(false, nil)
	return rows
end)

-- The folder with id `id` (tracked), or nil.
function H.folder(id: number): contract.Folder?
	for _, f in H.folders:get() do
		if f.id == id then
			return f
		end
	end
	return nil
end

-- The tab with id `id` (tracked), or nil once it closed.
function H.tab(id: number): Tab?
	for _, tab in H.tabs:get() do
		if tab.id == id then
			return tab
		end
	end
	return nil
end

-- The profile with id `id` (tracked), or nil.
function H.profile(id: string?): contract.Profile?
	for _, p in H.profiles:get() do
		if p.id == id then
			return p
		end
	end
	return nil
end

-- The active tab, tracked.
function H.active(): Tab?
	for _, tab in H.tabs:get() do
		if tab.active then
			return tab
		end
	end
	return nil
end

-- The open chat's status ("idle" when none), tracked.
function H.status(): string
	local chat = H.chat:get()
	return if chat then chat.status else "idle"
end

-- The open chat's message ids (tracked): changes only when messages come or go, so streaming text into the last
-- one rebuilds no row; rows read their message with `H.message(id)`.
H.messageIds = ui.computed(function(): { number }
	local ids = {}
	local chat = H.chat:get()
	if chat then
		for _, m in chat.messages do
			table.insert(ids, m.id)
		end
	end
	return ids
end)

-- The open chat's message with id `id` (tracked), or nil.
function H.message(id: number): Message?
	local chat = H.chat:get()
	if chat then
		for _, m in chat.messages do
			if m.id == id then
				return m
			end
		end
	end
	return nil
end

-- The agent with id `id` (tracked), or nil.
function H.agent(id: string?): AgentInfo?
	for _, a in H.agents:get() do
		if a.id == id then
			return a
		end
	end
	return nil
end

local mock: { [string]: any } = if H.live then {} else require("@self/mock")(H)
H.mock = mock

function H.act(name: string, arg: any?)
	if H.live then
		ui.invoke(name, arg)
	else
		mock[name](arg)
	end
end

return H
