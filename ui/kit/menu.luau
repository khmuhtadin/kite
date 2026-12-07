--!strict
-- Menus: zgx's `ui.menu` (keyboard, type-to-find, focus) in Kite's look, entering over 120 ms. Rows 36 high, the one
-- under the pointer on the surface grey; a checked row leads with a small magenta square (an item with an icon ends in
-- it); a shortcut sits in a small glass keycap; headers are eyebrows (caps, tracked 8%, muted).
--   Menu.menu { open = state, anchor = node, Menu.item { … }, Menu.separator(), … }
--   Menu.item { label, icon?, detail?, shortcut?, checked?, disabled?, danger?, on_click }
--   Menu.submenu { label, open = state, Menu.item { … }, … }   a row ending in a chevron that opens a menu beside it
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
	props.gap = props.gap or 2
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
	submenu: boolean?, -- the row opens a submenu: it ends in a chevron (Menu.submenu sets it)
	lead: any?, -- a node in the icon's place (an orb, a dot)
	on_click: () -> (),
}): any
	local lead = props.lead or (if props.icon then Icons.icon(props.icon, 15) else nil)
	-- The checked mark: a small sharp square, magenta on the checked row; leading, grey on the others; after an icon,
	-- only on the checked row.
	local checked = props.checked
	local function on(): boolean
		return if type(checked) == "function" then checked() elseif type(checked) == "table" then checked:get() else checked
	end
	local mark = if checked == nil then nil
		elseif lead then ui.div { w = 8, h = 8, shrink = 0, bg = C.accent, opacity = function()
			return if on() then 1 else 0
		end }
		else ui.div { w = 8, h = 8, shrink = 0, bg = function()
			return if on() then C.accent else C.idle
		end }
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
		if lead then ui.div { min_w = 16, items = "center", justify = "center", color = C.text_secondary, lead }
			elseif mark then mark
			else nil,
		ui.text { props.label, grow = 1, truncate = true },
		if props.detail then ui.text { props.detail, color = C.text_muted, text_size = T.type.small.size, truncate = true } else nil,
		if props.shortcut then ui.text {
			props.shortcut,
			px = 7,
			py = 3,
			rounded = T.radius.xs,
			bg = C.field,
			color = C.text,
			text_size = T.type.caps.size,
			weight = T.type.caps.weight,
		} else nil,
		if lead then mark else nil,
		if props.submenu then ui.div { color = C.text_muted, Icons.icon("chevron_right", 14) } else nil,
	}
end

-- A row that opens a menu beside it: the row is a menu item ending in a chevron.
function Menu.submenu(props: { [any]: any }): any
	props.w = props.w or T.size.menu_w
	props.p = props.p or 6
	props.gap = props.gap or 2
	props.trigger = Menu.item { label = props.label, submenu = true, on_click = function() end }
	return ui.submenu(Menu.panel(props))
end

function Menu.separator(): any
	return ui.div { h = 1, shrink = 0, bg = C.line }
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
		letter_spacing = T.type.caps.size * 0.08,
	}
end

return Menu
