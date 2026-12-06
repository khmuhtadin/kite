--!strict
-- Settings › Appearance, in Ask's order: one group for the window (theme, the sidebar, the full address, zoom, reduce
-- motion), then Kite's own look (density, text size, dither and grain).
local T = require("../kit/tokens")
local B = require("../kit/button")
local H = require("../host")
local K = require("./settings_kit")

local C = T.color
local P = {}

-- The app's zoom levels (zoom.rs APP_STEPS).
local ZOOMS: { { any } } = {}
for _, pct in { 67, 75, 80, 90, 100, 110, 125, 150, 175, 200 } do
	table.insert(ZOOMS, { pct / 100, pct .. "%" })
end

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

local function lookRow(key: string, title: string, note: string?): any
	return K.toggleRow {
		title = title,
		note = note,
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
		h = 28,
		p = 2,
		gap = 2,
		items = "center",
		rounded = T.radius.md,
		bg = C.raised,
		B.icon { icon = "minus", size = 13, tooltip = "Smaller", on_click = step(-1) },
		ui.text {
			function()
				return H.appearance:get().text_size .. " pt"
			end,
			w = 42,
			align = "center",
			font = T.font.mono,
			text_size = T.type.mono.size,
		},
		B.icon { icon = "plus", size = 13, tooltip = "Larger", on_click = step(1) },
	}
end

function P.page(): any
	return K.page(
		"Appearance",
		nil,
		K.card({
			K.row {
				title = "Theme",
				control = K.segmented {
					label = "Theme",
					value = look("theme"),
					on_pick = setLook("theme"),
					options = { { "light", "Light" }, { "dark", "Dark" }, { "auto", "System" } },
				},
			},
			K.toggleRow {
				title = "Show sidebar",
				note = "When off, the sidebar hides and slides in when you point at the window's left edge.",
				on = H.sidebar,
				on_change = function(_: boolean)
					H.act("toggle_sidebar")
				end,
			},
			lookRow("full_url", "Show full URL", "The omnibox shows the whole address, https:// and all, not just the site."),
			K.row {
				title = "Zoom",
				note = "Sizes all of Kite, pages with it. ⌘+ and ⌘− change it too; ⌥⌘+ zooms one site alone.",
				control = K.select {
					label = "Zoom",
					w = 90,
					value = function()
						return H.zoom:get().ui
					end,
					options = ZOOMS,
					on_pick = function(z: any)
						H.act("set_ui_zoom", z)
					end,
				},
			},
			lookRow("reduce_motion", "Reduce motion", "Shortens transitions and keeps presses still, as the system's setting does."),
		}),
		K.section {
			title = "Interface",
			K.card({
				K.row {
					title = "Density",
					note = "How tightly tabs and rows sit.",
					control = K.segmented {
						label = "Density",
						value = look("density"),
						on_pick = setLook("density"),
						options = { { "compact", "Compact" }, { "comfortable", "Comfortable" } },
					},
				},
				K.row { title = "Text size", note = "The interface's body text.", control = textSize() },
				lookRow("dither", "Dither", "Kite's dotted texture: the kite tail on loads, the glow on the active tab, the orb."),
				lookRow("grain", "Grain", "A fine film grain over the window."),
			}),
		}
	)
end

return P
