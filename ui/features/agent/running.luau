--!strict
-- Chats that run right now (`kite.running`), under the header: one line with their status marks, how many run and how many
-- need you (`kite.pending_count`, approvals waiting in any chat); open, each one's provider logo, title, agent and status square. Clicking one
-- switches to it; nothing stops.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Logos = require("../../kit/logos")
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
		px = 10,
		gap = 10,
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
		Logos.mark(r.agent, 14),
		ui.row { grow = 1, min_w = 0, ui.text { r.title, truncate = true, text_size = 13, weight = T.type.label.weight } },
		if r.pending_approval or r.question
			then ui.text { "Needs you", shrink = 0, text_size = 12, weight = T.type.label.weight, color = C.accent_text }
			else ui.text {
				(if a then Names.name(a) else r.agent) .. (if r.origin then "  ·  via " .. r.origin else ""),
				shrink = 0,
				text_size = 12,
				color = C.text_muted,
			},
		-- "Needs you" says it already.
		if r.pending_approval or r.question then nil else ui.div { w = 8, h = 8, shrink = 0, bg = if status(r) == "waiting" then C.waiting else C.working },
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
			mx = 8,
			mb = 8,
			p = 4,
			rounded = T.radius.lg,
			bg = C.elevated,
			border = 1,
			border_color = C.line,
			B.pressable {
				press_scale = 1,
				h = 32,
				px = 10,
				gap = 8,
				rounded = T.radius.md,
				hover = { bg = C.raised },
				role = "button",
				label = "Running chats",
				expanded = expanded,
				on_click = function()
					expanded:set(not expanded:peek())
				end,
				ui.each(H.running, function(r: any)
					return Orb { status = status(r), size = 12 }
				end, {
					key = function(r: any)
						return tostring(r.chat) .. status(r)
					end,
					direction = "row",
					gap = 4,
					shrink = 0,
				}),
				ui.text {
					function()
						return #H.running:get() .. " running"
					end,
					text_size = 13,
					weight = T.type.label.weight,
					color = C.text,
				},
				ui.show(function()
					return H.pending_count:get() > 0
				end, function()
					return ui.text {
						function()
							local n = H.pending_count:get()
							return "·  " .. n .. (if n == 1 then " needs you" else " need you")
						end,
						text_size = 13,
						weight = T.type.label.weight,
						color = C.accent_text,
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
			bg = C.accent,
			color = C.on_accent,
			text_size = 10,
			weight = 700,
			align = "center",
			line_height = 15,
		}
	end)
end

return Running
