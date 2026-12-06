--!strict
-- Settings › Keyboard shortcuts: the preset and what it binds.
local T = require("../kit/tokens")
local Segmented = require("../kit/segmented")
local H = require("../host")
local K = require("./settings_kit")

local C, M = T.color, T.motion
local P = {}

local NAMES: { [string]: string } = {
	new_tab = "New tab",
	close_tab = "Close tab",
	focus_omnibox = "Open location",
	reload = "Reload",
	back = "Back",
	forward = "Forward",
	toggle_panel = "Agent panel",
	new_chat = "New chat",
	toggle_sidebar = "Sidebar",
}
local ORDER = { "toggle_panel", "new_chat", "toggle_sidebar", "new_tab", "close_tab", "focus_omnibox", "reload", "back", "forward" }

-- "cmd+shift+e" → "⌘⇧E".
local function keycap(keys: string): string
	local out = ""
	for part in string.gmatch(keys, "[^+]+") do
		out ..= if part == "cmd" then "⌘" elseif part == "shift" then "⇧" elseif part == "option" or part == "alt" then "⌥"
			elseif part == "ctrl" then "⌃" else string.upper(part)
	end
	return out
end

local function shortcutGrid(): any
	return ui.column {
		px = 16,
		py = 12,
		gap = 2,
		ui.each(ui.computed(function()
			local keys = H.shortcuts:get().keys
			local list = {}
			for _, id in ORDER do
				if keys[id] then
					table.insert(list, { id = id, keys = keys[id] })
				end
			end
			return list
		end), function(s: any)
			return ui.row {
				h = 30,
				items = "center",
				ui.text { NAMES[s.id] or s.id, grow = 1, color = C.text_secondary, text_size = T.type.label.size },
				ui.text {
					keycap(s.keys),
					px = 7,
					h = 22,
					rounded = T.radius.xs,
					bg = C.inset,
					border = 1,
					border_color = C.line_subtle,
					font = T.font.mono,
					text_size = T.type.mono.size,
					color = C.text,
				},
			}
		end, {
			key = function(s: any)
				return s.id .. s.keys
			end,
			enter = { opacity = { 0, 1 }, duration = M.base },
		}),
	}
end

function P.page(): any
	return K.page(
		"Keyboard shortcuts",
		"Start from the keys you know.",
		K.label("Keyboard"),
		K.card({
			K.row {
				lead = K.iconTile("keyboard"),
				title = "Shortcuts",
				note = "Start from the keys you know.",
				control = Segmented {
					label = "Shortcut preset",
					value = function()
						return H.shortcuts:get().preset
					end,
					on_pick = function(p: any)
						H.act("set_shortcut_preset", p)
					end,
					options = { { "kite", "Kite" }, { "arc", "Arc" }, { "chrome", "Chrome" }, { "safari", "Safari" } },
				},
			},
			shortcutGrid(),
		})
	)
end

return P
