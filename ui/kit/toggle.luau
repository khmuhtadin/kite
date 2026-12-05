--!strict
-- A switch: { on = state-or-function, on_change = fn(bool), label, tone = "danger"? }. On is kite orange (red for a
-- danger switch); the knob springs across.
local T = require("./tokens")

local C, S, M = T.color, T.size, T.motion

return function(props: { on: any, on_change: (boolean) -> (), label: string, tone: string? }): any
	local function on(): boolean
		local v = props.on
		return if type(v) == "function" then v() else v:get()
	end
	local knob = ui.ref()
	local value = ui.computed(on)
	ui.effect(function()
		local x = if value:get() then S.switch_w - S.switch_h else 0
		if knob:get() then
			anime.animate(knob, { x = x, ease = T.spring() })
		end
	end)
	return ui.div {
		role = "switch",
		label = props.label,
		checked = value,
		focusable = true,
		w = S.switch_w,
		h = S.switch_h,
		shrink = 0,
		rounded = T.radius.pill,
		p = 2.5,
		bg = ui.tween(value, { from = C.line, to = if props.tone == "danger" then C.danger else C.accent, duration = M.base, ease = M.ease.out }),
		focus = { outline = 2, outline_color = C.accent, outline_offset = 1 },
		on_click = function()
			props.on_change(not value:peek())
		end,
		ui.div {
			ref = knob,
			w = S.switch_h - 5,
			h = S.switch_h - 5,
			rounded = T.radius.pill,
			bg = C.text,
			shadow = { { y = 1, blur = 2, color = "#00000059" } },
			on_mount = function(el: any)
				anime.utils.set(el, { x = if value:peek() then S.switch_w - S.switch_h else 0 })
			end,
		},
	}
end
