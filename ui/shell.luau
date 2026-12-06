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
local Sh = require("./kit/shaders")
local Tabtools = require("./features/tabtools")
local Activity = require("./features/activity")
local Computer = require("./features/computer")
local Newtab = require("./features/newtab")
local Palette = require("./features/palette")
local Full = require("./features/agent_full")
local Icons = require("./kit/icons")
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

-- The load bar along the card's top edge, Kite's kite tail: a bright head with dithered dots thinning out behind it.
-- Its width eases to the progress, and it fades once loaded.
local function progressBar()
	local loading = ui.computed(function()
		local t = H.active()
		return t ~= nil and t.loading
	end)
	return ui.div {
		absolute = true,
		top = 0,
		left = 0,
		h = 3,
		z = 1,
		w = function()
			local t = H.active()
			local p = if t and t.loading then math.max(t.progress, 0.08) else 1
			return string.format("%.1f%%", p * 100)
		end,
		layout = "width",
		layout_duration = M.medium,
		layout_ease = M.ease.out,
		opacity = ui.tween(loading, { from = 0, to = 1, duration = M.base, ease = M.ease.out }),
		ui.div(Sh.fill({ absolute = true, left = 0, top = 0, right = 10, bottom = 0 }, Sh.recipe.tail, C.accent)),
		ui.div {
			absolute = true,
			right = 0,
			top = 0,
			bottom = 0,
			w = 14,
			rounded = 2,
			bg = C.accent_hover,
			shadow = { { blur = 8, color = C.accent } },
		},
	}
end

-- Without Rust there is no page: a stand-in with the tab's title over skeleton lines (dithered), so the gallery and
-- snapshots show the card as it sits in the window. A split shows a stand-in per pane, `gap` apart.
local function standInPage(tab: () -> any): any
	local function line(w: string): any
		return ui.div(Sh.fill({ h = 13, w = w, rounded = T.radius.xs, bg = C.raised }, Sh.recipe.skeleton, C.text, 0.3))
	end
	return ui.column {
		grow = 1,
		h_full = true,
		min_w = 0,
		p = 48,
		pt = 56,
		gap = 14,
		bg = C.page,
		overflow = "hidden",
		ui.text {
			function()
				local t = tab()
				return if t then t.title else ""
			end,
			font = T.font.display,
			text_size = 34,
			weight = 500,
			truncate = true,
		},
		ui.text {
			function()
				local t = tab()
				return if t then t.url else ""
			end,
			color = C.text_muted,
			font = T.font.mono,
			text_size = T.type.mono.size,
			truncate = true,
			mb = 18,
		},
		line("92%"),
		line("84%"),
		line("88%"),
		line("60%"),
		ui.div { h = 18 },
		line("90%"),
		line("78%"),
		line("40%"),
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
		local panes: { [any]: any } = { absolute = true, left = 0, top = 0, right = 0, bottom = 0, gap = split.gap, bg = C.window }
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
			Tabtools.favicon(id, 28),
			ui.text { function()
				local t = H.tab(id)
				return if t then t.title else ""
			end, truncate = true, text_size = T.type.body.size, weight = 500, color = C.text },
			ui.row {
				gap = 6,
				items = "center",
				color = C.text_muted,
				Icons.icon("columns", 13),
				ui.text { if side == "left" then "Open on the Left" else "Open on the Right", text_size = T.type.small.size,
					truncate = true },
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
		ui.column(Sh.fill({
			grow = 1,
			min_w = 0,
			items = "center",
			justify = "center",
			rounded = T.radius.md,
			overflow = "hidden",
			bg = C.inset,
			border = 1,
			border_color = C.line_subtle,
			ui.switch(function()
				return shown:get()
			end, {}, content),
		}, Sh.recipe.halo, C.text, 0.05)),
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
-- A split shows its panes as cards of their own (Tabtools.overlay frames them): the card itself goes clear.
function Shell.page(): any
	local split = ui.computed(function()
		return H.split:get().shown
	end)
	return ui.column {
		grow = 1,
		min_w = 0,
		relative = true,
		rounded = T.radius.card,
		overflow = "hidden",
		bg = function()
			return if split:get() then C.window else C.page
		end,
		border = 1,
		border_color = function()
			local t = H.active()
			if split:get() then
				return C.clear
			end
			return if t and Pages.private(t.id) then C.private_line elseif Control.lit() then C.accent_line else C.line_subtle
		end,
		shadow = function()
			return if Control.lit() then Control.glow() else false
		end,
		progressBar(),
		pageRow(),
		Newtab.view(),
		Activity.overlay(),
		Tabtools.overlay(),
		Control.pageBar(),
		Pages.overlay(),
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
	return ui.presence(appearanceKey, function(key: string)
		local parts = string.split(key, "|")
		T.apply {
			kind = parts[1],
			density = parts[2],
			text_size = tonumber(parts[3]),
			dither = parts[4] ~= "false",
			grain = parts[5] ~= "false",
			reduced = parts[6] == "true",
		}
		local props: { [any]: any } = build()
		props.w_full = true
		props.h_full = true
		props.theme = table.clone(T.theme)
		props.bg = C.window
		props.font = T.font.sans
		props.color = C.text
		props.text_size = T.type.body.size
		if T.fx.grain then
			Sh.fill(props, Sh.recipe.grain, C.text, if T.dark then 0.05 else 0.07)
		end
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

-- While the sidebar is hidden: a strip over the page, clear of the traffic lights, with the sidebar button, back,
-- forward and reload, and the page's title. It folds open as the sidebar folds away.
local function strip(): any
	local hidden = ui.computed(function()
		return not H.sidebar:get()
	end)
	return ui.row {
		h = ui.tween(hidden, { from = 0, to = S.titlebar - S.gap, duration = M.sidebar, ease = M.ease.move }),
		shrink = 0,
		overflow = "hidden",
		window_drag = true,
		items = "center",
		gap = 2,
		pl = Sidebar.lightsInset,
		pr = 4,
		opacity = ui.tween(hidden, { from = 0, to = 1, duration = M.sidebar, ease = M.ease.out }),
		Sidebar.toggleButton(),
		Activity.button(),
		ui.row { gap = 2, Sidebar.navButtons() },
		ui.text {
			function()
				local t = H.active()
				return if t then t.title else ""
			end,
			grow = 1,
			truncate = true,
			pl = 10,
			color = C.text_muted,
			text_size = T.type.label.size,
		},
	}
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
				pt = S.gap,
				pr = function()
					return if H.panel:get() then 0 else S.gap
				end,
				pl = ui.tween(H.sidebar, { from = S.gap, to = 0, duration = M.sidebar, ease = M.ease.move }),
				pb = S.gap,
				strip(),
				Computer.banner(),
				Shell.page(),
			},
			Panel.view(),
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
	return ui.row {
		w_full = true,
		h_full = true,
		relative = true,
		spacer,
		content(),
		edge,
		sidebar,
	}
end

return Shell
