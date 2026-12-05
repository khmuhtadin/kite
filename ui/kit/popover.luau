--!strict
-- Popovers: zgx's `ui.popover` (anchored, flips, traps focus, closes on Escape or a click outside) in the menu's look.
--   Popover { open = state, anchor = node, w = 300, …children }
local T = require("./tokens")
local Menu = require("./menu")

return function(props: { [string]: any }): any
	props.w = props.w or 300
	props.p = props.p or 6
	props.rounded = props.rounded or T.radius.xl
	props.shadow = props.shadow or T.shadow.overlay
	return ui.popover(Menu.panel(props))
end
