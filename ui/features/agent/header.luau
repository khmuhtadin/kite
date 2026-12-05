--!strict
-- The panel's header, level with the traffic lights, as in Aside and Ask: the chat's title ▾ (its status orb; a gold
-- count of approvals waiting anywhere), then new chat (⌘⇧E), full screen and close. The title opens the chat menu:
-- the project, the timeline and settings, the chats running now, and every chat (resting on one shows its first
-- lines). The agent and model are the composer's pill (loadouts).
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Orb = require("../../kit/orb")
local Popover = require("../../kit/popover")
local Tip = require("../../kit/tooltip")
local H = require("../../host")
local Names = require("./names")
local Projects = require("./projects")
local Running = require("./running")
local Timeline = require("./timeline")
local History = require("./history")

local C, S = T.color, T.size
local Header = {}

-- Set by the panel: opens the settings dialog (at a page, when given).
Header.openSettings = function(_page: string?) end

local function ago(t: number): string
	local d = os.time() - t
	if d < 60 then
		return "now"
	elseif d < 3600 then
		return math.floor(d / 60) .. "m"
	elseif d < 86400 then
		return math.floor(d / 3600) .. "h"
	end
	return math.floor(d / 86400) .. "d"
end

-- "Claude Code · Lisbon trip · subagent".
local function subtitle(c: any, a: any?): string
	local parts = { Names.name(a or { id = c.agent, name = c.agent, kind = "acp", models = {} }) }
	local p = H.project(c.project)
	if p then
		table.insert(parts, p.name)
	end
	if c.parent then
		table.insert(parts, "subagent")
	end
	if c.origin then
		table.insert(parts, "via " .. c.origin)
	end
	return table.concat(parts, "  ·  ")
end

-- A running chat's orb status ("working", or "waiting" for an approval), else nil.
local function runningStatus(id: number): string?
	for _, r in H.running:peek() do
		if r.chat == id then
			return if r.pending_approval then "waiting" else r.status
		end
	end
	return nil
end

Header.menuOpen = ui.state("chats_open", false)
local MENU_W = 320 -- the title menu (its padding is 6)

local function chatRow(c: any): any
	local a = H.agent(c.agent)
	return B.pressable {
		press_scale = 1,
		w_full = true,
		min_w = 0,
		h = 48,
		px = 8,
		gap = 10,
		rounded = T.radius.md,
		focusable = true,
		role = "option",
		label = c.title,
		bg = function()
			local chat = H.chat:get()
			return if chat and chat.id == c.id then C.selected else C.clear
		end,
		hover = { bg = C.raised },
		focus = { bg = C.raised },
		tooltip = if c.preview then History.card(c) else nil,
		tooltip_delay = 350,
		tooltip_placement = { side = "left", align = "center", offset = 10 },
		on_click = function()
			Header.menuOpen:set(false)
			H.act("open_chat", c.id)
		end,
		Names.chip(a or { id = c.agent, name = c.agent, kind = "acp", models = {} }, 24),
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 2,
			ui.text { c.title, truncate = true, weight = 500, text_size = T.type.label.size },
			ui.text { subtitle(c, a), color = C.text_muted, text_size = T.type.small.size - 0.5, truncate = true },
		},
		if runningStatus(c.id)
			then Orb { status = runningStatus(c.id) :: string, size = 14 }
			else ui.text { ago(c.updated), shrink = 0, color = C.text_faint, text_size = T.type.small.size, font = T.font.mono },
	}
end

local function caps(text: string): any
	return ui.text {
		text,
		px = 8,
		pt = 10,
		pb = 4,
		color = C.text_muted,
		text_size = T.type.caps.size,
		weight = T.type.caps.weight,
		letter_spacing = 0.6,
	}
end

-- A small chip at the top of the menu (timeline, settings).
local function chip(icon: string, text: string, on_click: () -> ()): any
	return B.pressable {
		press_scale = 0.97,
		h = 26,
		px = 8,
		gap = 5,
		shrink = 0,
		rounded = T.radius.sm,
		color = C.text_muted,
		hover = { bg = C.raised, color = C.text_secondary },
		role = "button",
		on_click = on_click,
		Icons.icon(icon, 13),
		ui.text { text, text_size = T.type.small.size },
	}
