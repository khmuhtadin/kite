--!strict
-- The window: the tab sidebar on the left (⌘S folds it away), the page card, and the agent panel on the right. The page
-- itself is a CEF browser view that Rust places where `ui.host_view { name = "web" }` lays out (clipped to the card's
-- rounded corners), so it follows the sidebar's fold frame by frame.
local T = require("./kit/tokens")
local H = require("./host")
local Sidebar = require("./features/sidebar")
local Panel = require("./features/agent")
local Settings = require("./features/settings")
local ImportWizard = require("./features/import_wizard")
local Pages = require("./features/pages")
local Toast = require("./kit/toast")
local Tabtools = require("./features/tabtools")
local Activity = require("./features/activity")
local Computer = require("./features/computer")
local Newtab = require("./features/newtab")
local Palette = require("./features/palette")
local Full = require("./features/agent_full")
local Control = require("./features/agent/control")

local C, S, M = T.color, T.size, T.motion
local Shell = {}

-- The app's commands: the menu bar and its shortcuts. Rust runs the same ids while a page has the keyboard.
function Shell.commands()
	ui.command { id = "new_tab", title = "New Tab", menu = "File", key = "cmd+t", reserved = true, run = function()
		H.act("new_tab")
		Newtab.focus()
	end }
	ui.command { id = "close_tab", title = "Close Tab", menu = "File", key = "cmd+w", reserved = true, run = function()
		H.act("close_tab")
	end }
	ui.command { id = "focus_omnibox", title = "Open Location…", menu = "File", key = "cmd+l", reserved = true, run = Sidebar.focusOmnibox }
	ui.command { id = "reload", title = "Reload Page", menu = "View", key = "cmd+r", reserved = true, run = function()
		H.act("reload")
	end }
	ui.command { id = "back", title = "Back", menu = "History", key = "cmd+[", run = function()
		H.act("back")
	end }
	ui.command { id = "forward", title = "Forward", menu = "History", key = "cmd+]", run = function()
		H.act("forward")
	end }
	ui.command { id = "toggle_sidebar", title = "Toggle Sidebar", menu = "View", key = "cmd+s", reserved = true, run = Sidebar.toggle }
	Panel.commands()
	Pages.commands()
	Sidebar.commands()
	Tabtools.commands()
	Activity.commands()
	Palette.commands()
	Full.commands()
end

-- The load bar along the card's top edge: a plain accent bar. Its width eases to the progress, and it fades once
-- loaded.
local function progressBar()
	local loading = ui.computed(function()
		local t = H.active()
		return t ~= nil and t.loading
	end)
	return ui.div {
		absolute = true,
		top = 0,
		left = 0,
		h = 2,
		z = 1,
		w = function()
			local t = H.active()
			local p = if t and t.loading then math.max(t.progress, 0.08) else 1
			return string.format("%.1f%%", p * 100)
		end,
		layout = "width",
		layout_duration = M.medium,
		layout_ease = M.ease.out,
		bg = C.accent,
		opacity = ui.tween(loading, { from = 0, to = 1, duration = M.base, ease = M.ease.out }),
	}
end

-- Without Rust there is no page: a stand-in with the site, the tab's title and its address over skeleton lines, so
-- the gallery and snapshots show the card as it sits in the window. A split shows a stand-in per pane, `gap` apart.
local function standInPage(tab: () -> any): any
	local function line(w: string): any
		return ui.div { h = 12, w = w, rounded = T.radius.xs, bg = C.selected }
	end
	return ui.column {
		grow = 1,
		h_full = true,
		min_w = 0,
		p = 56,
		gap = 16,
		bg = C.page,
		overflow = "hidden",
		ui.text {
			function()
				local t = tab()
				local host = if t then string.match(t.url, "^%a+://([^/?#]+)") else nil
				return string.upper(host or "")
			end,
			color = C.text_muted,
			text_size = T.type.caps.size,
			weight = T.type.caps.weight,
			letter_spacing = 0.08 * T.type.caps.size,
			truncate = true,
		},
		ui.text {
			function()
				local t = tab()
				return if t then t.title else ""
			end,
			font = T.font.display,
			text_size = T.type.display.size,
			weight = T.type.display.weight,
			line_height = 40,
			letter_spacing = -0.02 * T.type.display.size,
			truncate = true,
		},
		ui.text {
			function()
				local t = tab()
				return if t then t.url else ""
			end,
			color = C.text_muted,
			text_size = T.type.note.size,
			truncate = true,
		},
		ui.column { pt = 24, gap = 14, max_w = 464, w_full = true, line("100%"), line("100%"), line("100%"), line("52%") },
		ui.column { pt = 24, gap = 14, max_w = 464, w_full = true, line("100%"), line("100%"), line("35%") },
	}
