--!strict
-- A vertical resize handle on a box's edge (`side` "left", the default, or "right"): dragging away from the box
-- widens `value` (a state, in points), clamped to min..max. A hairline lights up on hover and while dragging; a
-- double click puts the default back. `on_start` runs as a drag begins, `on_end(width)` when it ends (and after
-- the double click).
local T = require("./tokens")

local C, M = T.color, T.motion

return ui.component(function(props: {
	value: any,
	min: number,
	max: number,
	-- A temporary layout cap is not a saved preference. Start drags at the visible edge.
	limit: (() -> number)?,
	displayed: (() -> number)?,
	default: number,
	side: string?,
	label: string?,
	on_start: (() -> ())?,
	on_end: ((width: number) -> ())?,
}): any
	local hot = ui.use_state(false)
	local dragging = ui.use_state(false)
	local from: { x: number, v: number }? = nil
	local right = props.side == "right"
	return ui.div {
		absolute = true,
		left = if right then nil else -4,
		right = if right then -4 else nil,
		top = 0,
		bottom = 0,
		w = 8,
		z = 2,
		cursor = "ew_resize",
		role = "slider",
		min = props.min,
		max = props.max,
		value = props.displayed or props.value,
		label = props.label or "Panel width",
		on_hover = function(inside: boolean)
			hot:set(inside)
		end,
		on_press = function(e: any)
			if props.on_start then
				props.on_start()
			end
			from = { x = e.x, v = if props.displayed then props.displayed() else props.value:peek() }
			dragging:set(true)
		end,
		on_pointer_move = function(e: any)
			if from then
				local dx = if right then e.x - from.x else from.x - e.x
				local limit = if props.limit then props.limit() else props.max
				local nextWidth = math.clamp(from.v + dx, props.min, limit)
				if nextWidth ~= limit or props.value:peek() < limit then
					props.value:set(nextWidth)
				end
			end
		end,
		on_release = function()
			if from and props.on_end then
				props.on_end(props.value:peek())
			end
			from = nil
			dragging:set(false)
		end,
		on_double_click = function()
			props.value:set(props.default)
			if props.on_end then
				props.on_end(props.default)
			end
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