end

-- The title's menu: the project, timeline and settings; the chats running now; every chat.
local function chatMenu(): any
	local rows = {}
	for _, c in H.chats:peek() do
		if (c :: any).parent == nil and #rows < 100 then
			table.insert(rows, chatRow(c))
		end
	end
	local running = H.running:peek()
	local steps = #H.timeline:peek()
	return ui.column {
		gap = 0,
		w = MENU_W - 12,
		ui.row {
			px = 2,
			pb = 4,
			gap = 2,
			min_w = 0,
			items = "center",
			Projects.picker(),
			if steps > 0
				then chip("clock", steps .. (if steps == 1 then " step" else " steps"), function()
					Header.menuOpen:set(false)
					Timeline.expanded:set(true)
				end)
				else nil,
			ui.div { grow = 1 },
			B.icon { icon = "gear", tooltip = "Settings", keys = "⌘,", size = 15, on_click = function()
				Header.menuOpen:set(false)
				Header.openSettings()
			end },
		},
		ui.div { h = 1, mx = -6, bg = C.line_subtle },
		if #running > 0 then caps("RUNNING") else nil,
		if #running > 0 then ui.column { gap = 1, min_w = 0, table.unpack(Running.rows(running)) } else nil,
		caps("CHATS"),
		if #rows == 0
			then ui.text { "No chats yet. Start one with ⌘⇧E.", px = 8, pb = 8, color = C.text_muted, text_size = T.type.small.size }
			else ui.scroll { max_h = 340, w = MENU_W - 12, ui.column { gap = 1, min_w = 0, table.unpack(rows) } },
	}
end

local function titleButton(): any
	return B.pressable(Tip.add({
		press_scale = 1,
		h = 30,
		pl = 6,
		pr = 6,
		gap = 7,
		min_w = 0,
		shrink = 1,
		rounded = T.radius.md,
		hover = { bg = C.raised },
		role = "button",
		label = "Chats",
		on_click = function()
			Header.menuOpen:set(not Header.menuOpen:peek())
		end,
		Orb { status = H.status, size = 16 },
		ui.text {
			function()
				local chat = H.chat:get()
				return if chat then chat.title else "New chat"
			end,
			shrink = 1,
			min_w = 0,
			truncate = true,
			weight = 600,
			text_size = T.type.label.size,
		},
		ui.div { shrink = 0, color = C.text_muted, Icons.icon("chevron_down", 14) },
		ui.show(function()
			return H.pending_count:get() > 0
		end, function()
			return ui.text {
				function()
					return tostring(H.pending_count:get())
				end,
				shrink = 0,
				min_w = 16,
				h = 16,
				px = 4,
				rounded = T.radius.pill,
				bg = C.warning,
				color = C.on_ink,
				text_size = 10,
				weight = 700,
				align = "center",
				line_height = 16,
			}
		end),
	}, "Chats, projects and the timeline"))
end

function Header.newChat()
	local chat = H.chat:peek()
	local default = H.assistant:peek().default_agent
	local agent = if default ~= "" then default elseif chat then chat.agent else nil
	if agent == nil then
		local first = H.agents:peek()[1]
		agent = if first then first.id else "claude-code"
	end
	H.act("new_chat", { agent = agent, cwd = if chat then chat.cwd else nil })
end

function Header.view(): any
	return ui.row {
		h = S.titlebar,
		shrink = 0,
		min_w = 0,
		window_drag = true,
		items = "center",
		pl = 8,
		pr = 6,
		gap = 2,
		ui.row {
			grow = 1,
			min_w = 0,
			Popover {
				open = Header.menuOpen,
				label = "Chats",
				w = MENU_W,
				placement = { side = "bottom", align = "start", offset = 6 },
				anchor = titleButton(),
				build = chatMenu,
			},
		},
		B.icon { icon = "compose", tooltip = "New chat", keys = "⌘⇧E", size = 15, on_click = Header.newChat },
		B.icon { icon = "expand", tooltip = "Full screen", size = 15, on_click = function()
			H.act("agent_fullscreen")
		end },
		B.icon { icon = "close", tooltip = "Close panel", keys = "⌘E", on_click = function()
			H.act("toggle_panel")
		end },
	}
end

return Header
