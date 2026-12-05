--!strict
-- The panel's header, level with the traffic lights: the status orb, the agent picker (which agents are installed and
-- signed in), the project picker, and the chats list (new chat is there and ⌘⇧E; a gold count of approvals waiting
-- anywhere), settings and close.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Orb = require("../../kit/orb")
local Menu = require("../../kit/menu")
local Popover = require("../../kit/popover")
local Tip = require("../../kit/tooltip")
local H = require("../../host")
local Names = require("./names")
local Projects = require("./projects")
local Running = require("./running")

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
			pr = 6,
			gap = 7,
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
				shrink = 0,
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
						ui.text { subtitle(c, a), color = C.text_muted, text_size = T.type.small.size, truncate = true },
					},
					if runningStatus(c.id)
						then Orb { status = runningStatus(c.id) :: string, size = 14 }
						else ui.text { ago(c.updated), color = C.text_faint, text_size = T.type.small.size, font = T.font.mono },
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
		window_drag = true,
		items = "center",
		pl = 10,
		pr = 8,
		gap = 2,
		agentPicker(),
		ui.div { w = 1, h = 16, mx = 4, bg = C.line_subtle, shrink = 0 },
		Projects.picker(),
		ui.div { grow = 1, min_w = 4 },
		ui.div { relative = true, chatsList(), Running.badge() },
		B.icon { icon = "gear", tooltip = "Settings", keys = "⌘,", on_click = function()
			Header.openSettings()
		end },
		B.icon { icon = "panel", tooltip = "Close panel", keys = "⌘E", on_click = function()
			H.act("toggle_panel")
		end },
	}
end

return Header
