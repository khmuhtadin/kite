--!strict
-- Settings › Keyboard shortcuts, in Ask's layout: the keymap preset, then what it binds by area, then the keys Kite
-- answers itself whatever the preset (read-only).
local T = require("../kit/tokens")
local H = require("../host")
local K = require("./settings_kit")

local C = T.color
local P = {}

-- The preset's commands by area.
local GROUPS = {
	{ title = "Tabs", ids = { { "new_tab", "New tab" }, { "close_tab", "Close tab" }, { "toggle_sidebar", "Show or hide the sidebar" } } },
	{ title = "Navigation", ids = { { "focus_omnibox", "Open location" }, { "reload", "Reload" }, { "back", "Back" }, { "forward", "Forward" } } },
	{ title = "Agent", ids = { { "toggle_panel", "Agent panel" }, { "new_chat", "New chat" } } },
}

-- Kite's own keys (tabs.rs `shortcut`, palette.luau), the same under every preset.
local BUILT_IN = {
	{ "Quick search", "cmd+k" },
	{ "Reopen closed tab", "cmd+shift+t" },
	{ "New private tab", "cmd+shift+n" },
	{ "Bookmark this page", "cmd+d" },
	{ "Copy the page's link without tracking", "cmd+shift+c" },
	{ "Split with a new tab", "cmd+shift+\\" },
	{ "Switch tabs", "ctrl+tab" },
	{ "Switch spaces", "ctrl+1–9" },
	{ "Zoom in / out / actual size", "cmd+= · cmd+- · cmd+0" },
	{ "Zoom this site", "option+cmd+= · option+cmd+- · option+cmd+0" },
}

-- "cmd+shift+e" → "⌘⇧E"; "·" separates alternatives.
local function keycap(keys: string): string
	local out = {}
	for alt in string.gmatch(keys, "[^·]+") do
		local s = ""
		for part in string.gmatch((string.gsub(alt, "^%s*(.-)%s*$", "%1")), "[^+]+") do
			s ..= if part == "cmd" then "⌘" elseif part == "shift" then "⇧" elseif part == "option" or part == "alt" then "⌥"
				elseif part == "ctrl" then "⌃" elseif part == "tab" then "Tab" else string.upper(part)
		end
		table.insert(out, s)
	end
	return table.concat(out, "  ")
end

local function keys(text: any): any
	return ui.row {
		px = 8,
		h = 24,
		items = "center",
		shrink = 0,
		rounded = T.radius.xs,
		border = 1,
		border_color = C.line,
		ui.text { text, color = C.text_secondary, text_size = T.type.small.size },
	}
end

function P.page(): any
	local sections: { any } = {}
	for _, g in GROUPS do
		local rows = {}
		for _, c in g.ids do
			table.insert(rows, K.row {
				py = 12,
				title = c[2],
				control = keys(function()
					local k = H.shortcuts:get().keys[c[1]]
					return if k then keycap(k) else "None"
				end),
			})
		end
		table.insert(sections, K.section { title = g.title, K.card(rows) })
	end
	local fixed = {}
	for _, f in BUILT_IN do
		table.insert(fixed, K.row { py = 12, title = f[1], control = keys(keycap(f[2])) })
	end
	return K.page(
		"Keyboard shortcuts",
		nil,
		K.card({
			K.row {
				title = "Keymap",
				note = "Every shortcut as that browser has it, where Kite has the command.",
				control = K.select {
					label = "Keymap",
					w = 120,
					value = function()
						return H.shortcuts:get().preset
					end,
					options = { { "kite", "Kite" }, { "arc", "Arc" }, { "chrome", "Chrome" }, { "safari", "Safari" } },
					on_pick = function(p: any)
						H.act("set_shortcut_preset", p)
					end,
				},
			},
		}),
		sections[1],
		sections[2],
		sections[3],
		K.section { title = "Built in", K.card(fixed) }
	)
end

return P
