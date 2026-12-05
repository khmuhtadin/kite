--!strict
-- A vertical resize handle on a box's left edge: dragging left widens `value` (a state, in points), clamped to
-- min..max. A hairline lights up on hover and while dragging; a double click puts the default back.
local T = require("./tokens")

local C, M = T.color, T.motion

return ui.component(function(props: { value: any, min: number, max: number, default: number }): any
	local hot = ui.use_state(false)
	local dragging = ui.use_state(false)
	local from: { x: number, v: number }? = nil
	return ui.div {
		absolute = true,
		left = -4,
		top = 0,
		bottom = 0,
		w = 8,
		z = 2,
		cursor = "ew_resize",
		role = "slider",
		min = props.min,
		max = props.max,
		value = props.value,
		label = "Panel width",
		on_hover = function(inside: boolean)
			hot:set(inside)
		end,
		on_press = function(e: any)
			from = { x = e.x, v = props.value:peek() }
			dragging:set(true)
		end,
		on_pointer_move = function(e: any)
			if from then
				props.value:set(math.clamp(from.v + (from.x - e.x), props.min, props.max))
			end
		end,
		on_release = function()
			from = nil
			dragging:set(false)
		end,
		on_double_click = function()
			props.value:set(props.default)
		end,
		ui.div {
			absolute = true,
			left = 3,
			top = 0,
			bottom = 0,
			w = 2,
			rounded = 1,
			bg = C.accent,
			opacity = ui.tween(ui.computed(function()
				return hot:get() or dragging:get()
			end), { from = 0, to = 0.7, duration = M.base, ease = M.ease.out }),
		},
	}
end)
