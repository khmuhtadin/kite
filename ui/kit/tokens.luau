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
	inset = ok(0.145, 0.004, HUE), -- code, tool detail, wells
	elevated = ok(0.225, 0.005, HUE), -- menus, popovers, dialogs, toasts
	line_subtle = ok(0.255, 0.005, HUE),
	line_strong = ok(0.38, 0.006, HUE),
	text_faint = ok(0.44, 0.006, HUE),
	accent = ok(0.72, 0.13, 265), -- focus, progress
	on_accent = ok(0.18, 0.02, 265),
	ink = ok(0.94, 0.003, HUE), -- the primary button's fill
	on_ink = ok(0.17, 0.004, HUE),
	scrim = ok(0.08, 0.004, HUE, 0.55),
	selection = ok(0.72, 0.13, 265, 0.32),
	clear = "#00000000",
	-- Approval tints: pay and destructive shell are red, send is amber; the rest stay neutral.
	danger = ok(0.68, 0.17, 25),
	danger_wash = ok(0.68, 0.17, 25, 0.10),
	danger_line = ok(0.68, 0.17, 25, 0.38),
	danger_surface = ok(0.235, 0.022, 25), -- a red-tinted elevated card
	warning = ok(0.80, 0.13, 75),
	warning_wash = ok(0.80, 0.13, 75, 0.09),
	warning_line = ok(0.80, 0.13, 75, 0.36),
	warning_surface = ok(0.24, 0.022, 75),
	-- Agent status (the orb): working, waiting, question, done, error.
	working = ok(0.80, 0.02, HUE),
	waiting = ok(0.82, 0.13, 85),
	question = ok(0.72, 0.13, 250),
	done = ok(0.76, 0.14, 150),
	error = ok(0.66, 0.19, 25),
	orb_ground = ok(0.24, 0.005, HUE),
	orb_waiting = ok(0.30, 0.05, 85),
	orb_question = ok(0.28, 0.05, 250),
	orb_done = ok(0.28, 0.05, 150),
	orb_error = ok(0.28, 0.06, 25),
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

T.font = { sans = "Geist", mono = "Menlo" }
T.type = {
	title = { size = 15, weight = 600 },
	body = { size = 13, weight = 400 },
	label = { size = 12.5, weight = 500 },
	small = { size = 11.5, weight = 400 },
	mono = { size = 11.5, weight = 400 },
	caps = { size = 10.5, weight = 500 }, -- section labels
}

T.radius = { xs = 4, sm = 6, md = 8, lg = 10, card = 10, xl = 12, pill = 999 }

-- Two elevations: raised (menus, popovers) and overlay (dialogs, toasts). Tooltips have none.
T.shadow = {
	raised = { { y = 12, blur = 28, color = "#00000066" }, { y = 2, blur = 6, color = "#00000040" } },
	overlay = { { y = 18, blur = 48, color = "#00000080" }, { y = 2, blur = 8, color = "#0000004D" } },
	card = { { y = 1, blur = 3, color = "#00000040" } },
}
T.size = {
	sidebar = 248,
	titlebar = 40, -- the strip the traffic lights sit in
	row = 32, -- a tab row
	icon_button = 28,
	icon = 16,
	field = 34,
	gap = 8, -- the window's inner margin around the page card
	menu_w = 240,
	menu_row = 30,
	tooltip = 24,
	panel = 384, -- the agent panel's default width
	panel_min = 320,
	panel_max = 640,
	button = 30,
	button_sm = 26,
	switch_w = 30,
	switch_h = 18,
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
	for _, k in { "fast", "base", "medium", "exit", "slide", "press", "overlay_enter", "overlay_exit" } do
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
