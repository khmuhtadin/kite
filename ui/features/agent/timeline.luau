--!strict
-- The open chat's timeline (`kite.timeline`), under the header once the title menu opened it: one line with how
-- many steps it took (a click folds it away); the
-- tool calls with their time, newest first, and for browser steps a small picture of the page after the step
-- (resting on it shows it larger).
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Sh = require("../../kit/shaders")
local H = require("../../host")

local C, M = T.color, T.motion
local Timeline = {}

local expanded = ui.persist("timeline_expanded", false)
Timeline.expanded = expanded

-- Newest first.
local steps = ui.computed(function(): { any }
	local list = {}
	for _, s in H.timeline:get() do
		table.insert(list, 1, s)
	end
	return list
end)

-- "mcp__kite__click" → "click".
local function tool(name: string): string
	return string.match(name, "^mcp__.-__(.+)$") or name
end

-- A step's picture at `w` x `h`; the mock has none to show: a stand-in.
local function shot(s: any, w: number, h: number, radius: number): any
	local props: { [any]: any } = { w = w, h = h, shrink = 0, rounded = radius, overflow = "hidden", bg = C.page, border = 1, border_color = C.line_subtle }
	if H.live then
		table.insert(props, ui.image { src = s.shot, w_full = true, h_full = true, fit = "cover" })
		return ui.div(props)
	end
	return ui.div(Sh.fill(props, Sh.recipe.skeleton, C.text, 0.22))
end

local function large(s: any): any
	local ref = ui.ref()
	return ui.div {
		ref = ref,
		p = 5,
		rounded = T.radius.lg,
		bg = C.elevated,
		border = 1,
		border_color = C.line,
		shadow = T.shadow.raised,
		on_mount = function()
			if not M.reduced then
				anime.animate(ref, { opacity = { 0, 1 }, x = { 4, 0 }, duration = M.overlay_enter, ease = M.ease.out })
			end
		end,
		shot(s, 320, 200, T.radius.md),
	}
end

local function row(s: any): any
	return ui.row {
		h = 34,
		px = 8,
		gap = 9,
		items = "center",
		rounded = T.radius.md,
		hover = { bg = C.raised },
		ui.text { os.date("%H:%M:%S", s.at) :: string, shrink = 0, color = C.text_faint, font = T.font.mono, text_size = 11.5 },
		ui.text { tool(s.tool), shrink = 0, weight = 500, text_size = T.type.small.size, color = C.text_secondary },
		ui.text {
			if s.summary == s.tool or s.summary == tool(s.tool) then "" else s.summary,
			grow = 1,
			truncate = true,
			color = C.text_muted,
			font = T.font.mono,
			text_size = 11.5,
		},
		if s.shot
			then ui.div {
				shrink = 0,
				tooltip = large(s),
				tooltip_delay = 250,
				tooltip_placement = { side = "left", align = "center", offset = 12 },
				shot(s, 42, 26, T.radius.xs),
			}
			else nil,
	}
end

function Timeline.view(): any
	local chevron = ui.ref()
	ui.effect(function()
		local o = expanded:get()
		if chevron:get() then
			anime.animate(chevron, { rotate = if o then 90 else 0, duration = M.base, ease = M.ease.out })
		end
	end)
	-- Opened from the title menu; the bar folds it away again.
	return ui.show(function()
		return expanded:get() and #H.timeline:get() > 0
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
				label = "Timeline",
				expanded = expanded,
				on_click = function()
					expanded:set(not expanded:peek())
				end,
				ui.div { color = C.text_muted, Icons.icon("clock", 14) },
				ui.text { "Timeline", text_size = T.type.small.size, weight = 600, color = C.text_secondary },
				ui.text {
					function()
						local n = #H.timeline:get()
						return n .. (if n == 1 then " step" else " steps")
					end,
					text_size = T.type.small.size,
					color = C.text_faint,
				},
				ui.div { grow = 1 },
				ui.div { ref = chevron, color = C.text_faint, Icons.icon("chevron_right", 13) },
			},
			ui.show(expanded, function()
				return ui.scroll {
					max_h = 232,
					ui.each(steps, row, {
						key = function(s: any)
							return tostring(s.id) .. tostring(s.shot ~= nil)
						end,
						gap = 1,
						enter = { opacity = { 0, 1 }, y = { -4, 0 }, duration = M.medium, ease = M.ease.enter },
					}),
				}
			end),
		}
	end)
end

return Timeline
