--!strict
-- Settings, in a large dialog laid out as Ask's Settings is: at the left "Settings", a search that narrows the list,
-- and the pages in groups (a heading's tabs inset under it behind a rule); at the right the chosen page, a title over
-- sections of grouped rows (settings_kit). Pages live in settings_*.luau. An agent can ask Kite to show a page
-- (`kite.open_settings`).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Dialog = require("../kit/dialog")
local H = require("../host")
local K = require("./settings_kit")
local General = require("./settings_general")
local Appearance = require("./settings_appearance")
local Shortcuts = require("./settings_shortcuts")
local Spaces = require("./settings_spaces")
local Tabs = require("./settings_tabs")
local Performance = require("./settings_performance")
local Extensions = require("./settings_extensions")
local Agents = require("./settings_agents")
local Safety = require("./settings_safety")
local AI = require("./settings_ai")
local Tools = require("./settings_tools")
local Memory = require("./settings_memory")
local Profiles = require("./profiles")
local Passwords = require("./passwords")
local Privacy = require("./settings_privacy")
local Private = require("./settings_private")
local Developer = require("./settings_developer")
local About = require("./settings_about")
local ComputerPage = require("./settings_computer")
local ModelsPage = require("./settings_models")
local Assistant = require("./settings_assistant")
local ImportWizard = require("./import_wizard")

local C, M = T.color, T.motion
local Settings = {}

Settings.W, Settings.H = 1040, 720
Settings.open = ui.state("settings_open", false)
Settings.page = ui.state("settings_page", "general")
Settings.query = ui.state("settings_query", "")
Settings.MCP_LINE = Tools.MCP_LINE
AI.close = function()
	Settings.open:set(false)
end
ImportWizard.close = AI.close

type Route = {
	id: string,
	label: string,
	group: number?,
	icon: string?,
	build: () -> any,
	keys: string?, -- more words the search finds it by
	nav: string?, -- a heading's own name in the list (its first tab's page has the route's label)
	tabs: { string }?, -- a heading's tabs, by route id
	tab: boolean?, -- listed under its heading, not on its own
	parent: string?, -- a sub-page: not listed, its parent stays selected
}

local ROUTES: { Route } = {
	{ id = "profiles", label = "Profiles", icon = "person", group = 1, build = Profiles.page, keys = "account people work personal" },
	{ id = "general", label = "General", icon = "gear", group = 2, build = General.page, keys = "notifications import new tab search startup restore closing downloads save quit" },
	{ id = "shortcuts", label = "Keyboard shortcuts", icon = "keyboard", group = 2, build = Shortcuts.page, keys = "keys keymap preset built in" },
	{ id = "appearance", label = "Appearance", icon = "sun", group = 2, build = Appearance.page, keys = "theme dark light density text size dither grain sidebar full url address zoom reduce motion" },
	{ id = "spaces", label = "Spaces", nav = "Organization", icon = "layers", group = 2, build = Spaces.page, tabs = { "spaces", "tabs" }, keys = "workspace" },
	{ id = "tabs", label = "Tabs", tab = true, build = Tabs.page, keys = "sleep archive tidy" },
	{ id = "performance", label = "Performance", icon = "bolt", group = 2, build = Performance.page, keys = "memory battery sleep" },
	{ id = "extensions", label = "Extensions", icon = "puzzle", group = 2, build = Extensions.page, keys = "add-ons chrome web store" },
	{ id = "assistant", label = "Assistant", icon = "sparkle", group = 3, build = Assistant.assistant, keys = "ai features chat voice web search" },
	{ id = "agents", label = "Providers", icon = "plug", group = 3, build = Agents.page, keys = "api key claude codex openai anthropic" },
	{ id = "models", label = "Models", icon = "activity", group = 3, build = ModelsPage.page, keys = "loadouts effort reasoning" },
	{ id = "permissions", label = "Permissions", icon = "shield", group = 3, build = Safety.permissions, keys = "full access approvals checks" },
	{ id = "capabilities", label = "Capabilities", icon = "power", group = 3, build = Assistant.capabilities, keys = "tools" },
	{ id = "skills", label = "Skills", icon = "book", group = 3, build = AI.skills },
	{ id = "mcp", label = "MCP servers", icon = "code", group = 3, build = Tools.mcp, keys = "tools server" },
	{ id = "memory", label = "Memory", icon = "brain", group = 3, build = Memory.page, keys = "awareness remember" },
	{ id = "automations", label = "Automations", icon = "clock", group = 3, build = AI.automations, keys = "schedule" },
	{ id = "computer", label = "Computer use", icon = "monitor", group = 3, build = ComputerPage.page, keys = "desktop apps control" },
	{ id = "privacy", label = "Privacy", nav = "Privacy & security", icon = "lock", group = 4, build = Privacy.page, tabs = { "privacy", "private", "passwords" }, keys = "ads trackers cookies site permissions" },
	{ id = "private", label = "Private browsing", tab = true, build = Private.page, keys = "incognito" },
	{ id = "passwords", label = "Passwords", tab = true, build = Passwords.page, keys = "logins autofill" },
	{ id = "bin", label = "Bin", icon = "trash", group = 4, build = Safety.bin, keys = "deleted restore" },
	{ id = "developer", label = "Developer", icon = "terminal", group = 4, build = Developer.page, keys = "cli command line kite" },
	{ id = "about", label = "About Kite", icon = "info", group = 4, build = About.page, keys = "version update" },
	{ id = "import", label = "Import", parent = "general", build = ImportWizard.page, keys = "browser chrome arc safari bookmarks history" },
}
local byId: { [string]: Route } = {}
for _, r in ROUTES do
	byId[r.id] = r
end
-- Older names for pages (agents and `kite.open_settings` use some of them).
local ALIASES: { [string]: string } = { providers = "agents", checks = "permissions" }

local function current(): string
	local id = Settings.page:get()
	id = ALIASES[id] or id
	return if byId[id] then id else "general"
end

-- Opens Settings on a page.
function Settings.show(page: string?)
	if page then
		Settings.page:set(ALIASES[page] or page)
	end
	Settings.query:set("")
	Settings.open:set(true)
end
Passwords.manage = function()
	Settings.show("passwords")
end
General.go = function(id: string)
	Settings.page:set(id)
end

-- Search: a route shows while its label (or heading name, or keys) has the query.
local function matches(r: Route, q: string): boolean
	if q == "" then
		return true
	end
	local hay = string.lower(r.label .. " " .. (r.nav or "") .. " " .. (r.keys or ""))
	return string.find(hay, q, 1, true) ~= nil
end
local query = ui.computed(function()
	return string.lower((string.gsub(Settings.query:get(), "^%s*(.-)%s*$", "%1")))
end)
local function shown(r: Route): boolean
	local q = query:get()
	if matches(r, q) then
		return true
	end
	for _, id in r.tabs or {} do
		if matches(byId[id], q) then
			return true
		end
	end
	return false
end

-- A dot after a row: Full Access on (red, Permissions), automations proposed (gold, Automations).
local function badge(id: string): any
	if id == "permissions" then
		return ui.show(function()
			return H.permission_mode:get() == "full"
		end, function()
			return ui.div { w = 7, h = 7, rounded = T.radius.pill, bg = C.danger }
		end)
	elseif id == "automations" then
		return ui.show(function()
			for _, a in H.automations:get() do
				if a.proposed then
					return true
				end
			end
			return false
		end, function()
			return ui.div { w = 7, h = 7, rounded = T.radius.pill, bg = C.warning }
		end)
	end
	return nil
end

-- The list row for a top-level route (a heading lights while any of its tabs is chosen).
local function navRow(r: Route): any
	local on = ui.computed(function()
		local id = current()
		local parent = byId[id].parent
		if parent then
			id = parent
		end
		if r.tabs then
			return table.find(r.tabs, id) ~= nil
		end
		return id == r.id
	end)
	local filled = ui.computed(function()
		return on:get() and r.tabs == nil
	end)
	local label = r.nav or r.label
	-- The AI pages dim while Kite AI is off (Assistant has the switch).
	local dim = r.group == 3 and r.id ~= "assistant"
	return B.pressable {
		press_scale = 1,
		h = 34,
		px = 10,
		gap = 12,
		rounded = 8,
		shrink = 0,
		focusable = true,
		role = "tab",
		label = label,
		hidden = function()
			return not shown(r)
		end,
		opacity = if dim
			then function()
				return if H.ai_enabled:get() then 1 else 0.45
			end
			else nil,
		bg = ui.tween(filled, { from = C.clear, to = C.raised, duration = M.fast }),
		hover = { bg = C.card },
		on_click = function()
			Settings.page:set(if r.tabs then r.tabs[1] else r.id)
		end,
		ui.div {
			shrink = 0,
			opacity = ui.tween(on, { from = 0.55, to = 1, duration = M.fast }),
			color = ui.tween(on, { from = C.text_secondary, to = C.accent_text, duration = M.fast }),
			Icons.icon(r.icon or "dots", 15),
		},
		ui.text {
			label,
			grow = 1,
			truncate = true,
			text_size = T.type.body.size,
			color = ui.tween(on, { from = C.text_secondary, to = C.text, duration = M.fast }),
		},
		badge(r.id),
	}
end

-- A heading's tabs: smaller rows inset behind a rule.
local function tabList(r: Route): any
	local list: { [any]: any } = { grow = 1, gap = 2 }
	for _, id in r.tabs or {} do
		local t = byId[id]
		local on = ui.computed(function()
			return current() == id
		end)
		table.insert(list, B.pressable {
			press_scale = 1,
			h = 28,
			px = 10,
			rounded = 7,
			focusable = true,
			role = "tab",
			label = t.label,
			hidden = function()
				return query:get() ~= "" and not matches(t, query:get()) and not matches(r, query:get())
			end,
			bg = ui.tween(on, { from = C.clear, to = C.raised, duration = M.fast }),
			hover = { bg = C.card },
			on_click = function()
				Settings.page:set(id)
			end,
			ui.text {
				t.label,
				grow = 1,
				truncate = true,
				text_size = T.type.body.size,
				color = ui.tween(on, { from = C.text_muted, to = C.text, duration = M.fast }),
			},
		})
	end
	return ui.row {
		pt = 2,
		pb = 4,
		pl = 17,
		gap = 9,
		hidden = function()
			return not shown(r)
		end,
		ui.div { w = 1, bg = C.line_subtle, shrink = 0 },
		ui.column(list),
	}
end

local searchRef = ui.ref()

local function searchBox(): any
	return ui.row {
		h = 30,
		px = 9,
		gap = 7,
		shrink = 0,
		items = "center",
		rounded = 8,
		bg = C.card,
		color = C.text_muted,
		Icons.icon("search", 13),
		ui.input {
			ref = searchRef,
			label = "Search settings",
			value = Settings.query,
			placeholder = "Search",
			placeholder_color = C.text_faint,
			grow = 1,
			min_w = 0,
			h_full = true,
			p = 0,
			border = 0,
			focus = { border = 0, outline = 0 },
			bg = C.clear,
			color = C.text,
			caret_color = C.accent,
			text_size = T.type.body.size,
			on_key = function(e: any): boolean?
				if e.key == "Escape" and Settings.query:peek() ~= "" then
					Settings.query:set("")
					return true
				end
				if e.key == "Enter" then
					local q = query:peek()
					for _, r in ROUTES do
						if not r.parent and matches(r, q) then
							Settings.page:set(r.id)
							return true
						end
					end
				end
				return nil
			end,
		},
		ui.show(function()
			return Settings.query:get() ~= ""
		end, function()
			return B.icon { icon = "close", size = 12, tooltip = "Clear", on_click = function()
				Settings.query:set("")
			end }
		end),
	}
end

local function nav(): any
	local groups: { any } = {}
	local last: number? = nil
	local group: { [any]: any } = {}
	for _, r in ROUTES do
		if r.group then
			if r.group ~= last then
				local members: { Route } = {}
				group = {
					gap = 2,
					members = members,
					hidden = function()
						for _, m in members do
							if shown(m) then
								return false
							end
						end
						return true
					end,
				}
				table.insert(groups, group)
				last = r.group
			end
			table.insert(group.members, r)
			table.insert(group, navRow(r))
			if r.tabs then
				table.insert(group, tabList(r))
			end
		end
	end
	local list: { [any]: any } = { gap = 18, pb = 20 }
	for _, g in groups do
		g.members = nil
		table.insert(list, ui.column(g))
	end
	return ui.column {
		w = 236,
		shrink = 0,
		h_full = true,
		pl = 16,
		pr = 8,
		pt = 28,
		role = "tablist",
		ui.text { "Settings", px = 2, pb = 18, font = T.font.display, text_size = 23, weight = T.type.heading.weight, line_height = 29 },
		searchBox(),
		ui.scroll { grow = 1, min_h = 0, mt = 14, ui.column(list) },
	}
end

function Settings.content(): any
	return ui.row {
		grow = 1,
		w_full = true,
		min_h = 0,
		bg = C.window,
		-- "/" focuses the search.
		on_key = function(e: any): boolean?
			if e.key == "/" and not e.editing then
				local el = searchRef:get()
				if el then
					el:focus()
					return true
				end
			end
			return nil
		end,
		nav(),
		ui.column {
			grow = 1,
			min_w = 0,
			relative = true,
			ui.presence(current, function(id: string)
				local r = byId[id]
				local parent = if r.parent then byId[r.parent] else nil
				return ui.scroll {
					grow = 1,
					ui.column {
						pl = 40,
						pr = 56,
						pt = 28,
						pb = 48,
						gap = 14,
						max_w = 800,
						if parent
							then ui.row {
								gap = 2,
								items = "center",
								color = C.text_muted,
								Icons.icon("back", 12),
								K.link { label = parent.label, on_click = function()
									Settings.page:set(parent.id)
								end },
							}
							else nil,
						r.build(),
					},
				}
			end, {
				grow = 1,
				mode = "wait",
				enter = { opacity = { 0, 1 }, y = { 6, 0 }, duration = M.medium, ease = M.ease.enter },
				exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
			}),
			ui.div {
				absolute = true,
				top = 12,
				right = 12,
				B.icon { icon = "close", tooltip = "Close", keys = "esc", on_click = function()
					Settings.open:set(false)
				end },
			},
		},
	}
end

function Settings.dialog(): any
	-- An agent asked Kite to show a page (a provider to paste a key for: its form, filled).
	local seen = 0
	ui.effect(function()
		local o = H.open_settings:get()
		if o and o.id ~= seen then
			seen = o.id
			if o.provider then
				for _, p in H.providers:peek() do
					if p.name == o.provider then
						Agents.fill(p)
					end
				end
			end
			Settings.show(o.section)
		end
	end)
	return Dialog {
		open = Settings.open,
		title = "Settings",
		bare = true,
		w = Settings.W,
		h = Settings.H,
		Settings.content(),
	}
end

return Settings
