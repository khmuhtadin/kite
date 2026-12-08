--!strict
-- A switch: { on = state-or-function, on_change = fn(bool), label, tone = "danger"? }. On is the magenta track with its
-- glow (red for a danger switch), off a grey track with a dimmed knob (in the light theme a darker track with a white
-- knob); the knob springs across.
local T = require("./tokens")

local C, S, M = T.color, T.size, T.motion

local PAD = 3

return function(props: { on: any, on_change: (boolean) -> (), label: string, tone: string? }): any
	local function on(): boolean
		local v = props.on
		return if type(v) == "function" then v() else v:get()
	end
	local knob = ui.ref()
	local value = ui.computed(on)
	local travel = S.switch_w - S.switch_h
	ui.effect(function()
		local x = if value:get() then travel else 0
		if knob:get() then
			if M.reduced then
				anime.utils.set(knob, { x = x })
			else
				anime.animate(knob, { x = x, ease = T.spring() })
			end
		end
	end)
	local danger = props.tone == "danger"
	return ui.div {
		role = "switch",
		label = props.label,
		checked = value,
		focusable = true,
		w = S.switch_w,
		h = S.switch_h,
		shrink = 0,
		rounded = S.switch_h / 2,
		p = PAD,
		bg = function() return if value:get() then (if danger then C.danger else C.accent) elseif T.dark then C.selected else C.line_strong end,
		shadow = function()
			return if value:get() and not danger then T.shadow.button else nil
		end,
		focus = { outline = 2, outline_color = C.accent, outline_offset = 1 },
		on_click = function()
			props.on_change(not value:peek())
		end,
		ui.div {
			ref = knob,
			w = S.switch_h - PAD * 2,
			h = S.switch_h - PAD * 2,
			rounded = T.radius.pill,
			bg = function() return if value:get() or not T.dark then C.on_accent else C.text_muted end,
			on_mount = function(el: any)
				anime.utils.set(el, { x = if value:peek() then travel else 0 })
			end,
		},
	}
end
