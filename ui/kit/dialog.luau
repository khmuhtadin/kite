--!strict
-- Dialogs: zgx's `ui.modal` (centred over a dimmed window, focus trapped, Escape closes) with a title bar and the
-- overlay elevation, scaling in over 200 ms over the scrim (`T.theme.backdrop`). The title is 24/700, tracked -2%.
--   Dialog { open = state, title = "Settings", w = 560, bare = true?, on_key = fn?, …children }   bare: no title bar
--   (the content draws its own and its close); on_key: keys inside the dialog that nothing focused took
local T = require("./tokens")
local B = require("./button")

local C, M = T.color, T.motion

return function(props: { [string]: any }): any
	local ref = ui.ref()
	local open = props.open
	local title = props.title
	local body: { [any]: any } = { grow = 1, w_full = true, min_h = 0 }
	for i, child in props do
		if type(i) == "number" then
			table.insert(body, child)
		end
	end
	return ui.modal {
		open = open,
		label = title,
		w = props.w or 480,
		h = props.h,
		p = 0,
		gap = 0,
		bg = C.elevated,
		rounded = T.radius.xl,
		border = 1,
		border_color = C.line,
		shadow = T.shadow.overlay,
		color = C.text,
		text_size = T.type.body.size,
		on_close = props.on_close,
		on_key = props.on_key,
		ui.column {
			ref = ref,
			grow = 1,
			w_full = true,
			min_h = 0,
			on_mount = function()
				if not M.reduced then
					anime.animate(ref, { opacity = { 0, 1 }, scale = { 0.97, 1 }, duration = M.medium, ease = M.ease.enter })
				end
			end,
			if props.bare then nil else ui.row {
				h = 72,
				pl = 24,
				pr = 14,
				shrink = 0,
				items = "center",
				ui.text {
					title,
					grow = 1,
					font = T.font.display,
					text_size = T.type.heading.size,
					weight = T.type.heading.weight,
					letter_spacing = T.type.heading.size * -0.02,
				},
				B.icon { icon = "close", tooltip = "Close", keys = "esc", on_click = function()
					open:set(false)
				end },
			},
			ui.column(body),
		},
	}
end
