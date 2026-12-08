--!strict
-- A segmented control: options in an ink-raised well, the chosen one on a raised grey segment in white (all semibold).
--   Segmented { value = function() return current end, options = { { "auto", "Auto" }, … }, on_pick = fn(value), size = "sm"? }
local T = require("./tokens")
local B = require("./button")

local C = T.color

return function(props: { value: () -> any, options: { { any } }, on_pick: (any) -> (), label: string?, size: string? }): any
	local small = props.size == "sm"
	local items: { [any]: any } = {
		h = if small then 32 else 36,
		p = 3,
		gap = 2,
		shrink = 0,
		items = "center",
		rounded = T.radius.md,
		bg = C.elevated,
		border = 1,
		border_color = C.line,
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
			px = if small then 10 else 12,
			justify = "center",
			rounded = T.radius.md - 2,
			role = "radio",
			checked = on,
			label = o[2],
			text_size = 13,
			weight = 600,
			bg = function() return if on:get() then C.selected else C.clear end,
			shadow = function()
				return if on:get() then T.shadow.row else nil
			end,
			color = function() return if on:get() then C.text else C.text_muted end,
			hover = { color = C.text },
			on_click = function()
				props.on_pick(o[1])
			end,
			ui.text { o[2] },
		})
	end
	return ui.row(items)
end