end

local function standIn(): any
	return ui.switch(function()
		local split = H.split:get()
		return if split.shown then "split" .. table.concat(split.tabs, ",") .. table.concat(split.ratios, ",") else "one"
	end, {
		one = function()
			return ui.row { absolute = true, left = 0, top = 0, right = 0, bottom = 0, standInPage(H.active) }
		end,
	}, function()
		local split = H.split:peek()
		local panes: { [any]: any } = { absolute = true, left = 0, top = 0, right = 0, bottom = 0, gap = split.gap }
		for i, id in split.tabs do
			table.insert(panes, ui.row {
				h_full = true,
				grow = split.ratios[i] or 1,
				basis = 0,
				min_w = 0,
				rounded = T.radius.card,
				overflow = "hidden",
				standInPage(function()
					return H.tab(id)
				end),
			})
		end
		return ui.row(panes)
	end)
end

-- While a tab is dragged over a half of the page, the split it would make: the page slides into the other half and
-- the tab's pane is a dark one where it would land (its icon, title and where it opens). Its width eases from
-- nothing to a pane's share (`grow` 1/n beside the page's n panes, the split's gap on the page's side), and back
-- when the drag leaves; the native page follows its laid-out rect each frame. A drop builds it again (at nothing),
-- so the split Rust makes takes its place without easing back.
local function landing(side: string): any
	local gap = H.split:peek().gap
	-- The panes the page shows now: the active tab's split, else just it.
	local panes = ui.computed(function()
		local split = H.split:get()
		local active = H.active()
		return if active and split.shown and table.find(split.tabs, active.id) then #split.tabs else 1
	end)
	local lit = ui.computed(function()
		local id = Tabtools.dragging:get()
		local active = H.active()
		return Tabtools.splitSide:get() == side and id ~= nil and active ~= nil and id ~= active.id and panes:get() < 4
	end)
	-- The tab shown in it: the dragged one, kept while it eases away after the drag ends.
	local shown = ui.state(0)
	ui.effect(function()
		local id = Tabtools.dragging:get()
		if id ~= nil then
			shown:set(id)
		end
	end)
	local function content(): any
		local id = shown:peek()
		return ui.column {
			items = "center",
			gap = 12,
			max_w = "86%",
			opacity = ui.tween(lit, { from = 0, to = 1, duration = M.base, ease = M.ease.out }),
			ui.div { w = 40, h = 40, rounded = T.radius.md, items = "center", justify = "center", bg = C.selected,
				Tabtools.favicon(id, 20) },
			ui.text { function()
				local t = H.tab(id)
				return if t then t.title else ""
			end, truncate = true, text_size = T.type.chat.size, weight = 600, color = C.text },
			ui.row {
				h = 28,
				px = 12,
				gap = 8,
				items = "center",
				rounded = T.radius.pill,
				bg = C.accent,
				color = C.on_accent,
				ui.div { w = 8, h = 8, shrink = 0, bg = C.on_accent },
				ui.text { if side == "left" then "Split left" else "Split right", text_size = T.type.note.size, weight = 600, truncate = true },
			},
		}
	end
	return ui.row {
		grow = function()
			return if lit:get() then 1 / panes:get() else 0
		end,
		basis = 0,
		min_w = 0,
		shrink = 0,
		pl = function()
			return if side == "right" and lit:get() then gap else 0
		end,
		pr = function()
			return if side == "left" and lit:get() then gap else 0
		end,
		layout = "width",
		layout_duration = if M.reduced then 0 else M.sidebar,
		layout_ease = M.ease.enter,
		overflow = "hidden",
		-- The drop zone: the accent wash inside a dashed accent stroke.
		ui.column {
			grow = 1,
			min_w = 0,
			items = "center",
			justify = "center",
			rounded = T.radius.card,
			overflow = "hidden",
			bg = C.accent_wash,
			border = 1.5,
			border_color = C.accent,
			border_dash = { 8, 6 },
			ui.switch(function()
				return shown:get()
			end, {}, content),
		},
	}
