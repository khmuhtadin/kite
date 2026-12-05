--!strict
-- Kite design tokens. Every color, radius, size, duration and ease the shell uses comes from here; components
-- never write a literal. Motion values follow PLAN.md §1.2.
local T = {}

-- Reduce motion (System Settings › Accessibility): durations halve, presses keep still.
local reduced = ui.prefers.reduced_motion:peek()

-- Colors are written in OKLCH (lightness 0..1, chroma, hue in degrees) and converted once to hex here, so the
-- palette stays perceptually even. A faint warm hue keeps the neutrals from reading blue-grey.
local function channel(v: number): string
	-- linear sRGB -> gamma-encoded byte
	local c = if v <= 0.0031308 then 12.92 * v else 1.055 * v ^ (1 / 2.4) - 0.055
	return string.format("%02X", math.floor(math.clamp(c, 0, 1) * 255 + 0.5))
end
function T.oklch(L: number, C: number, h: number, alpha: number?): string
	local a, b = C * math.cos(math.rad(h)), C * math.sin(math.rad(h))
	local l_ = (L + 0.3963377774 * a + 0.2158037573 * b) ^ 3
	local m_ = (L - 0.1055613458 * a - 0.0638541728 * b) ^ 3
	local s_ = (L - 0.0894841775 * a - 1.2914855480 * b) ^ 3
	local r = 4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_
	local g = -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_
	local bl = -0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_
	local hex = "#" .. channel(r) .. channel(g) .. channel(bl)
	if alpha then
		hex ..= string.format("%02X", math.floor(alpha * 255 + 0.5))
	end
	return hex
end
local ok = T.oklch
local HUE = 70 -- warm stone

T.color = {
	window = ok(0.17, 0.004, HUE), -- the window and sidebar
	page = ok(0.205, 0.004, HUE), -- behind a page before it paints (tabs.rs PAGE_BACKGROUND)
	raised = ok(0.245, 0.005, HUE), -- hover fills
	selected = ok(0.285, 0.006, HUE), -- the active tab, a pressed control
	field = ok(0.215, 0.004, HUE), -- the omnibox
	line = ok(0.30, 0.005, HUE),
	text = ok(0.94, 0.003, HUE),
	text_secondary = ok(0.74, 0.006, HUE),
	text_muted = ok(0.56, 0.006, HUE),
	accent = ok(0.72, 0.13, 265), -- focus, progress
	clear = "#00000000",
	-- Agent status (the orb): working, waiting, question, done, error.
	working = ok(0.80, 0.02, HUE),
	waiting = ok(0.82, 0.13, 85),
	question = ok(0.72, 0.13, 250),
	done = ok(0.76, 0.14, 150),
	error = ok(0.66, 0.19, 25),
}

T.font = { sans = "Geist", mono = "Geist Mono" }
T.type = {
	body = { size = 13, weight = 400 },
	label = { size = 12.5, weight = 500 },
	small = { size = 11.5, weight = 400 },
}

T.radius = { sm = 6, md = 8, lg = 10, card = 10 }
T.size = {
	sidebar = 248,
	titlebar = 40, -- the strip the traffic lights sit in
	row = 32, -- a tab row
	icon_button = 28,
	icon = 16,
	field = 34,
	gap = 8, -- the window's inner margin around the page card
}

-- Motion: durations in ms and anime.js eases. Exits are always shorter than enters.
T.motion = {
	fast = 90, -- hover fills, small color changes
	base = 140, -- state swaps
	medium = 200, -- menus and popovers entering
	exit = 100, -- anything leaving
	slide = 160, -- a highlight sliding between rows
	press = 80, -- the squish going down
	tooltip_delay = 500,
	press_scale = 0.94,
	spring = { stiffness = 520, damping = 30 },
	ease = {
		out = "cubicBezier(.2,0,0,1)",
		enter = "cubicBezier(.16,1,.3,1)",
		exit = "cubicBezier(.4,0,1,1)",
		move = "cubicBezier(.65,0,.35,1)",
	},
	dither_fps = 12,
	reduced = reduced,
}
if reduced then
	for _, k in { "fast", "base", "medium", "exit", "slide", "press" } do
		(T.motion :: any)[k] = (T.motion :: any)[k] * 0.5
	end
	T.motion.press_scale = 1
end

-- The release spring (anime.js ease), made once.
local spring: any = nil
function T.spring(): any
	spring = spring or anime.createSpring({ stiffness = T.motion.spring.stiffness, damping = T.motion.spring.damping })
	return spring
end

return T
