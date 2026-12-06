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

-- The dark palette (the default) and the light one: warm paper with the same ember ink and kite orange. `T.apply`
-- copies one into `T.color` in place, so `local C = T.color` stays valid; the shell rebuilds its tree after.
T.palettes = {
	dark = {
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
		glass = ok(0.215, 0.013, HUE, 0.82), -- a blurred sheet over the page (the search palette)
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
		done_text = ok(0.82, 0.08, 135), -- a soft green for "Done" in a list
		error = ok(0.68, 0.19, 24),
		orb_ground = ok(0.245, 0.016, HUE),
		orb_working = ok(0.27, 0.06, KITE),
		orb_waiting = ok(0.30, 0.06, 92),
		orb_question = ok(0.28, 0.05, 240),
		orb_done = ok(0.28, 0.05, 150),
		orb_error = ok(0.28, 0.07, 24),
		-- Private tabs: a cool slate ink against the warm ground (no purple), and its deep well.
		private = ok(0.80, 0.045, 230),
		private_wash = ok(0.80, 0.045, 230, 0.12),
		private_line = ok(0.80, 0.045, 230, 0.38),
		private_surface = ok(0.14, 0.012, 230),
		shadow = "#0A0502",
	},
	light = {
		window = ok(0.945, 0.010, 75),
		page = ok(0.985, 0.005, 75),
		raised = ok(0.905, 0.012, 70),
		selected = ok(0.88, 0.016, 65),
		field = ok(0.975, 0.006, 75),
		line = ok(0.84, 0.014, 65),
		text = ok(0.22, 0.014, HUE),
		text_secondary = ok(0.38, 0.016, HUE),
		text_muted = ok(0.50, 0.018, 55),
		inset = ok(0.925, 0.010, 72),
		elevated = ok(0.99, 0.004, 75),
		glass = ok(0.99, 0.004, 75, 0.84),
		card = ok(0.965, 0.008, 75),
		line_subtle = ok(0.89, 0.012, 70),
		line_strong = ok(0.74, 0.016, 60),
		text_faint = ok(0.62, 0.016, 60),
		accent = ok(0.70, 0.17, KITE),
		accent_hover = ok(0.66, 0.17, KITE),
		accent_text = ok(0.56, 0.15, KITE),
		accent_wash = ok(0.70, 0.17, KITE, 0.12),
		accent_line = ok(0.70, 0.17, KITE, 0.45),
		on_accent = ok(0.20, 0.04, KITE),
		ink = ok(0.22, 0.014, HUE),
		on_ink = ok(0.975, 0.006, 75),
		scrim = ok(0.25, 0.012, HUE, 0.30),
		selection = ok(0.70, 0.17, KITE, 0.25),
		clear = "#00000000",
		danger = ok(0.58, 0.20, 24),
		danger_text = ok(0.50, 0.17, 24),
		danger_wash = ok(0.58, 0.20, 24, 0.10),
		danger_line = ok(0.58, 0.20, 24, 0.40),
		danger_surface = ok(0.965, 0.02, 24),
		warning = ok(0.70, 0.14, 80),
		warning_wash = ok(0.75, 0.14, 85, 0.14),
		warning_line = ok(0.70, 0.14, 80, 0.40),
		warning_surface = ok(0.965, 0.03, 92),
		working = ok(0.66, 0.15, KITE),
		waiting = ok(0.72, 0.14, 80),
		question = ok(0.58, 0.13, 240),
		done = ok(0.60, 0.15, 150),
		done_text = ok(0.52, 0.10, 140),
		error = ok(0.58, 0.20, 24),
		orb_ground = ok(0.86, 0.014, 65),
		orb_working = ok(0.88, 0.06, KITE),
		orb_waiting = ok(0.90, 0.06, 92),
		orb_question = ok(0.88, 0.04, 240),
		orb_done = ok(0.88, 0.05, 150),
		orb_error = ok(0.88, 0.06, 24),
		private = ok(0.45, 0.05, 235),
		private_wash = ok(0.45, 0.05, 235, 0.10),
		private_line = ok(0.45, 0.05, 235, 0.35),
		private_surface = ok(0.24, 0.02, 235),
		shadow = "#3A2A1C",
	},
}
T.color = table.clone(T.palettes.dark)
T.dark = true

-- zgx's own widgets (markdown, toasts, menus, scrollbars, selection) style themselves from these, set on the root.
local C = T.color
T.theme = {}
local function theme()
	T.theme.background = C.window
	T.theme["surface.sunken"] = C.inset
	T.theme["surface.base"] = C.page
	T.theme["surface.raised"] = C.raised
	T.theme["surface.overlay"] = C.elevated
	T.theme["text.primary"] = C.text
	T.theme["text.secondary"] = C.text_secondary
	T.theme["text.tertiary"] = C.text_muted
	T.theme["text.disabled"] = C.text_faint
	T.theme.border = C.line
	T.theme["border.subtle"] = C.line_subtle
	T.theme["border.strong"] = C.line_strong
	T.theme.accent = C.accent
	T.theme["accent.text"] = C.on_accent
	T.theme.danger = C.danger
	T.theme.warning = C.warning
	T.theme.success = C.done
	T.theme.selection = C.selection
	T.theme["selection.inactive"] = C.selection
	T.theme["selection.radius"] = 3
	T.theme["focus.ring"] = C.accent
	T.theme.hover = C.raised
	T.theme.pressed = C.selected
	T.theme["scrollbar.thumb"] = C.line_strong
	T.theme["scrollbar.thumb.active"] = C.text_faint
	T.theme["menu.bg"] = C.elevated
	T.theme["menu.hover"] = C.selected
	T.theme["popover.bg"] = C.elevated
	T.theme["input.bg"] = C.field
	T.theme["font.sans"] = "Geist"
