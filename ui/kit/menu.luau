--!strict
-- Menus: zgx's `ui.menu` (keyboard, type-to-find, focus) in Kite's look, entering over 120 ms.
--   Menu.menu { open = state, anchor = node, Menu.item { … }, Menu.separator(), … }
--   Menu.item { label, icon?, detail?, shortcut?, checked?, disabled?, danger?, on_click }
local T = require("./tokens")
local Icons = require("./icons")

local C, M = T.color, T.motion
local Menu = {}

-- The look shared by menus and popovers (a scroll inside takes the panel's whole width: give it the inner one): an elevated card, a hairline, the raised shadow, and the enter motion.
function Menu.panel(props: { [string]: any }): { [string]: any }
	local ref = props.ref or ui.ref()
	props.ref = ref
	props.bg = props.bg or C.elevated
	props.rounded = props.rounded or T.radius.lg
	props.border = props.border or 1
	props.border_color = props.border_color or C.line
	props.shadow = props.shadow or T.shadow.raised
	props.color = props.color or C.text
	props.text_size = props.text_size or T.type.body.size
	local mount = props.on_mount
	props.on_mount = function(el: any)
		if not M.reduced then
			anime.animate(ref, { opacity = { 0, 1 }, scale = { 0.97, 1 }, y = { -3, 0 }, duration = M.overlay_enter, ease = M.ease.out })
		end
		if mount then
			mount(el)
		end
	end
	return props
end

function Menu.menu(props: { [string]: any }): any
	props.w = props.w or T.size.menu_w
	props.p = props.p or 6
	props.gap = props.gap or 0
	return ui.menu(Menu.panel(props))
end

function Menu.item(props: {
	label: string,
	icon: string?,
	detail: any?,
	shortcut: string?,
	checked: any?,
	disabled: any?,
	danger: boolean?,
	lead: any?, -- a node in the icon's place (an orb, a dot)
	on_click: () -> (),
}): any
	local lead = props.lead or (if props.icon then Icons.icon(props.icon, 15) else nil)
	return ui.menu_item {
		label = props.label,
		on_click = props.on_click,
		disabled = props.disabled,
		h = T.size.menu_row,
		px = 10,
		gap = 10,
		items = "center",
		rounded = T.radius.sm,
		color = if props.danger then C.danger else C.text,
		hover = { bg = C.selected },
		focus = { bg = C.selected },
		if lead then ui.div { min_w = 16, items = "center", justify = "center", color = C.text_secondary, lead } else nil,
		ui.text { props.label, grow = 1, truncate = true },
		if props.detail then ui.text { props.detail, color = C.text_muted, text_size = T.type.small.size, truncate = true } else nil,
		if props.shortcut then ui.text { props.shortcut, color = C.text_muted, text_size = T.type.small.size } else nil,
		if props.checked ~= nil then ui.div {
			w = 16,
			color = C.accent_text,
			opacity = props.checked,
			Icons.icon("check", 14),
		} else nil,
	}
end

function Menu.separator(): any
	return ui.div { h = 1, mx = 6, my = 5, bg = C.line_subtle }
end

function Menu.header(text: string): any
	return ui.text {
		text,
		px = 10,
		pt = 8,
		pb = 6,
		color = C.text_muted,
		text_size = T.type.caps.size,
		weight = T.type.caps.weight,
		letter_spacing = 0.8,
	}
end

return Menu
