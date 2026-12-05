--!strict
-- A labelled one-line field: { label, value = state, placeholder?, secure?, mono? }.
local T = require("./tokens")

local C, S, M = T.color, T.size, T.motion

return ui.component(function(props: { label: string, value: any, placeholder: string?, secure: boolean?, mono: boolean?, grow: number? }): any
	local focused = ui.use_state(false)
	return ui.column {
		gap = 6,
		grow = props.grow,
		basis = if props.grow then 0 else nil,
		min_w = 0,
		ui.text { props.label, color = C.text_secondary, text_size = T.type.small.size, weight = T.type.label.weight },
		ui.input {
			label = props.label,
			value = props.value,
			placeholder = props.placeholder,
			placeholder_color = C.text_faint,
			secure = props.secure,
			w_full = true,
			h = S.field - 2,
			px = 10,
			rounded = T.radius.md,
			bg = C.field,
			border = 1,
			border_color = ui.tween(focused, { from = C.line_subtle, to = C.accent, duration = M.base, ease = M.ease.out }),
			color = C.text,
			caret_color = C.accent,
			font = if props.mono then T.font.mono else nil,
			text_size = if props.mono then T.type.mono.size else T.type.body.size,
			focus = { border = 1 },
			on_focus = function()
				focused:set(true)
			end,
			on_blur = function()
				focused:set(false)
			end,
		},
	}
end)