end

-- The page's row: the web view (or its stand-in), with the split preview's pane on either side.
local function pageRow(): any
	return ui.row {
		grow = 1,
		min_h = 0,
		ui.switch(function()
			return Tabtools.splitDrops:get()
		end, {}, function()
			return landing("left")
		end),
		ui.column {
			grow = 1,
			basis = 0,
			min_w = 0,
			relative = true,
			label = if H.live then nil else "Web viewport",
			ui.host_view { name = "web", grow = 1 },
			if H.live then nil else standIn(),
		},
		ui.switch(function()
			return Tabtools.splitDrops:get()
		end, {}, function()
			return landing("right")
		end),
	}
end

-- The page card: the load bar along its top, the web view, and what Kite draws over the page (split dividers, the
-- peek's frame, the switcher, a page's dialog sheet, the private lock).
-- A split shows its panes as cards of their own (Tabtools.overlay frames them): the card itself goes clear, and the
-- focused pane's glow shows from under it, around the pane.
function Shell.page(): any
	local split = ui.computed(function()
		return H.split:get().shown
	end)
	local card = ui.column {
		grow = 1,
		min_w = 0,
		relative = true,
		rounded = T.radius.card,
		overflow = "hidden",
		bg = function()
			return if split:get() then C.clear else C.page
		end,
		border = function()
			return if Control.lit() and not split:get() then 1.5 else 1
		end,
		border_color = function()
			if split:get() then
				return C.clear
			end
			return if Control.lit() then C.accent else C.line
		end,
		-- While an agent controls the page the frame wears only the accent stroke: the glow is the control bar's.
		shadow = function()
			return if split:get() then false else T.shadow.page
		end,
		progressBar(),
		pageRow(),
		Newtab.view(),
		Activity.overlay(),
		Tabtools.overlay(),
		Control.pageBar(),
		Pages.overlay(),
	}
	return ui.column {
		grow = 1,
		min_w = 0,
		relative = true,
		-- One glow per view: while an agent controls the page it is the control bar's, not the pane's.
		ui.show(function()
			return not Control.lit()
		end, Tabtools.splitGlow),
		card,
	}
end

-- `kite.appearance` resolved: the theme ("auto" follows the system), density, text size, effects and reduce motion.
local function appearanceKey(): string
	local a = H.appearance:get()
	local kind = a.theme
	if kind ~= "light" and kind ~= "dark" then
		kind = if ui.theme.kind() == "light" then "light" else "dark"
	end
	return string.format("%s|%s|%s|%s|%s|%s", kind, a.density, tostring(a.text_size), tostring(a.dither), tostring(a.grain),
		tostring(ui.prefers.reduced_motion:get() or a.reduce_motion == true))
end

-- The window's root: the theme for zgx's own widgets, the type, the settings dialog and the toast stack. `build`
-- returns the window's children; a change of appearance applies the tokens and builds them again.
function Shell.root(build: () -> { any }): any
	-- Toasts Rust asks for (`kite.notice`, e.g. an import's counts).
	local shown = 0
	ui.effect(function()
		local n = H.notice:get()
		if n and n.id ~= shown then
			shown = n.id
			Toast.show(n.text, { kind = n.kind })
		end
	end)
	-- The window's theme for the chosen one ("light", "dark", else the Mac's), once the build has registered them.
	-- A change of choice applies here too: going to System can leave the build's key as it was.
	local registered = false
	local function useTheme(choice: string)
		if choice == "light" or choice == "dark" then
			ui.theme.set("kite-" .. choice)
		else
			ui.theme.follow_system({ dark = "kite-dark", light = "kite-light" })
		end
	end
	ui.effect(function()
		local choice = H.appearance:get().theme
		if registered then
			useTheme(choice)
		end
	end)
	return ui.presence(appearanceKey, function(key: string)
		local parts = string.split(key, "|")
		local function apply(kind: string)
			T.apply {
				kind = kind,
				density = parts[2],
				text_size = tonumber(parts[3]),
				dither = parts[4] ~= "false",
				grain = parts[5] ~= "false",
				reduced = parts[6] == "true",
			}
		end
		-- The window's theme too (modals and popovers draw outside the root row: their backdrop is `C.scrim`), in
		-- both kinds so "System" can follow the Mac. The shown kind is applied last: the tokens stay its.
		local other = if parts[1] == "light" then "dark" else "light"
		for _, kind in { other, parts[1] } do
			apply(kind)
			ui.theme.register {
				name = "kite-" .. kind,
				type = if kind == "light" then "light" else "dark",
				extends = "zgx-" .. kind,
				tokens = table.clone(T.theme),
			}
		end
		registered = true
		useTheme(H.appearance:peek().theme)
		local props: { [any]: any } = build()
		props.w_full = true
		props.h_full = true
		props.theme = table.clone(T.theme)
		props.bg = C.window
		props.font = T.font.sans
		props.color = C.text
		props.text_size = T.type.body.size
		table.insert(props, Settings.dialog())
		table.insert(props, ImportWizard.onboardingDialog())
		table.insert(props, Palette.view())
		table.insert(props, Toast.host())
		return ui.row(props)
	end, {
		w_full = true,
		h_full = true,
		mode = "wait",
		enter = { opacity = { 0, 1 }, duration = M.medium },
		exit = { opacity = { 1, 0 }, duration = M.fast },
	})
