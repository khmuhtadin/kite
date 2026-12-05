--!strict
-- The panel's header, level with the traffic lights: the status orb, the agent picker (which agents are installed and
-- signed in), the red Full Access pill while that mode is on, and the chats list, new chat, settings and close.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Orb = require("../../kit/orb")
local Menu = require("../../kit/menu")
local Popover = require("../../kit/popover")
local Tip = require("../../kit/tooltip")
local H = require("../../host")
local Names = require("./names")

local C, S, M = T.color, T.size, T.motion
local Header = {}

-- Set by the panel: opens the settings dialog (at a page, when given).
Header.openSettings = function(_page: string?) end

local function currentAgent(): string?
	local chat = H.chat:get()
	return if chat then chat.agent else nil
end

-- One agent in the picker: its chip (with the sign-in dot), name and short version; a check on the open chat's.
local function agentItem(a: any): any
	local signedIn = a.signed_in ~= false
	return Menu.item {
		label = Names.name(a),
		lead = Names.chip(a, 24),
		detail = if signedIn then Names.version(a) else "Sign in",
		checked = a.id == currentAgent(),
		disabled = not signedIn,
		on_click = function()
			local chat = H.chat:peek()
			H.act("new_chat", { agent = a.id, cwd = if chat then chat.cwd else nil })
		end,
	}
end

-- No agent found: what to install, and the way to a provider.
local function noAgents(): any
	return ui.column {
		px = 12,
		pt = 12,
		pb = 10,
		gap = 6,
		ui.text { "No agents on this Mac yet", weight = 600 },
		ui.text {
			"Install Claude Code, Codex or an ACP agent such as OpenCode, or add an OpenAI-compatible provider.",
			wrap = true,
			color = C.text_muted,
			text_size = T.type.small.size,
			line_height = 18,
		},
	}
end

local function agentPicker(): any
	local open = ui.state("agent_picker_open", false)
	return Menu.menu {
		open = open,
		label = "Agent",
		w = 300,
		anchor = B.pressable(Tip.add({
			h = 30,
			pl = 4,
			pr = 7,
			gap = 8,
			rounded = T.radius.md,
			hover = { bg = C.raised },
			role = "button",
			on_click = function()
				open:set(not open:peek())
			end,
			Orb { status = H.status, size = 20 },
			ui.text {
				function()
					local a = H.agent(currentAgent())
					return if a then Names.name(a) else "Choose an agent"
				end,
				weight = T.type.title.weight,
				text_size = T.type.label.size,
				truncate = true,
			},
			ui.div { color = C.text_muted, Icons.icon("chevron_down", 14) },
		}, "Switch agent (starts a new chat)")),
		build = function()
			local list = H.agents:peek()
			local items = { Menu.header("AGENTS") }
			if #list == 0 then
				table.insert(items, noAgents())
			end
			for _, a in list do
				table.insert(items, agentItem(a))
			end
			table.insert(items, Menu.separator())
			table.insert(items, Menu.item { label = "Agents and providers…", icon = "gear", shortcut = "⌘,", on_click = function()
				Header.openSettings()
			end })
			return ui.column(items)
		end,
	}
end

-- Full Access is on: every agent action runs unasked. Red, and it stays while the mode does.
local function fullAccessPill(): any
	return ui.show(function()
		return H.permission_mode:get() == "full"
	end, function()
		return B.pressable(Tip.add({
			press_scale = 1,
			h = 24,
			pl = 7,
			pr = 9,
			gap = 5,
			rounded = T.radius.pill,
			bg = C.danger_wash,
			border = 1,
			border_color = C.danger_line,
			color = C.danger_text,
			text_size = T.type.small.size,
			weight = 600,
			role = "button",
			on_click = function()
				Header.openSettings("permissions")
			end,
			Icons.icon("bolt", 12),
			ui.text { "Full Access" },
		}, "Agents act without asking. Turn off in Settings › Permissions"))
	end)
end

