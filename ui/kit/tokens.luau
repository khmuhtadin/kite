--!strict
-- Kite design tokens. Every color, radius, size, duration and ease the shell uses comes from here; components
-- never write a literal. Kite's look is the Mokapin brand (design.figcraft): a neutral ink ground, one magenta
-- accent, an Urbanist wordmark, a grid of squares lit from the top-left corner (kit/lightgrid), and two-layer shadows: a
-- black one for elevation and a magenta glow under the one most important thing in a view.
local T = {}

-- Reduce motion (System Settings › Accessibility): durations halve, presses keep still.
local reduced = ui ~= nil and ui.prefers.reduced_motion:peek() -- no UI host in standalone token tests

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
-- The accent in both palettes is Mokapin's magenta. Red is kept for danger and Full Access.

-- The dark palette (the default) and the light one: a neutral light ground with dark text and the same magenta. `T.apply` copies one
-- into `T.color` in place, so `local C = T.color` stays valid; the shell rebuilds its tree after.
T.palettes = {
	dark = {
		-- The Mokapin brand (design.figcraft): ink, ink-raised, surface, one magenta accent, white text at two
		-- strengths, white lines and glass. Hex, as the brand gives them.
		window = "#121212", -- ink: the window and sidebar
		page = "#181818", -- ink-raised: the page card, behind a page before it paints
		raised = "#FFFFFF12", -- hover fills
		selected = "#2D2D2D", -- surface: the active tab, a pressed control, the user's bubble
		field = "#FFFFFF1A", -- glass: the omnibox, inputs
		glass_hover = "#FFFFFF2E", -- a quiet (glass) button under the pointer
		line = "#FFFFFF17",
		text = "#FFFFFF", -- paper
		text_secondary = "#FFFFFFA6", -- muted
		text_muted = "#FFFFFFA6",
		inset = "#121212", -- code, tool detail, wells
		elevated = "#181818", -- menus, popovers, dialogs, toasts, cards
		card = "#121212", -- grouped rows inside a dialog
		line_subtle = "#FFFFFF0F",
		line_strong = "#FFFFFF2E",
		track = "#FFFFFF24", -- the unlit squares of a progress track, the wizard's step rules
		text_faint = "#FFFFFF66",
		accent = "#CC0059", -- primary: focus, progress, the primary button, the active tab
		accent_hover = "#E0146B",
		accent_text = "#FF5C9D", -- magenta text on the dark ground
		accent_wash = "#CC00591F",
		accent_line = "#CC005980",
		accent_glow = "#CC005940", -- the wide glow under the one most important thing in a view
		accent_glow_strong = "#CC005980", -- the tight glow under a primary button or an on toggle
		on_accent = "#FFFFFF",
		on_ink = "#121212",
		scrim = "#000000A6",
		selection = "#CC00594D",
		clear = "#00000000",
		-- Destructive approvals, Full Access and errors are red, never magenta.
		danger = "#FF5C7A",
		danger_text = "#FF5C7A",
		danger_wash = "#FF5C7A1F",
		danger_line = "#FF5C7A80",
		danger_hover = "#FF5C7A38", -- a danger button under the pointer
		danger_surface = "#241418", -- a red-tinted elevated card
		warning = ok(0.84, 0.14, 92),
		warning_wash = ok(0.84, 0.14, 92, 0.10),
		warning_line = ok(0.84, 0.14, 92, 0.36),
		warning_surface = ok(0.23, 0.03, 92),
		-- Agent status marks (small squares): working and needs-you are the accent, done green, error red.
		working = "#CC0059",
		waiting = "#CC0059",
		question = "#CC0059",
		done = "#5CD6A0",
		done_wash = "#5CD6A01F", -- a done pill's ground
		error = "#FF5C7A",
		idle = "#FFFFFF40",
		shadow = "#000000",
	},
	light = {
		-- The same structure on a neutral light ground: a grey window, white page and cards, black text and
		-- lines at the dark palette's strengths, the same magenta.
		window = "#F2F2F2", -- the window and sidebar
		page = "#FFFFFF", -- the page card
		raised = "#0000000F", -- hover fills
		selected = "#E0E0E0", -- the active tab, a pressed control, the user's bubble
		field = "#0000000D", -- glass: the omnibox, inputs, quiet buttons
		glass_hover = "#0000001A",
		line = "#0000001F",
		text = "#121212",
		text_secondary = "#000000A6",
		text_muted = "#000000A6",
		inset = "#F2F2F2", -- code, tool detail, wells
		elevated = "#FFFFFF", -- menus, popovers, dialogs, toasts, cards
		card = "#F5F5F5", -- grouped rows inside a dialog
		line_subtle = "#00000012",
		line_strong = "#00000038",
		track = "#00000024",
		text_faint = "#0000007A",
		accent = "#CC0059",
		accent_hover = "#B0004D",
		accent_text = "#B0004D",
		accent_wash = "#CC00591A",
		accent_line = "#CC005973",
		accent_glow = "#CC005933",
		accent_glow_strong = "#CC005966",
		on_accent = "#FFFFFF",
		on_ink = "#FFFFFF",
		scrim = "#00000033",
		selection = "#CC005940",
		clear = "#00000000",
		danger = ok(0.58, 0.20, 24),
		danger_text = ok(0.50, 0.17, 24),
		danger_wash = ok(0.58, 0.20, 24, 0.10),
		danger_line = ok(0.58, 0.20, 24, 0.40),
		danger_hover = ok(0.58, 0.20, 24, 0.18),
		danger_surface = ok(0.965, 0.02, 24),
		warning = ok(0.60, 0.13, 80),
		warning_wash = ok(0.75, 0.14, 85, 0.14),
		warning_line = ok(0.70, 0.14, 80, 0.40),
		warning_surface = ok(0.965, 0.03, 92),
		working = "#CC0059",
		waiting = "#CC0059",
		question = "#CC0059",
		done = ok(0.60, 0.15, 150),
		done_wash = ok(0.60, 0.15, 150, 0.12),
		error = ok(0.58, 0.20, 24),
		idle = "#00000040",
		shadow = "#000000",
	},
}
T.color = table.clone(T.palettes.dark)

