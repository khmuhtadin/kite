--!strict
-- The panel's header, level with the traffic lights: the chat's title › (its status mark; a magenta count of
-- approvals waiting anywhere), then new chat (⌘⇧E), full screen and close. The title opens the chat menu:
-- the timeline and settings, the chats running now, and every chat (resting on one shows its first
-- lines). The agent and model are the composer's pill (loadouts).
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Orb = require("../../kit/orb")
local Popover = require("../../kit/popover")
local Tip = require("../../kit/tooltip")
local H = require("../../host")
local Names = require("./names")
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
local MENU_W = 330 -- the title menu (its padding is 6)

local function chatRow(c: any): any
	local a = H.agent(c.agent)
	return B.pressable {
		press_scale = 1,
		w_full = true,
		min_w = 0,
		h = 44,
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
		Names.chip(a or { id = c.agent, name = c.agent, kind = "acp", models = {} }, 20),
		ui.column {
			grow = 1,
			min_w = 0,
			ui.text { c.title, truncate = true, weight = T.type.label.weight, text_size = 13 },
			ui.text { subtitle(c, a), color = C.text_muted, text_size = 12, truncate = true },
		},
		if runningStatus(c.id) == "waiting"
			then ui.text {
				"Needs you",
				shrink = 0,
				h = 18,
				px = 8,
				rounded = T.radius.pill,
				bg = C.accent,
				color = C.on_accent,
				text_size = 11,
				weight = T.type.label.weight,
				line_height = 18,
			}
			elseif runningStatus(c.id) then Orb { status = runningStatus(c.id) :: string, size = 12 }
			else ui.text { ago(c.updated), shrink = 0, color = C.text_muted, text_size = 12 },
	}
end

local function caps(text: string): any
	return ui.text {
		text,
		px = 6,
		pt = 8,
		pb = 6,
		color = C.text_muted,
		text_size = T.type.caps.size,
		weight = T.type.caps.weight,
		letter_spacing = T.type.caps.size * 0.08,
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

-- The title's menu: the timeline and settings; the chats running now; every chat.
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
		if #running > 0 then caps("RUNNING") else nil,
		if #running > 0 then ui.column { gap = 1, min_w = 0, table.unpack(Running.rows(running)) } else nil,
		caps("CHATS"),
		if #rows == 0
			then ui.text { "No chats yet. Start one with ⌘⇧E.", px = 8, pb = 8, color = C.text_muted, text_size = T.type.small.size }
		-- A few chats sit in a plain column: a scroll in a popup window takes its whole max height.
		elseif #rows <= 7
			then ui.column { gap = 1, min_w = 0, table.unpack(rows) }
			else ui.scroll { max_h = 340, w = MENU_W - 12, ui.column { gap = 1, min_w = 0, table.unpack(rows) } },
	}
end

local function titleButton(): any
	return B.pressable(Tip.add({
		press_scale = 1,
		h = 28,
		px = 6,
		gap = 8,
		min_w = 0,
		shrink = 1,
		rounded = T.radius.md,
		hover = { bg = C.raised },
		role = "button",
		label = "Chats",
		on_click = function()
			Header.menuOpen:set(not Header.menuOpen:peek())
		end,
		Orb { status = H.status, size = 12 },
		ui.text {
			function()
				local chat = H.chat:get()
				return if chat then chat.title else "New chat"
			end,
			shrink = 1,
			min_w = 0,
			truncate = true,
			weight = T.type.label.weight,
			text_size = 15,
		},
		ui.div { shrink = 0, color = C.text_muted, Icons.icon("chevron_right", 12) },
		ui.show(function()
			return H.pending_count:get() > 0
		end, function()
			return ui.text {
				function()
					return tostring(H.pending_count:get())
				end,
				shrink = 0,
				min_w = 20,
				h = 20,
				px = 6,
				rounded = T.radius.pill,
				bg = C.accent,
				color = C.on_accent,
				text_size = 11,
				weight = 700,
				align = "center",
				line_height = 20,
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
		pl = 10,
		pr = 9,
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
		B.icon { icon = "compose", tooltip = "New chat", keys = "⌘⇧E", size = 14, on_click = Header.newChat },
		B.icon { icon = "expand", tooltip = "Full screen", size = 14, on_click = function()
			H.act("agent_fullscreen")
		end },
		B.icon { icon = "close", tooltip = "Close panel", keys = "⌘E", size = 14, on_click = function()
			H.act("toggle_panel")
		end },
	}
end

return Header
