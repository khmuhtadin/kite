--!strict
-- Settings › Appearance, in Ask's order: one group for the window (theme, the sidebar, the full address, zoom, reduce
-- motion), then Kite's own look (density, text size).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Tip = require("../kit/tooltip")
local H = require("../host")
local Tabtools = require("./tabtools")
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
	local function button(icon: string, tip: string, d: number): any
		return B.pressable(Tip.add({
			w = 28,
			h = 28,
			justify = "center",
			rounded = T.radius.md - 2,
			bg = C.field,
			hover = { bg = C.glass_hover },
			role = "button",
			on_click = step(d),
			Icons.icon(icon, 13),
		}, tip))
	end
	return ui.row {
		h = 34,
		p = 2,
		gap = 2,
		items = "center",
		rounded = T.radius.md,
		bg = C.elevated,
		border = 1,
		border_color = C.line,
		button("minus", "Smaller", -1),
		ui.text {
			function()
				return H.appearance:get().text_size .. " pt"
			end,
			w = 56,
			align = "center",
			text_size = 13,
			weight = 600,
			tabular = true,
		},
		button("plus", "Larger", 1),
	}
end

-- Theme previews use the same three choices as the appearance setting: a miniature window (sidebar, a bar, the
-- accent), split in two for System.
local function preview(theme: string): any
	local V = T.preview
	local function block(w: number, h: number, bg: string, props: { [string]: any }?): any
		local node: { [string]: any } = { w = w, h = h, shrink = 0, rounded = V.radius, bg = bg }
		for k, v in props or {} do
			node[k] = v
		end
		return ui.div(node)
	end
	if theme == "auto" then
		return {
			bg = V.dark,
			block(36, 48, V.light, { absolute = true, left = 0, top = 0, rounded = 0 }),
			block(12, 36, V.light_side, { absolute = true, left = 6, top = 6 }),
			block(14, 14, C.accent, { absolute = true, left = 44, top = 20 }),
		}
	end
	local light = theme == "light"
	return {
		bg = if light then V.light else V.dark,
		block(16, 36, if light then V.light_side else V.dark_side, { absolute = true, left = 6, top = 6 }),
		block(38, 8, if light then V.light_block else V.dark_block, { absolute = true, left = 28, top = 6 }),
		block(14, 14, C.accent, { absolute = true, left = 28, top = 20 }),
	}
end

local function themes(): any
	local tiles = {}
	for _, option in { { "light", "Light" }, { "dark", "Dark" }, { "auto", "System" } } do
		local function selected(): boolean
			return H.appearance:get().theme == option[1]
		end
		local tile = preview(option[1])
		tile.w, tile.h, tile.relative, tile.overflow, tile.rounded = 72, 48, true, "hidden", T.radius.md
		tile.border = function() return if selected() then 1.5 else 1 end
		tile.border_color = function() return if selected() then C.accent else C.line end
		table.insert(tiles, B.pressable {
			direction = "column", gap = 6, press_scale = 1,
			role = "radio", label = option[2], checked = selected, focusable = true,
			on_click = function() setLook("theme")(option[1]) end,
			ui.div(tile),
			ui.text { option[2], text_size = 12, color = function() return if selected() then C.text else C.text_muted end,
				weight = function() return if selected() then 600 else 400 end },
		})
	end
	return ui.row { gap = 12, role = "radiogroup", label = "Theme", table.unpack(tiles) }
end

function P.page(): any
	return K.page(
		"Appearance",
		nil,
		K.card({
			K.row {
				title = "Theme",
				control = themes(),
			},
			K.toggleRow {
				title = "Show sidebar",
				note = "When off, the sidebar hides and slides in when you point at the window's left edge.",
				on = H.sidebar,
				on_change = function(_: boolean)
					Tabtools.toggleSidebar(true)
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
			}),
		}
	)
end

return P