end
theme()

-- Geist for the interface, Iowan Old Style (a macOS system serif) for display: titles of dialogs and empty states.
T.font = { sans = "Geist", display = "Iowan Old Style", mono = "Menlo" }
local TYPE = {
	display = { size = 26, weight = 500 }, -- empty states (the display face)
	heading = { size = 20, weight = 500 }, -- a settings page, a dialog (the display face)
	title = { size = 15, weight = 600 },
	body = { size = 13, weight = 400 },
	tab = { size = 13.5, weight = 400 }, -- the sidebar's tab, bookmark and chat rows
	label = { size = 12.5, weight = 500 },
	small = { size = 11.5, weight = 400 },
	mono = { size = 11.5, weight = 400 },
	caps = { size = 10.5, weight = 600 }, -- section labels, tracked
}
T.type = {}
for k, v in TYPE do
	T.type[k] = table.clone(v)
end

T.radius = { xs = 4, sm = 6, md = 8, lg = 10, card = 10, xl = 14, pill = 999 }

-- Two elevations: raised (menus, popovers) and overlay (dialogs, toasts). Shadows are warm-black, not grey.
T.shadow = {}
local function shadows()
	local k = C.shadow
	local light = not T.dark
	local function c(alpha: number): string
		return k .. string.format("%02X", math.floor((if light then alpha * 0.45 else alpha) * 255 + 0.5))
	end
	T.shadow.raised = { { y = 14, blur = 32, color = c(0.5) }, { y = 2, blur = 6, color = c(0.35) } }
	T.shadow.overlay = { { y = 24, blur = 64, color = c(0.6) }, { y = 3, blur = 10, color = c(0.4) } }
	T.shadow.card = { { y = 1, blur = 2, color = c(0.4) }, { y = 8, blur = 24, color = c(0.25) } }
end
shadows()
-- Compact (the default density): Ask-like rows and gutters. `T.apply` widens them for "comfortable".
T.size = {
	sidebar = 210, -- the default width; the user's is `kite.sidebar_width` (sidebar.rs DEFAULT_WIDTH)
	sidebar_min = 160,
	sidebar_collapse = 120, -- dragged narrower than this, the sidebar folds away on release
	sidebar_max = 480,
	titlebar = 44, -- the strip the traffic lights sit in
	row = 28, -- a dense row (folders, menus' kin)
	tab_row = 32, -- the sidebar's tab, bookmark and chat rows
	icon_button = 26,
	icon = 16,
	field = 30,
	gap = 6, -- the window's inner margin around the page card
	edge = 10, -- the left edge that peeks a hidden sidebar
	menu_w = 280,
	menu_row = 30,
	tooltip = 24,
	panel = 380, -- the agent panel's default width
	panel_min = 320,
	panel_max = 660,
	button = 30,
	button_sm = 26,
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
	-- Rows and tiles sliding aside while a tab is dragged, and the dropped one settling: softer, a slight overshoot,
	-- settled in about 250 ms.
	reorder = { stiffness = 320, damping = 24 },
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

-- Effects (`kite.appearance`): dither off swaps every dithered fill for nothing (kit/shaders), grain is the faint
-- texture on the window's ground.
T.fx = { dither = true, grain = true }

local SIZE = table.clone(T.size)
local MOTION = table.clone(T.motion)

-- Applies `kite.appearance` (theme already resolved to "dark" or "light"), and reduce motion, to every token in
-- place. The shell calls it and then rebuilds its tree, so every node reads the new values.
function T.apply(a: { kind: string, density: string?, text_size: number?, dither: boolean?, grain: boolean?, reduced: boolean? })
	T.dark = a.kind ~= "light"
	for k, v in T.palettes[if T.dark then "dark" else "light"] do
		C[k] = v
	end
	theme()
	shadows()
	local scale = (a.text_size or 13) / 13
	for k, v in TYPE do
		T.type[k].size = math.floor(v.size * scale * 2 + 0.5) / 2
	end
	for k, v in SIZE do
		(T.size :: any)[k] = v
	end
	if a.density == "comfortable" then
		T.size.row, T.size.field, T.size.menu_row, T.size.gap, T.size.icon_button = 34, 36, 34, 10, 30
		T.size.tab_row = 36
		T.size.button, T.size.button_sm = 34, 28
	end
	T.fx.dither = a.dither ~= false
	T.fx.grain = a.grain ~= false
	local r = a.reduced == true
	for k, v in MOTION do
		(T.motion :: any)[k] = v
	end
	T.motion.reduced = r
	if r then
		for _, k in { "fast", "base", "medium", "exit", "slide", "press", "overlay_enter", "overlay_exit", "sidebar" } do
			(T.motion :: any)[k] = (MOTION :: any)[k] * 0.5
		end
		T.motion.press_scale = 1
	end
end

-- The release spring (anime.js ease), made once.
local spring: any = nil
function T.spring(): any
	spring = spring or anime.createSpring({ stiffness = T.motion.spring.stiffness, damping = T.motion.spring.damping })
	return spring
end

-- The reorder spring (anime.js ease), made once.
local reorder: any = nil
function T.reorderSpring(): any
	reorder = reorder or anime.createSpring({ stiffness = T.motion.reorder.stiffness, damping = T.motion.reorder.damping })
	return reorder
end

return T
