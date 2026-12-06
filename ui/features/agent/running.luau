--!strict
-- Chats that run right now (`kite.running`), under the header: one line with their orbs, how many run and how many
-- need you (`kite.pending_count`, approvals waiting in any chat); open, each one's orb, title and agent. Clicking one
-- switches to it; nothing stops.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Orb = require("../../kit/orb")
local H = require("../../host")
local Names = require("./names")

local C, M = T.color, T.motion
local Running = {}

local expanded = ui.persist("running_expanded", false)
Running.expanded = expanded

local function status(r: any): string
	return if r.pending_approval or r.question then "waiting" else r.status
end

local function row(r: any): any
	local a = H.agent(r.agent)
	return B.pressable {
		press_scale = 1,
		w_full = true,
		min_w = 0,
		h = 32,
		px = 8,
		gap = 9,
		rounded = T.radius.md,
		bg = function()
			local chat = H.chat:get()
			return if chat and chat.id == r.chat then C.selected else C.clear
		end,
		hover = { bg = C.raised },
		role = "button",
		label = r.title,
		on_click = function()
			H.act("open_chat", r.chat)
		end,
		Orb { status = status(r), size = 14 },
		ui.row { grow = 1, min_w = 0, ui.text { r.title, truncate = true, text_size = T.type.small.size + 0.5, weight = 500 } },
		if r.pending_approval or r.question
			then ui.text { "Needs you", shrink = 0, text_size = 11, weight = 600, color = C.warning }
			else ui.text {
				(if a then Names.name(a) else r.agent) .. (if r.origin then "  ·  via " .. r.origin else ""),
				shrink = 0,
				text_size = 11.5,
				color = C.text_faint,
			},
	}
end

-- The rows for a list of running chats (the title menu's "Running").
function Running.rows(list: { any }): { any }
	local out = {}
	for _, r in list do
		table.insert(out, row(r))
	end
	return out
end

function Running.view(): any
	local chevron = ui.ref()
	ui.effect(function()
		local o = expanded:get()
		if chevron:get() then
			anime.animate(chevron, { rotate = if o then 90 else 0, duration = M.base, ease = M.ease.out })
		end
	end)
	return ui.show(function()
		return #H.running:get() > 0
	end, function()
		return ui.column {
			shrink = 0,
			mx = 10,
			mb = 6,
			p = 3,
			rounded = T.radius.lg,
			bg = C.card,
			border = 1,
			border_color = C.line_subtle,
			B.pressable {
				press_scale = 1,
				h = 30,
				px = 8,
				gap = 8,
				rounded = T.radius.md,
				hover = { bg = C.raised },
				role = "button",
				label = "Running chats",
				expanded = expanded,
				on_click = function()
					expanded:set(not expanded:peek())
				end,
				ui.row {
					shrink = 0,
					pl = 5,
					ui.each(H.running, function(r: any)
						return ui.div { ml = -5, rounded = T.radius.pill, border = 2, border_color = C.card, Orb { status = status(r), size = 12 } }
					end, {
						key = function(r: any)
							return tostring(r.chat) .. status(r)
						end,
						direction = "row",
					}),
				},
				ui.text {
					function()
						return #H.running:get() .. " running"
					end,
					text_size = T.type.small.size,
					weight = 600,
					color = C.text_secondary,
				},
				ui.show(function()
					return H.pending_count:get() > 0
				end, function()
					return ui.text {
						function()
							local n = H.pending_count:get()
							return "·  " .. n .. (if n == 1 then " needs you" else " need you")
						end,
						text_size = T.type.small.size,
						weight = 600,
						color = C.warning,
					}
				end),
				ui.div { grow = 1 },
				ui.div { ref = chevron, color = C.text_faint, Icons.icon("chevron_right", 13) },
			},
			ui.show(expanded, function()
				return ui.each(H.running, row, {
					key = function(r: any)
						return tostring(r.chat) .. r.status .. tostring(r.pending_approval)
					end,
					gap = 1,
					enter = { opacity = { 0, 1 }, y = { -4, 0 }, duration = M.medium, ease = M.ease.enter },
					exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
				})
			end),
		}
	end)
end

-- The global badge: approvals waiting in any chat (on the chats button).
function Running.badge(): any
	return ui.show(function()
		return H.pending_count:get() > 0
	end, function()
		return ui.text {
			function()
				return tostring(H.pending_count:get())
			end,
			absolute = true,
			top = 1,
			right = 0,
			min_w = 15,
			h = 15,
			px = 4,
			rounded = T.radius.pill,
			bg = C.warning,
			color = C.on_ink,
			text_size = 10,
			weight = 700,
			align = "center",
			line_height = 15,
		}
	end)
end

return Running
