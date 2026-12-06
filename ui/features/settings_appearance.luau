--!strict
-- Settings › Appearance: theme, density, text size, dither and grain.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Toggle = require("../kit/toggle")
local Segmented = require("../kit/segmented")
local H = require("../host")
local K = require("./settings_kit")

local C = T.color
local P = {}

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

function P.page(): any
	return K.page(
		"Appearance",
		"How Kite looks.",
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
		})
	)
end

return P
