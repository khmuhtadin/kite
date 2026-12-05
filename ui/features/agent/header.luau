--!strict
-- The panel's header, level with the traffic lights: the status orb, the agent picker (which agents are installed and
-- signed in), and the chats list, new chat, settings and close.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Orb = require("../../kit/orb")
local Menu = require("../../kit/menu")
local Popover = require("../../kit/popover")
local Tip = require("../../kit/tooltip")
local H = require("../../host")

local C, S, M = T.color, T.size, T.motion
local Header = {}

-- Set by the panel: opens the settings dialog.
Header.openSettings = function() end

local function currentAgent(): string?
	local chat = H.chat:get()
	return if chat then chat.agent else nil
end

local function dot(on: boolean?): any
	return ui.div { w = 7, h = 7, rounded = T.radius.pill, bg = if on then C.done else C.text_faint }
end

local function agentPicker(): any
	local open = ui.state("agent_picker_open", false)
	return Menu.menu {
		open = open,
		label = "Agent",
		w = 260,
		anchor = B.pressable(Tip.add({
			h = 28,
			pl = 8,
			pr = 6,
			gap = 6,
			rounded = T.radius.md,
			hover = { bg = C.raised },
			role = "button",
			on_click = function()
				open:set(not open:peek())
			end,
			ui.text {
				function()
					local a = H.agent(currentAgent())
					return if a then a.name else "Choose an agent"
				end,
				weight = T.type.label.weight,
				text_size = T.type.label.size,
				truncate = true,
			},
			ui.div { color = C.text_muted, Icons.icon("chevron_down", 13) },
		}, "Switch agent (starts a new chat)")),
		build = function()
			local items = { Menu.header("AGENTS") }
			for _, a in H.agents:peek() do
				local signedIn = a.signed_in ~= false
				table.insert(items, Menu.item {
					label = a.name,
					lead = dot(signedIn),
					detail = if signedIn then a.version else "signed out",
					checked = a.id == currentAgent(),
					disabled = not signedIn,
					on_click = function()
						local chat = H.chat:peek()
						H.act("new_chat", { agent = a.id, cwd = if chat then chat.cwd else nil })
					end,
				})
			end
			table.insert(items, Menu.separator())
			table.insert(items, Menu.item { label = "Agents and providers…", icon = "gear", on_click = function()
				Header.openSettings()
			end })
			return ui.column(items)
		end,
	}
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
			w = 220,
			anchor = B.pressable(Tip.add({
				h = 24,
				pl = 7,
				pr = 4,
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
					font = T.font.mono,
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
		w = 320,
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
					h = 44,
					px = 10,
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
					on_click = function()
						open:set(false)
						H.act("open_chat", c.id)
					end,
					ui.column {
						grow = 1,
						min_w = 0,
						gap = 2,
						ui.text { c.title, truncate = true },
						ui.text { if a then a.name else c.agent, color = C.text_muted, text_size = T.type.small.size },
					},
					ui.text { ago(c.updated), color = C.text_muted, text_size = T.type.small.size },
				})
			end
			return ui.column {
				gap = 2,
				min_w = 0,
				ui.row {
					px = 10,
					pt = 4,
					pb = 6,
					items = "center",
					ui.text { "Chats", grow = 1, weight = 600 },
					B.button { "New chat", tone = "ghost", size = "sm", icon = "compose", on_click = function()
						open:set(false)
						Header.newChat()
					end },
				},
				ui.scroll { max_h = 360, w = 306, ui.column { gap = 2, min_w = 0, table.unpack(rows) } },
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
		pl = 12,
		pr = 8,
		gap = 4,
		Orb { status = H.status, size = 16 },
		ui.div { w = 2 },
		agentPicker(),
		modelPicker(),
		ui.div { grow = 1 },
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