-- The open chat's model: the agent's default or one it lists (`models`). Hidden for agents that list none.
local function modelPicker(): any
	local open = ui.state("model_picker_open", false)
	local function models(): { string }
		local a = H.agent(currentAgent())
		return if a and a.models then a.models else {}
	end
	return ui.show(function()
		return #models() > 0
	end, function()
		return Menu.menu {
			open = open,
			label = "Model",
			w = 240,
			anchor = B.pressable(Tip.add({
				h = 26,
				pl = 8,
				pr = 5,
				gap = 3,
				rounded = T.radius.sm,
				color = C.text_muted,
				hover = { bg = C.raised, color = C.text_secondary },
				role = "button",
				on_click = function()
					open:set(not open:peek())
				end,
				ui.text {
					function()
						local chat = H.chat:get()
						return if chat and chat.model then chat.model else "Default"
					end,
					text_size = T.type.small.size,
					truncate = true,
					max_w = 120,
				},
				Icons.icon("chevron_down", 12),
			}, "Model for this chat")),
			build = function()
				local chat = H.chat:peek()
				local current = if chat then chat.model else nil
				local items = { Menu.header("MODEL") }
				table.insert(items, Menu.item {
					label = "Default",
					checked = current == nil,
					on_click = function()
						H.act("set_model", nil)
					end,
				})
				for _, m in models() do
					table.insert(items, Menu.item {
						label = m,
						checked = current == m,
						on_click = function()
							H.act("set_model", m)
						end,
					})
				end
				return ui.column(items)
			end,
		}
	end)
end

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

local function chatsList(): any
	local open = ui.state("chats_open", false)
	return Popover {
		open = open,
		label = "Chats",
		w = 340,
		placement = { side = "bottom", align = "end", offset = 6 },
		anchor = B.icon { icon = "history", tooltip = "Chats", on_click = function()
			open:set(not open:peek())
		end },
		build = function()
			local rows = {}
			for _, c in H.chats:peek() do
				local a = H.agent(c.agent)
				table.insert(rows, B.pressable {
					press_scale = 1,
					min_w = 0,
					h = 52,
					px = 10,
					gap = 11,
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
					on_click = function()
						open:set(false)
						H.act("open_chat", c.id)
					end,
					Names.chip(a or { id = c.agent, name = c.agent, kind = "acp", models = {} }, 26),
					ui.column {
						grow = 1,
						min_w = 0,
						gap = 3,
						ui.text { c.title, truncate = true, weight = 500 },
						ui.text { Names.name(a or { id = c.agent, name = c.agent, kind = "acp", models = {} }), color = C.text_muted, text_size = T.type.small.size },
					},
					ui.text { ago(c.updated), color = C.text_faint, text_size = T.type.small.size, font = T.font.mono },
				})
			end
			return ui.column {
				gap = 2,
				min_w = 0,
				ui.row {
					pl = 10,
					pr = 4,
					pt = 6,
					pb = 8,
					items = "center",
					ui.text { "Chats", grow = 1, font = T.font.display, text_size = T.type.title.size + 2, weight = 500 },
					B.button { "New chat", tone = "ghost", size = "sm", icon = "compose", on_click = function()
						open:set(false)
						Header.newChat()
					end },
				},
				if #rows == 0
					then ui.text { "No chats yet. Start one with ⌘⇧E.", px = 10, pb = 10, color = C.text_muted, text_size = T.type.small.size }
					else ui.scroll { max_h = 380, w = 326, ui.column { gap = 2, min_w = 0, table.unpack(rows) } },
			}
		end,
	}
end

function Header.newChat()
	local chat = H.chat:peek()
	local agent = if chat then chat.agent else nil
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
		window_drag = true,
		items = "center",
		pl = 10,
		pr = 8,
		gap = 4,
		agentPicker(),
		modelPicker(),
		ui.div { grow = 1 },
		fullAccessPill(),
		ui.div { w = 4 },
		chatsList(),
		B.icon { icon = "compose", tooltip = "New chat", keys = "⌘⇧E", on_click = Header.newChat },
		B.icon { icon = "gear", tooltip = "Settings", keys = "⌘,", on_click = function()
			Header.openSettings()
		end },
		B.icon { icon = "panel", tooltip = "Close panel", keys = "⌘E", on_click = function()
			H.act("toggle_panel")
		end },
	}
end

return Header
