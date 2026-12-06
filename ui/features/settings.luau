--!strict
-- Settings, in a dialog: grouped pages in a list at the left, the chosen page at the right. Each page is a title in
-- the display face, a line on what it's for, and cards of rows (settings_kit). Pages live in settings_*.luau.
-- An agent can ask Kite to show a page (`kite.open_settings`).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Dialog = require("../kit/dialog")
local H = require("../host")
local General = require("./settings_general")
local Agents = require("./settings_agents")
local Safety = require("./settings_safety")
local AI = require("./settings_ai")
local Tools = require("./settings_tools")
local Memory = require("./settings_memory")
local Profiles = require("./profiles")
local Passwords = require("./passwords")
local ComputerPage = require("./settings_computer")
local ModelsPage = require("./settings_models")
local Assistant = require("./settings_assistant")
local ImportWizard = require("./import_wizard")

local C, M = T.color, T.motion
local Settings = {}

Settings.open = ui.state("settings_open", false)
Settings.page = ui.state("settings_page", "general")
Settings.MCP_LINE = Tools.MCP_LINE
AI.close = function()
	Settings.open:set(false)
end
ImportWizard.close = AI.close

local GROUPS = {
	{ label = "Kite", pages = {
		{ id = "general", label = "General", icon = "gear", build = General.page },
		{ id = "permissions", label = "Permissions", icon = "shield", build = Safety.permissions },
		{ id = "computer", label = "Computer Use", icon = "monitor", build = ComputerPage.page },
		{ id = "profiles", label = "Profiles", icon = "layers", build = Profiles.page },
	} },
	{ label = "Agents", pages = {
		{ id = "assistant", label = "Assistant", icon = "sparkle", build = Assistant.assistant },
		{ id = "agents", label = "Providers", icon = "plug", build = Agents.page },
		{ id = "models", label = "Models", icon = "activity", build = ModelsPage.page },
		{ id = "capabilities", label = "Capabilities", icon = "power", build = Assistant.capabilities },
		{ id = "automations", label = "Automations", icon = "clock", build = AI.automations },
		{ id = "mcp", label = "MCP servers", icon = "code", build = Tools.mcp },
		{ id = "skills", label = "Skills", icon = "book", build = AI.skills },
		{ id = "memory", label = "Memory", icon = "brain", build = Memory.page },
	} },
	{ label = "Data", pages = {
		{ id = "passwords", label = "Passwords", icon = "key", build = Passwords.page },
		{ id = "bin", label = "Bin", icon = "trash", build = Safety.bin },
		{ id = "import", label = "Import", icon = "download", build = ImportWizard.page },
	} },
}
-- Older names for pages (agents and `kite.open_settings` use some of them).
local ALIASES: { [string]: string } = { providers = "agents", checks = "permissions", appearance = "general" }

-- Opens Settings on a page.
function Settings.show(page: string?)
	if page then
		Settings.page:set(ALIASES[page] or page)
	end
	Settings.open:set(true)
end
Passwords.manage = function()
	Settings.show("passwords")
end

local function navItem(p: any): any
	local current = ui.computed(function()
		return (ALIASES[Settings.page:get()] or Settings.page:get()) == p.id
	end)
	return B.pressable {
		press_scale = 1,
		h = 34,
		px = 10,
		gap = 10,
		rounded = T.radius.md,
		focusable = true,
		role = "tab",
		label = p.label,
		color = ui.tween(current, { from = C.text_secondary, to = C.text, duration = M.fast }),
		bg = ui.tween(current, { from = C.clear, to = C.selected, duration = M.fast }),
		hover = { bg = C.raised },
		on_click = function()
			Settings.page:set(p.id)
		end,
		ui.div {
			color = ui.tween(current, { from = C.text_muted, to = C.accent_text, duration = M.fast }),
			Icons.icon(p.icon, 16),
		},
		ui.text { p.label, weight = 500, grow = 1, truncate = true, text_size = T.type.label.size },
		-- Full Access on: a red dot by Permissions; proposals waiting: a gold one by Automations.
		if p.id == "permissions"
			then ui.show(function()
				return H.permission_mode:get() == "full"
			end, function()
				return ui.div { w = 7, h = 7, rounded = T.radius.pill, bg = C.danger }
			end)
			elseif p.id == "automations" then ui.show(function()
				for _, a in H.automations:get() do
					if a.proposed then
						return true
					end
				end
				return false
			end, function()
				return ui.div { w = 7, h = 7, rounded = T.radius.pill, bg = C.warning }
			end)
			else nil,
	}
end

function Settings.content(): any
	local nav = {}
	local builders: { [string]: () -> any } = {}
	for _, g in GROUPS do
		table.insert(nav, ui.text {
			string.upper(g.label),
			px = 10,
			pt = if #nav == 0 then 0 else 14,
			pb = 6,
			color = C.text_faint,
			text_size = T.type.caps.size,
			weight = T.type.caps.weight,
			letter_spacing = 0.8,
		})
		for _, p in g.pages do
			builders[p.id] = p.build
			table.insert(nav, navItem(p))
		end
	end
	return ui.row {
		grow = 1,
		w_full = true,
		min_h = 0,
		ui.column {
			w = 212,
			shrink = 0,
			px = 10,
			pt = 18,
			pb = 12,
			gap = 2,
			bg = C.window,
			border_sides = { 0, 1, 0, 0 },
			border_color = C.line_subtle,
			role = "tablist",
			ui.row {
				px = 10,
				pb = 20,
				gap = 9,
				items = "center",
				ui.div { color = C.accent, Icons.icon("kite", 20) },
				ui.text { "Settings", font = T.font.display, text_size = T.type.heading.size, weight = T.type.heading.weight },
			},
			table.unpack(nav),
		},
		ui.column {
			grow = 1,
			min_w = 0,
			relative = true,
			ui.presence(function()
				local id = Settings.page:get()
				return ALIASES[id] or id
			end, function(id: string)
				local build = builders[id] or General.page
				return ui.scroll {
					grow = 1,
					ui.column { px = 32, pt = 32, pb = 36, build() },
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
	local shown = 0
	ui.effect(function()
		local o = H.open_settings:get()
		if o and o.id ~= shown then
			shown = o.id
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
		w = 860,
		h = 660,
		Settings.content(),
	}
end

return Settings
