--!strict
-- Computer use while it happens: a red banner over the page card ("Agent is controlling Mail", Stop), and a live
-- card, red-lined — the app's window after the agent's last action, its step, Take over — in the Activity view and in the
-- open chat's panel. Stop and Take over end the chat's turn (`computer_stop`); Esc twice in any app does too.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Sh = require("../kit/shaders")
local H = require("../host")
local contract = require("../host/contract")
type Control = contract.ComputerControl

local C, M = T.color, T.motion
local Computer = {}

local function active(): { Control }
	return H.computer:get().active
end

-- "Mail", "Mail and Notes", "Mail, Notes and Finder".
local function apps(list: { Control }): string
	local names = {}
	for _, a in list do
		if not table.find(names, a.app) then
			table.insert(names, a.app)
		end
	end
	if #names <= 1 then
		return names[1] or ""
	end
	return table.concat(names, ", ", 1, #names - 1) .. " and " .. names[#names]
end

local function keycap(text: string): any
	return ui.text {
		text,
		px = 5,
		h = 18,
		rounded = T.radius.xs,
		border = 1,
		border_color = C.danger,
		color = C.danger,
		text_size = 11,
		line_height = 16,
	}
end

-- Above the page card while any agent controls an app.
function Computer.banner(): any
	return ui.presence(function()
		return if #active() > 0 then "on" else nil
	end, function()
		return ui.row {
			shrink = 0,
			mb = 8,
			h = 46,
			pl = 14,
			pr = 8,
			gap = 10,
			items = "center",
			rounded = T.radius.md,
			bg = C.danger_wash,
			border = 1,
			border_color = C.danger,
			role = "status",
			label = function()
				return "An agent is controlling " .. apps(active())
			end,
			ui.div { w = 8, h = 8, bg = C.danger, shrink = 0 },
			ui.text {
				function()
					local list = active()
					return (if #list > 1 then "Agents are controlling " else "Agent is controlling ") .. apps(list)
				end,
				weight = T.type.label.weight,
				color = C.danger,
				truncate = true,
			},
			ui.text {
				function()
					local list = active()
					return if #list == 1 then list[1].step else ""
				end,
				grow = 1,
				truncate = true,
				color = C.text_muted,
				text_size = 13,
			},
			ui.row { gap = 6, items = "center", shrink = 0, keycap("esc"), keycap("esc") },
			B.button { "Stop", tone = "danger", size = "sm", text_size = 13, on_click = function()
				H.act("computer_stop", {})
			end },
		}
	end, {
		enter = { opacity = { 0, 1 }, y = { -4, 0 }, duration = M.medium, ease = M.ease.enter },
		exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
	})
end

local function control(chat: number): Control?
	for _, a in active() do
		if a.chat == chat then
			return a
		end
	end
	return nil
end

-- The app's window after the last action; a stand-in until the first picture (or without Screen Recording).
local function picture(chat: number, h: number): any
	return ui.div {
		h = h,
		w_full = true,
		relative = true,
		rounded = T.radius.md,
		overflow = "hidden",
		bg = C.window,
		border = 1,
		border_color = C.line,
		ui.show(function()
			local a = control(chat)
			return a ~= nil and a.frame ~= nil
		end, function()
			return ui.image { src = function()
				local a = control(chat)
				return if a then a.frame or "" else ""
			end, w_full = true, h_full = true, fit = "contain" }
		end, function()
			return ui.div(Sh.fill({
				w_full = true,
				h_full = true,
				items = "center",
				justify = "center",
				direction = "column",
				gap = 6,
				color = C.text,
				Icons.icon("monitor", 20),
				ui.text { function()
					local a = control(chat)
					return if a then a.app else ""
				end, text_size = 13 },
				ui.text {
					if H.computer:peek().screen_recording then "Picture after the next step" else "No picture: Screen Recording is off",
					text_size = 12,
					color = C.text_muted,
				},
			}, Sh.recipe.skeleton, C.text, 0.18))
		end),
	}
end

local function takeOver(chat: number): any
	return B.button { "Take over", size = "sm", text_size = 13, icon = "hand", on_click = function()
		H.act("computer_stop", { chat = chat })
	end }
end

-- A card per controlled app, for the Activity view.
function Computer.card(chat: number): any
	local function it(): Control?
		return control(chat)
	end
	return ui.column {
		w = 318,
		p = 10,
		rounded = T.radius.lg,
		bg = C.elevated,
		border = 1,
		border_color = C.danger,
		shadow = T.shadow.raised,
		picture(chat, 170),
		ui.column {
			px = 4,
			pt = 12,
			pb = 4,
			gap = 8,
			ui.row {
				gap = 10,
				items = "center",
				ui.div { w = 8, h = 8, shrink = 0, bg = C.danger },
				ui.text { function()
					local a = it()
					return if a then "Controlling " .. a.app else ""
				end, grow = 1, truncate = true, weight = T.type.label.weight, text_size = T.type.label.size },
			},
			ui.row {
				gap = 8,
				h = 20,
				items = "center",
				ui.text { function()
					local a = it()
					return if a then a.title else ""
				end, shrink = 1, truncate = true, color = C.text_muted, text_size = 13 },
				ui.text { function()
					local a = it()
					return if a then a.step else ""
				end, grow = 1, truncate = true, color = C.text, weight = T.type.label.weight, text_size = 13 },
			},
			ui.row { gap = 6, pt = 4, takeOver(chat) },
		},
	}
end

-- The chats controlling an app (tracked): changes only as they come and go.
Computer.chats = ui.computed(function(): { number }
	local list = {}
	for _, a in active() do
		table.insert(list, a.chat)
	end
	return list
end)

-- In the agent panel, above the approval card: the open chat's controlled app, live.
function Computer.panel(): any
	return ui.presence(function()
		local chat = H.chat:get()
		return if chat and control(chat.id) then chat.id else nil
	end, function(chat: number)
		return ui.column {
			mx = 8,
			mb = 12,
			p = 10,
			gap = 10,
			rounded = T.radius.xl,
			bg = C.elevated,
			border = 1,
			border_color = C.danger,
			shadow = T.shadow.raised,
			picture(chat, 130),
			ui.row {
				px = 6,
				pb = 2,
				gap = 12,
				items = "center",
				ui.div { w = 8, h = 8, shrink = 0, bg = C.danger },
				ui.column {
					grow = 1,
					min_w = 0,
					ui.text { function()
						local a = control(chat)
						return if a then "Controlling " .. a.app else ""
					end, weight = T.type.label.weight, text_size = T.type.label.size, truncate = true },
					ui.text { function()
						local a = control(chat)
						return if a then a.step else ""
					end, color = C.text_muted, text_size = 13, truncate = true },
				},
				takeOver(chat),
			},
		}
	end, {
		enter = { opacity = { 0, 1 }, y = { 6, 0 }, duration = M.medium, ease = M.ease.enter },
		exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
	})
end

return Computer