end

-- Budget the *laid-out* width in points (including UI zoom), never the stored preferences.
-- Keep 240pt for the page when possible; at the Mac minimum, 160 + 160 + 320 still fit.
-- The right edge stays put while the left sidebar folds, including a mid-fold reversal.
local windowWidth = ui.state("window_width", 1280)
local PAGE_MIN, PAGE_TARGET = 160, 240
local function panelLimit(): number
	return math.clamp(windowWidth:get() - S.sidebar_min - PAGE_TARGET, S.panel_min, S.panel_max)
end

-- Under the three-column minimum, the left edge and ⌘S open the existing floating sidebar.
-- Below even two columns, chat is a dismissible overlay over an intact page, not a zero-width
-- native host view. No new chat or page instance is mounted when crossing either breakpoint.
local function panelOverlay(): boolean
	return windowWidth:get() < S.panel_min + PAGE_MIN
end

Sidebar.floating = function(): boolean
	if Full.on:get() then return windowWidth:get() < S.sidebar_min + Full.chatMin end
	return H.panel:get() and windowWidth:get() < S.sidebar_min + S.panel_min + PAGE_MIN
end

Sidebar.limit = function(): number
	local room = windowWidth:get()
	if Sidebar.floating() then
		-- Leave the agent panel's title controls reachable beside a peek.
		room -= PAGE_MIN
	elseif Full.on:get() then
		room -= Full.chatMin
	elseif H.panel:get() then
		room -= math.min(Panel.width:get(), panelLimit()) + PAGE_TARGET
	else
		room -= PAGE_TARGET + S.gap
	end
	return math.clamp(room, S.sidebar_min, S.sidebar_max)
end

-- The page card with the agent panel beside it, or, while the open chat is full-screen, the conversation.
local function content(): any
	return ui.presence(function()
		return if Full.on:get() then "full" else "browse"
	end, function(mode: string)
		if mode == "full" then
			return Full.view(Shell.page)
		end
		return ui.row {
			w_full = true,
			h_full = true,
			ui.column {
				grow = 1,
				min_w = 0,
				pr = function()
					return if H.panel:get() then 0 else S.gap
				end,
				pl = Sidebar.fold(function()
					return if Sidebar.docked() then 0 else S.gap
				end),
				pb = S.gap,
				Computer.banner(),
				Shell.page(),
			},
			Panel.view(panelLimit, panelOverlay),
		}
	end, {
		grow = 1,
		min_w = 0,
		h_full = true,
		mode = "wait",
		enter = { opacity = { 0, 1 }, duration = M.medium, ease = M.ease.enter },
		exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
	})
end

function Shell.view(): any
	local spacer, edge, sidebar = Sidebar.dock()
	local viewport = ui.use_state(420)
	return ui.column {
		w_full = true,
		h_full = true,
		on_resize = function(size: any)
			viewport:set(size.h)
			windowWidth:set(size.w)
		end,
		Sidebar.toolbar(viewport),
		ui.row {
			w_full = true,
			grow = 1,
			min_h = 0,
			relative = true,
			spacer,
			content(),
			edge,
			sidebar,
		},
	}
end

return Shell
