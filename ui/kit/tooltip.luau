--!strict
-- Tooltips: a small card after the pointer rests 500 ms, entering over 120 ms (zgx fades it out as it goes).
--   ui.div { …, Tip.props("Back", "⌘[") }   -- or merge `Tip.props(...)` into a node's props
local T = require("./tokens")

local C, M = T.color, T.motion
local Tip = {}

-- The card: the label in semibold (a function: it follows what it reads), and the keys after it in a muted face.
function Tip.card(label: string | () -> string, keys: string?): any
	local ref = ui.ref()
	return ui.row {
		ref = ref,
		px = 10,
		h = 28,
		gap = 8,
		items = "center",
		rounded = T.radius.sm,
		bg = C.selected,
		border = 1,
		border_color = C.line,
		shadow = T.shadow.raised,
		color = C.text,
		text_size = T.type.small.size,
		on_mount = function()
			if not M.reduced then
				anime.animate(ref, { opacity = { 0, 1 }, y = { 3, 0 }, duration = M.overlay_enter, ease = M.ease.out })
			end
		end,
		ui.text { label, weight = 600 },
		if keys then ui.text { keys, color = C.text_muted } else nil,
	}
end

-- The props that give a node a tooltip.
function Tip.props(label: string, keys: string?): { [string]: any }
	return { tooltip = Tip.card(label, keys), tooltip_delay = M.tooltip_delay, label = label }
end

-- Merges a tooltip into `props` (when `label` is given) and returns them.
function Tip.add(props: { [string]: any }, label: string?, keys: string?): { [string]: any }
	if label then
		for k, v in Tip.props(label, keys) do
			if props[k] == nil then
				props[k] = v
			end
		end
	end
	return props
end

return Tip
