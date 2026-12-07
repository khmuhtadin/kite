--!strict
-- The Light grid, Kite's background wherever a view has open ground (the new tab page, the agent chat, dialog
-- backdrops, the welcome screens): an 80 point grid of faint lines fading from the top-left corner, a few lit
-- cells, two magenta beams of light from that corner and a dark magenta wash bottom-right (design.figcraft,
-- component "Light grid"). In the light theme the lines and lit cells are black, the magenta is fainter and the wash
-- bottom-right is a pale magenta. It never moves, so it costs one paint.
--   LightGrid()   -- absolute, fills its parent, under its siblings; the parent clips (overflow = "hidden")
local T = require("./tokens")

local U = 80 -- the grid's cell

-- A 1 point line that fades out along its length.
local function line(props: { [string]: any }, ink: string, alpha: string, down: boolean): any
	props.absolute = true
	props.gradient = { angle = if down then 180 else 90, stops = { ink .. alpha, ink .. "00" } }
	return ui.div(props)
end

local V = { "24", "22", "20", "1C", "18", "14", "10", "0C", "0A" }
local VH = { 760, 720, 680, 640, 600, 540, 480, 400, 320 }
local HA = { "24", "22", "1E", "1A", "16", "12", "0E" }
local HW = { 1040, 960, 880, 800, 700, 600, 480 }

local function cell(x: number, y: number, fill: string?, stroke: string?): any
	return ui.div {
		absolute = true,
		left = x,
		top = y,
		w = U - (if stroke then 0 else 1),
		h = U - (if stroke then 0 else 1),
		bg = fill,
		border = if stroke then 1 else nil,
		border_color = stroke,
	}
end

return function(): any
	local C = T.color
	-- The lines' and lit cells' colour, and the magenta's strengths, per theme.
	local ink = if T.dark then "#FFFFFF" else "#000000"
	local wash = if T.dark then "#290012" else "#CC00591A"
	local glow = if T.dark then "#CC005924" else "#CC005914"
	local beam = if T.dark then "#CC005930" else "#CC005914"
	local pink = if T.dark then "#E680AC40" else "#E680AC26"
	local nodes: { any } = {
		absolute = true,
		left = 0,
		top = 0,
		right = 0,
		bottom = 0,
		overflow = "hidden",
		pointer_events = false,
		-- The wash: transparent until 58% of the way to the bottom-right corner, then dark magenta.
		ui.div {
			absolute = true,
			left = 0,
			top = 0,
			right = 0,
			bottom = 0,
			gradient = { angle = 150, stops = { { 0.58, string.sub(wash, 1, 7) .. "00" }, { 1, wash } } },
		},
		-- The ambient glow around the top-left corner.
		ui.div {
			absolute = true,
			left = -880,
			top = -640,
			w = 1760,
			h = 1280,
			radial = { center = { 0.5, 0.5 }, radius = 0.5, stops = { glow, "#CC005900" } },
		},
	}
	for i, a in V do
		table.insert(nodes, line({ left = i * U, top = 0, w = 1, h = VH[i] }, ink, a, true))
	end
	for i, a in HA do
		table.insert(nodes, line({ left = 0, top = i * U, w = HW[i], h = 1 }, ink, a, false))
	end
	-- Lit cells, and three outlined ones in the bottom-right corner.
	table.insert(nodes, cell(161, 81, ink .. "0D"))
	table.insert(nodes, cell(401, 161, ink .. "0A"))
	table.insert(nodes, cell(81, 321, C.accent_wash))
	table.insert(nodes, cell(561, 1, ink .. "08"))
	table.insert(nodes, cell(241, 401, ink .. "07"))
	table.insert(nodes, ui.div {
		absolute = true,
		right = 0,
		bottom = 0,
		w = 240,
		h = 160,
		ui.div { absolute = true, left = 80, top = 0, w = U, h = U, border = 1, border_color = ink .. "14" },
		ui.div { absolute = true, left = 159, top = 79, w = U, h = U, bg = "#CC005914", border = 1, border_color = ink .. "14" },
		ui.div { absolute = true, left = 0, top = 79, w = U, h = U, border = 1, border_color = ink .. "0F" },
	})
	-- The beams, from the corner down to the right, and the soft source they come from.
	table.insert(nodes, ui.div {
		absolute = true,
		left = 260,
		top = -200,
		w = 288,
		h = 1120,
		rotate = -38,
		blur = 70,
		gradient = { angle = 180, stops = { { 0, beam }, { 0.85, "#CC005900" } } },
	})
	table.insert(nodes, ui.div {
		absolute = true,
		left = 330,
		top = -180,
		w = 80,
		h = 960,
		rotate = -44,
		blur = 28,
		gradient = { angle = 180, stops = { { 0, pink }, { 0.85, "#E680AC00" } } },
	})
	table.insert(nodes, ui.div {
		absolute = true,
		left = -128,
		top = -128,
		w = 320,
		h = 224,
		rounded = 999,
		blur = 60,
		bg = pink,
	})
	return ui.div(nodes)
end