-- The theme previews (Settings › Appearance): a miniature of each theme, the same in both palettes.
T.preview = {
	light = "#F2F2F2",
	light_side = "#D4D4D4",
	light_block = "#121212",
	dark = "#121212",
	dark_side = "#2D2D2D",
	dark_block = "#FFFFFF40",
	radius = 2,
}
T.dark = true

-- Both zgx-script's font prop and the theme parser recognize these generic names. The renderer
-- resolves them to the Mac's UI font and Menlo. Urbanist belongs to the wordmark, not tab labels.
local sans = "sans-serif"
T.font = { sans = sans, display = sans, mono = "monospace", brand = "Urbanist" }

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
	T.theme["accent.hover"] = C.accent_hover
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
	T.theme["menu.hover"] = C.raised
	T.theme.backdrop = C.scrim -- behind a modal
	T.theme["popover.bg"] = C.elevated
	T.theme["input.bg"] = C.field
	T.theme["font.sans"] = T.font.sans
	T.theme["font.mono"] = T.font.mono
end
theme()

-- Body, controls and tabs share the size shown under Appearance. Use weight, not a size
-- or family change, to mark an active tab; keep longer conversations a step larger.
local TYPE = {
	hero = { size = 64, weight = 700 }, -- the new tab wordmark, the welcome headline (line 76, tracking -2%)
	display = { size = 26, weight = 700 }, -- a settings page title, empty states (line 40, tracking -2%)
	heading = { size = 22, weight = 700 }, -- a dialog title
	title = { size = 16, weight = 700 }, -- a card title
	body = { size = 13, weight = 400 }, -- line 20
	chat = { size = 15, weight = 400 }, -- the conversation: the user bubble and the agent's reply (line 22)
	tab = { size = 13, weight = 400 }, -- the sidebar's tab, bookmark and chat rows
	label = { size = 13, weight = 600 },
	note = { size = 13, weight = 400 }, -- a popover's secondary line, a small button's label, a split cell's title
	small = { size = 12, weight = 400 },
	mono = { size = 12.5, weight = 400 },
	caps = { size = 11, weight = 600 }, -- section eyebrows: uppercase, tracked 8%, muted
}
T.type = {}
for k, v in TYPE do
	T.type[k] = table.clone(v)
end

-- 4 for tiny marks, 8 for rows, buttons and inputs, 16 for cards, dialogs, big fields and the window.
T.radius = { xs = 4, sm = 8, md = 8, lg = 16, card = 16, xl = 16, pill = 999 }

-- Shadows come in two layers (design.figcraft): black for elevation, and under the one most important thing in a
-- view a magenta glow. `raised` menus, popovers, cards and the composer; `row` a selected row; `overlay` dialogs;
-- `glow` goes under `raised` on the focused field or the approval card; `button` under a primary button or an on
-- toggle.
T.shadow = {}
local function shadows()
	local light = not T.dark
	local function k(alpha: number): string
		return C.shadow .. string.format("%02X", math.floor((if light then alpha * 0.3 else alpha) * 255 + 0.5))
	end
	T.shadow.raised = { { y = 12, blur = 32, color = k(0.63) } }
	T.shadow.row = { { y = 6, blur = 16, color = k(0.5) } }
	T.shadow.card = { { y = 10, blur = 28, color = k(0.56) } }
	T.shadow.overlay = { { y = 32, blur = 96, color = C.accent_glow }, { y = 24, blur = 64, color = k(0.75) } }
	T.shadow.glow = { { y = 16, blur = 48, color = C.accent_glow }, { y = 12, blur = 32, color = k(0.63) } }
	T.shadow.button = { { y = 4, blur = 16, color = C.accent_glow_strong } }
	T.shadow.danger_glow = { { y = 16, blur = 48, color = C.danger_wash }, { y = 12, blur = 32, color = k(0.63) } }
	T.shadow.page = { { y = 24, blur = 60, color = k(0.6) } } -- the page card: deep and neutral
