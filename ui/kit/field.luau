--!strict
-- A labelled one-line field: { label, value = state, placeholder?, hint?, secure?, mono?, on_enter? }. Ink-raised with a
-- hairline; focused, a 1.5 magenta stroke inside and the accent glow under it.
local T = require("./tokens")

local C, S = T.color, T.size

return ui.component(function(props: { label: string, value: any, placeholder: string?, hint: string?, secure: boolean?, mono: boolean?, grow: number?, on_enter: (() -> ())? }): any
	local focused = ui.use_state(false)
	local hint = props.hint or (if props.secure and props.placeholder ~= "" then props.placeholder else nil)
	return ui.column {
		gap = 7,
		grow = props.grow,
		basis = if props.grow then 0 else nil,
		min_w = 0,
		ui.text { props.label, color = C.text_secondary, text_size = T.type.label.size, weight = T.type.label.weight },
		ui.input {
			label = props.label,
			value = props.value,
			-- zgx masks a password field's placeholder too: a secure field shows it as the hint instead.
			placeholder = if props.secure then nil else props.placeholder,
			placeholder_color = C.text_muted,
			secure = props.secure,
			w_full = true,
			h = S.input,
			px = 12,
			rounded = T.radius.md,
			bg = C.elevated,
			border = function()
				return if focused:get() then 1.5 else 1
			end,
			border_color = function() return if focused:get() then C.accent else C.line end,
			shadow = function()
				return if focused:get() then T.shadow.glow else nil
			end,
			color = C.text,
			caret_color = C.accent,
			font = if props.mono then T.font.mono else nil,
			text_size = if props.mono then T.type.mono.size else T.type.body.size,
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
		if hint then ui.text { hint, color = C.text_muted, text_size = T.type.small.size, wrap = true } else nil,
	}
end)
