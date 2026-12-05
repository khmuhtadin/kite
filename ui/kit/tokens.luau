--!strict
-- Kite design tokens. Every color, radius, size, duration and ease the shell uses comes from here; components
-- never write a literal. Kite's own look: a warm ember-black ground, one kite-orange accent, a serif display face,
-- and dither as its texture (the kite tail on loads, the glow on the active tab).
local T = {}

-- Reduce motion (System Settings › Accessibility): durations halve, presses keep still.
local reduced = ui.prefers.reduced_motion:peek()

-- Colors are written in OKLCH (lightness 0..1, chroma, hue in degrees) and converted once to hex here, so the
-- palette stays perceptually even.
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
-- Kite's ground: a warm near-black with a little ember in it (hue 50), never neutral grey. Its one accent is
-- kite orange; red is kept for danger and Full Access, so the two never meet at the same hue.
local HUE = 50
local KITE = 52 -- the accent's hue

T.color = {
	window = ok(0.165, 0.011, HUE), -- the window and sidebar
	page = ok(0.195, 0.011, HUE), -- behind a page before it paints (tabs.rs PAGE_BACKGROUND)
	raised = ok(0.235, 0.013, HUE), -- hover fills
	selected = ok(0.275, 0.016, HUE), -- the active tab, a pressed control
	field = ok(0.205, 0.012, HUE), -- the omnibox, inputs
	line = ok(0.31, 0.014, HUE),
	text = ok(0.955, 0.012, 75), -- warm paper
	text_secondary = ok(0.80, 0.016, 70),
	text_muted = ok(0.645, 0.018, 65),
	inset = ok(0.135, 0.009, HUE), -- code, tool detail, wells
	elevated = ok(0.215, 0.013, HUE), -- menus, popovers, dialogs, toasts
	card = ok(0.195, 0.012, HUE), -- grouped rows inside a dialog
	line_subtle = ok(0.255, 0.013, HUE),
	line_strong = ok(0.40, 0.016, HUE),
	text_faint = ok(0.49, 0.016, 60),
	accent = ok(0.745, 0.165, KITE), -- kite orange: focus, progress, the primary button, the active tab
	accent_hover = ok(0.80, 0.15, KITE),
	accent_text = ok(0.80, 0.14, KITE + 6), -- orange text on the dark ground
	accent_wash = ok(0.745, 0.165, KITE, 0.13),
	accent_line = ok(0.745, 0.165, KITE, 0.42),
	on_accent = ok(0.20, 0.04, KITE),
	ink = ok(0.955, 0.012, 75), -- a light fill (the user's bubble edge, knobs)
	on_ink = ok(0.165, 0.011, HUE),
	scrim = ok(0.07, 0.008, HUE, 0.62),
	selection = ok(0.745, 0.165, KITE, 0.30),
	clear = "#00000000",
	-- Approval tints: pay and destructive shell are red, send is gold; the rest stay neutral. Full Access is red.
	danger = ok(0.68, 0.19, 24),
	danger_text = ok(0.76, 0.14, 24),
	danger_wash = ok(0.68, 0.19, 24, 0.12),
	danger_line = ok(0.68, 0.19, 24, 0.42),
	danger_surface = ok(0.225, 0.035, 24), -- a red-tinted elevated card
	warning = ok(0.84, 0.14, 92),
	warning_wash = ok(0.84, 0.14, 92, 0.10),
	warning_line = ok(0.84, 0.14, 92, 0.36),
	warning_surface = ok(0.23, 0.03, 92),
	-- Agent status (the orb): working, waiting, question, done, error.
	working = ok(0.80, 0.12, KITE),
	waiting = ok(0.86, 0.14, 92),
	question = ok(0.74, 0.12, 240),
	done = ok(0.78, 0.15, 150),
	error = ok(0.68, 0.19, 24),
	orb_ground = ok(0.245, 0.016, HUE),
	orb_working = ok(0.27, 0.06, KITE),
	orb_waiting = ok(0.30, 0.06, 92),
	orb_question = ok(0.28, 0.05, 240),
	orb_done = ok(0.28, 0.05, 150),
	orb_error = ok(0.28, 0.07, 24),
}

-- zgx's own widgets (markdown, toasts, menus, scrollbars, selection) style themselves from these, set on the root.
local C = T.color
T.theme = {
	background = C.window,
	["surface.sunken"] = C.inset,
	["surface.base"] = C.page,
	["surface.raised"] = C.raised,
	["surface.overlay"] = C.elevated,
	["text.primary"] = C.text,
	["text.secondary"] = C.text_secondary,
	["text.tertiary"] = C.text_muted,
	["text.disabled"] = C.text_faint,
	border = C.line,
	["border.subtle"] = C.line_subtle,
	["border.strong"] = C.line_strong,
	accent = C.accent,
	["accent.text"] = C.on_accent,
	danger = C.danger,
	warning = C.warning,
	success = C.done,
	selection = C.selection,
	["selection.inactive"] = C.selection,
	["selection.radius"] = 3,
	["focus.ring"] = C.accent,
	hover = C.raised,
	pressed = C.selected,
	["scrollbar.thumb"] = C.line_strong,
	["scrollbar.thumb.active"] = C.text_faint,
	["menu.bg"] = C.elevated,
	["menu.hover"] = C.selected,
	["popover.bg"] = C.elevated,
	["input.bg"] = C.field,
	["font.sans"] = "Geist",
}

-- Geist for the interface, Iowan Old Style (a macOS system serif) for display: titles of dialogs and empty states.
T.font = { sans = "Geist", display = "Iowan Old Style", mono = "Menlo" }
T.type = {
	display = { size = 28, weight = 500 }, -- empty states (the display face)
	heading = { size = 21, weight = 500 }, -- a settings page, a dialog (the display face)
	title = { size = 16, weight = 600 },
	body = { size = 14, weight = 400 },
	label = { size = 13.5, weight = 500 },
	small = { size = 12.5, weight = 400 },
	mono = { size = 12.5, weight = 400 },
	caps = { size = 11, weight = 600 }, -- section labels, tracked
}

T.radius = { xs = 4, sm = 7, md = 10, lg = 12, card = 14, xl = 16, pill = 999 }

-- Two elevations: raised (menus, popovers) and overlay (dialogs, toasts). Shadows are warm-black, not grey.
T.shadow = {
	raised = { { y = 14, blur = 32, color = "#0A050280" }, { y = 2, blur = 6, color = "#0A050259" } },
	overlay = { { y = 24, blur = 64, color = "#0A050299" }, { y = 3, blur = 10, color = "#0A050266" } },
	card = { { y = 1, blur = 2, color = "#0A050266" }, { y = 8, blur = 24, color = "#0A050240" } },
}
T.size = {
	sidebar = 264,
	titlebar = 44, -- the strip the traffic lights sit in
	row = 36, -- a tab row
	icon_button = 30,
	icon = 16,
	field = 38,
	gap = 10, -- the window's inner margin around the page card
	edge = 10, -- the left edge that peeks a hidden sidebar
	menu_w = 280,
	menu_row = 36,
	tooltip = 26,
	panel = 404, -- the agent panel's default width
	panel_min = 340,
	panel_max = 660,
	button = 34,
	button_sm = 28,
	switch_w = 36,
	switch_h = 21,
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
	overlay_enter = 120, -- menus, popovers and tooltips appearing
	overlay_exit = 80,
	press_scale = 0.97,
	sidebar = 260, -- the sidebar folding away or peeking in
	spring = { stiffness = 420, damping = 32 },
	ease = {
		out = "cubicBezier(.2,0,0,1)",
		enter = "cubicBezier(.16,1,.3,1)",
		exit = "cubicBezier(.4,0,1,1)",
		move = "cubicBezier(.65,0,.35,1)",
	},
	dither_fps = 15,
	reduced = reduced,
}
if reduced then
	for _, k in { "fast", "base", "medium", "exit", "slide", "press", "overlay_enter", "overlay_exit", "sidebar" } do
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