end
shadows()
-- Compact (the default density): Ask-like rows and gutters. `T.apply` widens them for "comfortable".
T.size = {
	sidebar = 264, -- the default width; the user's is `kite.sidebar_width` (sidebar.rs DEFAULT_WIDTH)
	sidebar_min = 160,
	sidebar_collapse = 120, -- dragged narrower than this, the sidebar folds away on release
	sidebar_max = 480,
	titlebar = 44, -- the strip the traffic lights sit in
	row = 36, -- a list row (folders, menus' kin)
	tab_row = 36, -- the sidebar's tab, bookmark and chat rows
	icon_button = 26,
	icon = 16,
	field = 40,
	input = 36, -- a labelled text field (kit/field): ink-raised, a hairline
	gap = 8, -- the window's inner margin around the page card
	edge = 10, -- the left edge that peeks a hidden sidebar
	menu_w = 280,
	menu_row = 36,
	panel = 380, -- the agent panel's default width
	panel_min = 320,
	panel_max = 660,
	button = 36,
	button_sm = 30,
	switch_w = 40,
	switch_h = 24,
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
	sidebar = 180, -- the horizontal sidebar fold; CEF settles just after (tabs.rs hold_pages)
	spring = { stiffness = 420, damping = 32 },
	-- Rows and tiles sliding aside while a tab is dragged, and the dropped one settling: no bounce (a row that
	-- overshoots under the pointer reads as a tremor), settled in about 200 ms.
	reorder = { stiffness = 600, damping = 48 },
	ease = {
		out = "cubicBezier(.2,0,0,1)",
		enter = "cubicBezier(.16,1,.3,1)",
		exit = "cubicBezier(.4,0,1,1)",
		move = "cubicBezier(.65,0,.35,1)",
	},
	fill_fps = 15, -- a moving soft fill's repaints a second (kit/shaders)
	reduced = reduced,
}
if reduced then
	for _, k in { "fast", "base", "medium", "exit", "slide", "press", "overlay_enter", "overlay_exit", "sidebar" } do
		(T.motion :: any)[k] = (T.motion :: any)[k] * 0.5
	end
	T.motion.press_scale = 1
end

local SIZE = table.clone(T.size)
local MOTION = table.clone(T.motion)

-- Applies `kite.appearance` (theme already resolved to "dark" or "light"), and reduce motion, to every token in
-- place. The shell calls it and then rebuilds its tree, so every node reads the new values.
function T.apply(a: { kind: string, density: string?, text_size: number?, reduced: boolean? })
	T.dark = a.kind ~= "light"
	for k, v in T.palettes[if T.dark then "dark" else "light"] do
		C[k] = v
	end
	theme()
	shadows()
	local scale = (a.text_size or 13) / 13
	for k, v in TYPE do
		T.type[k].size = math.max(10, math.floor(v.size * scale * 2 + 0.5) / 2)
	end
	for k, v in SIZE do
		(T.size :: any)[k] = v
	end
	if a.density == "comfortable" then
		T.size.row, T.size.field, T.size.menu_row, T.size.gap, T.size.icon_button = 40, 44, 40, 10, 30
		T.size.tab_row = 40
		T.size.input = 40
		T.size.button, T.size.button_sm = 40, 34
	end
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

-- Space and tab group colours are names; each shows as the brand's tint of it on the dark ground, and as a deeper
-- ink of that hue on the light one.
T.group_colors = { "gray", "blue", "green", "yellow", "orange", "red", "pink", "purple" }
local GROUP_HUES: { [string]: number } = { blue = 245, green = 150, orange = 55, yellow = 90, red = 25, pink = 355, purple = 305 }
local GROUP_TINTS: { [string]: string } = { gray = "#A8A29E", blue = "#5AA9FF", green = "#5CD6A0", yellow = "#E0B84A",
	orange = "#F2A65A", red = "#F0897D", pink = "#E68AB8", purple = "#B79CF2" }
function T.group_tint(name: string?, alpha: number?): string
	if T.dark then
		local hex = GROUP_TINTS[name or "gray"] or GROUP_TINTS.gray
		return if alpha then hex .. string.format("%02X", math.floor(alpha * 255 + 0.5)) else hex
	end
	local hue = GROUP_HUES[name or "gray"]
	if not hue then
		return T.oklch(0.55, 0, 0, alpha)
	end
	return T.oklch(0.6, 0.12, hue, alpha)
end

-- A site's monogram tile (a page with no icon): its fill and its letter's colour, of the hue.
function T.monogram(hue: number): (string, string)
	return T.oklch(if T.dark then 0.42 else 0.86, 0.07, hue), T.oklch(if T.dark then 0.92 else 0.32, 0.05, hue)
end

return T
