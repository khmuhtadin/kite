--!strict
-- The window: the tab sidebar on the left (⌘S folds it away), the page card, and the agent panel on the right. The page
-- itself is a CEF browser view that Rust places where `ui.host_view { name = "web" }` lays out (clipped to the card's
-- rounded corners), so it follows the sidebar's fold frame by frame.
local T = require("./kit/tokens")
local H = require("./host")
local Sidebar = require("./features/sidebar")
local Panel = require("./features/agent")
local Settings = require("./features/settings")
local Pages = require("./features/pages")
local Toast = require("./kit/toast")
local Sh = require("./kit/shaders")
local Tabtools = require("./features/tabtools")

local C, S, M = T.color, T.size, T.motion
local Shell = {}

-- The app's commands: the menu bar and its shortcuts. Rust runs the same ids while a page has the keyboard.
function Shell.commands()
	ui.command { id = "new_tab", title = "New Tab", menu = "File", key = "cmd+t", reserved = true, run = function()
		H.act("new_tab")
		Sidebar.focusOmnibox()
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
	Tabtools.commands()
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
-- snapshots show the card as it sits in the window.
local function standIn(): any
	local function line(w: string): any
		return ui.div(Sh.fill({ h = 13, w = w, rounded = T.radius.xs, bg = C.raised }, Sh.recipe.skeleton, C.text, 0.3))
	end
	return ui.column {
		absolute = true,
		left = 0,
		top = 0,
		right = 0,
		bottom = 0,
		p = 48,
		gap = 14,
		ui.text {
			function()
				local t = H.active()
				return if t then t.title else ""
			end,
			font = T.font.display,
			text_size = 34,
			weight = 500,
			truncate = true,
		},
		ui.text {
			function()
				local t = H.active()
				return if t then t.url else ""
			end,
			color = C.text_muted,
			font = T.font.mono,
			text_size = T.type.mono.size,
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

-- The page card: the load bar along its top and the web view.
function Shell.page(): any
	return ui.column {
		grow = 1,
		relative = true,
		rounded = T.radius.card,
		overflow = "hidden",
		bg = C.page,
		border = 1,
		border_color = C.line_subtle,
		shadow = T.shadow.card,
		progressBar(),
		Pages.bar(),
		ui.host_view { name = "web", grow = 1 },
		Tabtools.overlay(),
		if H.live then nil else standIn(),
	}
end

-- The window's root: the theme for zgx's own widgets, the type, the settings dialog and the toast stack.
function Shell.root(props: { [any]: any }): any
	props.w_full = true
	props.h_full = true
	props.theme = T.theme
	props.bg = C.window
	props.font = T.font.sans
	props.color = C.text
	props.text_size = T.type.body.size
	table.insert(props, Settings.dialog())
	table.insert(props, Toast.host())
	-- Toasts Rust asks for (`kite.notice`, e.g. an import's counts).
	local shown = 0
	ui.effect(function()
		local n = H.notice:get()
		if n and n.id ~= shown then
			shown = n.id
			Toast.show(n.text, { kind = n.kind })
		end
	end)
	return ui.row(props)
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

function Shell.view(): any
	local spacer, edge, sidebar = Sidebar.dock()
	return ui.row {
		w_full = true,
		h_full = true,
		relative = true,
		spacer,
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
			Shell.page(),
		},
		Panel.view(),
		edge,
		sidebar,
	}
end

return Shell
