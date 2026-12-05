--!strict
-- Settings › General: the AI switch (off: no agent starts, the panel and AI entry points hide), appearance (theme,
-- density, text size, dither, grain) and the keyboard shortcut preset with what it binds.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Toggle = require("../kit/toggle")
local Segmented = require("../kit/segmented")
local H = require("../host")
local K = require("./settings_kit")

local C, M = T.color, T.motion
local G = {}

local function look(key: string): () -> any
	return function()
		return (H.appearance:get() :: any)[key]
	end
end

local function setLook(key: string): (any) -> ()
	return function(v: any)
		H.act("set_appearance", { [key] = v })
	end
end

local function lookToggle(key: string, title: string): any
	return Toggle {
		label = title,
		on = function()
			return (H.appearance:get() :: any)[key] == true
		end,
		on_change = setLook(key),
	}
end

-- Text size: a stepper over 11–18 points.
local function textSize(): any
	local function step(d: number)
		return function()
			local now = H.appearance:peek().text_size
			H.act("set_appearance", { text_size = math.clamp(now + d, 11, 18) })
		end
	end
	return ui.row {
		h = 32,
		p = 2,
		gap = 2,
		items = "center",
		rounded = T.radius.md,
		bg = C.inset,
		border = 1,
		border_color = C.line_subtle,
		B.icon { icon = "minus", size = 14, tooltip = "Smaller", on_click = step(-1) },
		ui.text {
			function()
				return H.appearance:get().text_size .. " pt"
			end,
			w = 46,
			align = "center",
			font = T.font.mono,
			text_size = T.type.mono.size,
		},
		B.icon { icon = "plus", size = 14, tooltip = "Larger", on_click = step(1) },
	}
end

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

function G.page(): any
	local on = ui.computed(function()
		return H.ai_enabled:get()
	end)
	return K.page(
		"General",
		"Kite's look and keys, and whether its AI runs at all.",
		K.label("AI"),
		ui.column {
			rounded = T.radius.lg,
			border = 1,
			border_color = C.line_subtle,
			bg = C.card,
			K.row {
				lead = K.iconTile("sparkle", C.accent_text, C.accent_wash),
				title = "Kite AI",
				note = function()
					return if on:get()
						then "Agents, automations and the MCP server are on."
						else "Off: no agent starts, automations wait, the MCP server stops and the agent panel hides."
				end,
				control = Toggle {
					label = "Kite AI",
					on = on,
					on_change = function(v: boolean)
						H.act("set_ai_enabled", v)
					end,
				},
			},
			K.row {
				lead = K.iconTile("info"),
				title = "Notifications",
				note = "While Kite is in the background: an automation finished, an approval waits, a subagent finished.",
				control = Toggle {
					label = "Notifications",
					on = H.notifications,
					on_change = function(v: boolean)
						H.act("set_notifications", v)
					end,
				},
			},
		},
		K.label("Appearance"),
		K.card({
			K.row {
				lead = K.iconTile("sun"),
				title = "Theme",
				control = Segmented { label = "Theme", value = look("theme"), on_pick = setLook("theme"),
					options = { { "auto", "Auto" }, { "light", "Light" }, { "dark", "Dark" } } },
			},
			K.row {
				lead = K.iconTile("sidebar"),
				title = "Density",
				note = "How tightly tabs and rows sit.",
				control = Segmented { label = "Density", value = look("density"), on_pick = setLook("density"),
					options = { { "compact", "Compact" }, { "comfortable", "Comfortable" } } },
			},
			K.row { lead = K.iconTile("pencil"), title = "Text size", note = "The interface's body text.", control = textSize() },
			K.row {
				lead = K.iconTile("sparkle"),
				title = "Dither",
				note = "Kite's dotted texture: the kite tail on loads, the glow on the active tab, the orb.",
				control = lookToggle("dither", "Dither"),
			},
			K.row { lead = K.iconTile("moon"), title = "Grain", note = "A fine film grain over the window.", control = lookToggle("grain", "Grain") },
		}),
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

return G
