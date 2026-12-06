--!strict
-- Buttons. A press settles to `T.motion.press_scale` (0.97) and the release springs back (420/32); hover fills fade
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
	-- The squish wraps the caller's own on_press / on_release. A node with on_press and on_release keeps the pointer
	-- from its press: a window_drag strip (title bars) can't take the click for a window move. A draggable node
	-- (on_drag) without a squish leaves them the caller's alone, or it could not be dragged.
	if scale < 1 or not props.on_drag then
		node.on_press = function(...)
			if scale < 1 then
				anime.animate(ref, { scale = scale, duration = T.motion.press, ease = T.motion.ease.out })
			end
			if props.on_press then
				props.on_press(...)
			end
		end
		node.on_release = function(...)
			if scale < 1 then
				anime.animate(ref, { scale = 1, ease = T.spring() })
			end
			if props.on_release then
				props.on_release(...)
			end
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

local function tones(): { [string]: any }
	return {
	primary = { bg = C.accent, color = C.on_accent, hover = { bg = C.accent_hover } },
	secondary = { bg = C.raised, color = C.text, hover = { bg = C.selected }, border = C.line_subtle },
	ghost = { bg = C.clear, color = C.text_secondary, hover = { bg = C.raised, color = C.text } },
	danger = { bg = C.danger_wash, color = C.danger_text, hover = { bg = C.danger_line } },
	}
end

function B.button(props: { [any]: any }): any
	local tone = tones()[props.tone or "secondary"]
	local small = props.size == "sm"
	local node: { [any]: any } = {
		h = if small then S.button_sm else S.button,
		px = if small then 11 else 15,
		gap = 7,
		justify = "center",
		rounded = T.radius.md,
		bg = tone.bg,
		color = tone.color,
		hover = tone.hover,
		border = if tone.border then 1 else nil,
		border_color = tone.border,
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
		table.insert(node, Icons.icon(props.icon, if small then 14 else 15))
	end
	for _, child in ipairs(props) do
		table.insert(node, if type(child) == "string" then ui.text { child } else child)
	end
	local pressed = B.pressable(node)
	return pressed
end

return B
