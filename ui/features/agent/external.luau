--!strict
-- "Use Kite with Claude Code / Codex": one click puts Kite's MCP bridge and browser skill in their own config
-- (`connect_external`). Shown in a new chat while an installed one isn't connected; dismissible for good.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local H = require("../../host")

local C, M = T.color, T.motion
local External = {}

local dismissed = ui.persist("external_banner_dismissed", false)
local AGENTS = { { id = "claude-code", name = "Claude Code" }, { id = "codex", name = "Codex" } }

-- The installed agents not connected yet.
local function missing(): { { id: string, name: string } }
	local list = {}
	local ext = H.external:get()
	for _, a in AGENTS do
		if H.agent(a.id) and not ext[a.id] then
			table.insert(list, a)
		end
	end
	return list
end

function External.view(): any
	return ui.presence(function()
		if dismissed:get() then
			return nil
		end
		local list = missing()
		local key = ""
		for _, a in list do
			key ..= a.id
		end
		return if key ~= "" then key else nil
	end, function()
		local buttons = {}
		local names = {}
		for _, a in missing() do
			table.insert(names, a.name)
			table.insert(buttons, B.button { a.name, size = "sm", icon = "link", on_click = function()
				H.act("connect_external", { agent = a.id })
			end })
		end
		return ui.column {
			w_full = true,
			max_w = 340,
			p = 14,
			gap = 10,
			rounded = T.radius.lg,
			bg = C.card,
			border = 1,
			border_color = C.line_subtle,
			relative = true,
			ui.row {
				gap = 10,
				items = "start",
				pr = 22,
				ui.div {
					w = 30,
					h = 30,
					shrink = 0,
					rounded = T.radius.md,
					bg = C.accent_wash,
					color = C.accent,
					items = "center",
					justify = "center",
					Icons.icon("kite", 16),
				},
				ui.column {
					grow = 1,
					min_w = 0,
					gap = 3,
					ui.text { "Use Kite with " .. table.concat(names, " and "), weight = 600, text_size = T.type.label.size, wrap = true },
					ui.text {
						"Let them drive these tabs from your terminal. They still ask you here.",
						color = C.text_muted,
						text_size = T.type.small.size,
						wrap = true,
						line_height = 18,
					},
				},
			},
			ui.row { gap = 6, pl = 40, items = "center", ui.text { "Connect", text_size = T.type.small.size, color = C.text_muted, mr = 2 }, table.unpack(buttons) },
			ui.div {
				absolute = true,
				top = 6,
				right = 6,
				B.icon { icon = "close", size = 13, tooltip = "Don't show again", on_click = function()
					dismissed:set(true)
				end },
			},
		}
	end, {
		w_full = true,
		items = "center",
		enter = { opacity = { 0, 1 }, y = { 6, 0 }, duration = M.medium, ease = M.ease.enter },
		exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
	})
end

return External
