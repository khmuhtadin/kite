--!strict
-- The window: the tab sidebar on the left, the page card on the right. The page itself is a CEF browser view that
-- Rust places where `ui.host_view { name = "web" }` lays out (clipped to the card's rounded corners).
local T = require("./kit/tokens")
local H = require("./host")
local Sidebar = require("./features/sidebar")
local Panel = require("./features/agent")
local Settings = require("./features/settings")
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
	Panel.commands()
	Tabtools.commands()
end

-- The load bar along the card's top edge: its width eases to the progress, and it fades once loaded.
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
		bg = C.accent,
		w = function()
			local t = H.active()
			local p = if t and t.loading then math.max(t.progress, 0.08) else 1
			return string.format("%.1f%%", p * 100)
		end,
		layout = "width",
		layout_duration = M.medium,
		layout_ease = M.ease.out,
		opacity = ui.tween(loading, { from = 0, to = 1, duration = M.base, ease = M.ease.out }),
	}
end

-- Without Rust there is no page: a stand-in with the tab's title over skeleton lines (dithered), so the gallery and
-- snapshots show the card as it sits in the window.
local function standIn(): any
	local function line(w: string): any
		return ui.div(Sh.fill({ h = 12, w = w, rounded = T.radius.xs, bg = C.raised }, Sh.recipe.skeleton, C.text, 0.35))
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
			text_size = 26,
			weight = 600,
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
		shadow = T.shadow.card,
		progressBar(),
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

function Shell.view(): any
	return ui.row {
		w_full = true,
		h_full = true,
		Sidebar.view(),
		ui.column {
			grow = 1,
			pt = S.gap,
			pr = function()
				return if H.panel:get() then 0 else S.gap
			end,
			pb = S.gap,
			Shell.page(),
		},
		Panel.view(),
	}
end

return Shell
