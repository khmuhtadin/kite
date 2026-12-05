--!strict
-- A segmented control: options in an inset track, the chosen one raised.
--   Segmented { value = function() return current end, options = { { "auto", "Auto" }, … }, on_pick = fn(value), tone = "danger"? }
local T = require("./tokens")
local B = require("./button")

local C, M = T.color, T.motion

return function(props: { value: () -> any, options: { { any } }, on_pick: (any) -> (), label: string?, size: string? }): any
	local small = props.size == "sm"
	local items: { [any]: any } = {
		h = if small then 28 else 32,
		p = 2,
		gap = 2,
		shrink = 0,
		items = "center",
		rounded = T.radius.md,
		bg = C.inset,
		border = 1,
		border_color = C.line_subtle,
		role = "radiogroup",
		label = props.label,
	}
	for _, o in props.options do
		local on = ui.computed(function()
			return props.value() == o[1]
		end)
		table.insert(items, B.pressable {
			press_scale = 1,
			h_full = true,
			px = if small then 9 else 12,
			justify = "center",
			rounded = T.radius.sm,
			role = "radio",
			checked = on,
			label = o[2],
			text_size = T.type.small.size,
			weight = 500,
			bg = ui.tween(on, { from = C.clear, to = C.selected, duration = M.fast }),
			color = ui.tween(on, { from = C.text_muted, to = C.text, duration = M.fast }),
			hover = { color = C.text },
			on_click = function()
				props.on_pick(o[1])
			end,
			ui.text { o[2] },
		})
	end
	return ui.row(items)
end
