--!strict
-- Buttons. A press squishes to `T.motion.press_scale` (0.94) and the release springs back (520/30); hover fills fade
-- in Rust (`hover` styles), so no script runs while the pointer moves.
--   B.pressable(props)   any node props plus on_click; the squish and the arrow cursor
--   B.icon(props)        an icon button: { icon = "back", on_click, disabled?, tooltip?, keys? }
--   B.button(props)      a text button: { "Save", tone = "primary" | "secondary" | "ghost" | "danger", size = "sm"?, icon?, on_click }
local T = require("./tokens")
local Icons = require("./icons")
local Tip = require("./tooltip")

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

function B.icon(props: { icon: string, on_click: () -> (), disabled: any?, tooltip: string?, keys: string?, size: number? }): any
	local disabled = props.disabled
	return B.pressable(Tip.add({
		w = S.icon_button,
		h = S.icon_button,
		justify = "center",
		rounded = T.radius.sm,
		color = C.text_secondary,
		hover = { bg = C.raised, color = C.text },
		active = { bg = C.selected },
		opacity = if disabled then ui.tween(ui.computed(function()
			return if type(disabled) == "function" then disabled() else disabled
		end), { from = 1, to = 0.35, duration = T.motion.fast }) else nil,
		on_click = function()
			if type(disabled) == "function" and disabled() then
				return
			end
			props.on_click()
		end,
		Icons.icon(props.icon, props.size),
	}, props.tooltip, props.keys))
end

local TONES = {
	primary = { bg = C.ink, color = C.on_ink, hover = { bg = C.text_secondary } },
	secondary = { bg = C.raised, color = C.text, hover = { bg = C.selected } },
	ghost = { bg = C.clear, color = C.text_secondary, hover = { bg = C.raised, color = C.text } },
	danger = { bg = C.danger_wash, color = C.danger, hover = { bg = C.danger_line } },
}

function B.button(props: { [any]: any }): any
	local tone = TONES[props.tone or "secondary"]
	local small = props.size == "sm"
	local node: { [any]: any } = {
		h = if small then S.button_sm else S.button,
		px = if small then 10 else 12,
		gap = 6,
		justify = "center",
		rounded = T.radius.md,
		bg = tone.bg,
		color = tone.color,
		hover = tone.hover,
		text_size = if small then T.type.small.size else T.type.label.size,
		weight = T.type.label.weight,
		role = "button",
		focusable = true,
		focus = { outline = 2, outline_color = C.accent, outline_offset = 1 },
	}
	for k, v in props do
		if k ~= "tone" and k ~= "size" and k ~= "icon" and type(k) == "string" then
			node[k] = v
		end
	end
	if props.icon then
		table.insert(node, Icons.icon(props.icon, 14))
	end
	for _, child in ipairs(props) do
		table.insert(node, if type(child) == "string" then ui.text { child } else child)
	end
	local pressed = B.pressable(node)
	return pressed
end

return B
