--!strict
-- The window: the tab sidebar on the left, the page card on the right. The page itself is a CEF browser view that
-- Rust places where `ui.host_view { name = "web" }` lays out (clipped to the card's rounded corners).
local T = require("./kit/tokens")
local H = require("./host")
local Sidebar = require("./features/sidebar")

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

function Shell.view(): any
	return ui.row {
		w_full = true,
		h_full = true,
		bg = C.window,
		font = T.font.sans,
		color = C.text,
		text_size = T.type.body.size,
		Sidebar.view(),
		ui.column {
			grow = 1,
			pt = S.gap,
			pr = S.gap,
			pb = S.gap,
			ui.column {
				grow = 1,
				relative = true,
				rounded = T.radius.card,
				overflow = "hidden",
				bg = C.page,
				shadow = { y = 1, blur = 3, color = "#00000040" },
				progressBar(),
				ui.host_view { name = "web", grow = 1 },
			},
		},
	}
end

return Shell
