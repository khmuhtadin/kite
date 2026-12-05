--!strict
-- A labelled one-line field: { label, value = state, placeholder?, hint?, secure?, mono?, on_enter? }.
local T = require("./tokens")

local C, S, M = T.color, T.size, T.motion

return ui.component(function(props: { label: string, value: any, placeholder: string?, hint: string?, secure: boolean?, mono: boolean?, grow: number?, on_enter: (() -> ())? }): any
	local focused = ui.use_state(false)
	return ui.column {
		gap = 7,
		grow = props.grow,
		basis = if props.grow then 0 else nil,
		min_w = 0,
		ui.text { props.label, color = C.text_secondary, text_size = T.type.label.size, weight = T.type.label.weight },
		ui.input {
			label = props.label,
			value = props.value,
			placeholder = props.placeholder,
			placeholder_color = C.text_faint,
			secure = props.secure,
			w_full = true,
			h = S.field,
			px = 12,
			rounded = T.radius.md,
			bg = C.inset,
			border = 1,
			border_color = ui.tween(focused, { from = C.line, to = C.accent, duration = M.base, ease = M.ease.out }),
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
			on_key = function(e: any)
				if props.on_enter and e.key == "Enter" then
					props.on_enter()
					return true
				end
				return false
			end,
		},
		if props.hint then ui.text { props.hint, color = C.text_muted, text_size = T.type.small.size, wrap = true } else nil,
	}
end)
