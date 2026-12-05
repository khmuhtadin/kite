--!strict
-- Buttons. A press squishes to `T.motion.press_scale` (0.94) and the release springs back (520/30); hover fills fade
-- in Rust (`hover` styles), so no script runs while the pointer moves.
--   B.pressable(props)   any node props plus on_click; the squish and the arrow cursor
--   B.icon(props)        an icon button: { icon = "back", on_click, disabled?, tooltip? }
local T = require("./tokens")
local Icons = require("./icons")

local C, S = T.color, T.size
local B = {}

function B.pressable(props: { [string]: any }): any
	local ref = props.ref or ui.ref()
	local scale = props.press_scale or T.motion.press_scale
	local node: { [any]: any } = { ref = ref, focusable = false, cursor = "pointer", direction = "row", items = "center" }
	for k, v in props do
		if k ~= "press_scale" then
			node[k] = v
		end
	end
	node.ref = ref
	node.on_press = function()
		if scale < 1 then
			anime.animate(ref, { scale = scale, duration = T.motion.press, ease = T.motion.ease.out })
		end
	end
	node.on_release = function()
		if scale < 1 then
			anime.animate(ref, { scale = 1, ease = T.spring() })
		end
	end
	return ui.row(node)
end

function B.icon(props: { icon: string, on_click: () -> (), disabled: any?, tooltip: string? }): any
	local disabled = props.disabled
	return B.pressable {
		w = S.icon_button,
		h = S.icon_button,
		justify = "center",
		rounded = T.radius.sm,
		color = C.text_secondary,
		hover = { bg = C.raised, color = C.text },
		active = { bg = C.selected },
		tooltip = props.tooltip,
		opacity = if disabled then ui.tween(ui.computed(function()
			return if type(disabled) == "function" then disabled() else disabled
		end), { from = 1, to = 0.35, duration = T.motion.fast }) else nil,
		on_click = function()
			if type(disabled) == "function" and disabled() then
				return
			end
			props.on_click()
		end,
		Icons.icon(props.icon),
	}
end

return B
