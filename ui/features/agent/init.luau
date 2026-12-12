--!strict
-- The agent side panel at the window's right (⌘E): header, transcript (with the history lines at its left edge), the
-- pending approval, and the composer. Its left edge drags to resize it (kept across launches, 320–660 px).
local T = require("../kit/tokens")
local Focus = require("../kit/focus")
local Resize = require("../kit/resize")
local H = require("../host")
local Header = require("@self/header")
local Messages = require("@self/messages")
local Approval = require("@self/approval")
local Composer = require("@self/composer")
local History = require("@self/history")
local Loadouts = require("@self/loadouts")
local Origin = require("@self/origin")
local Timeline = require("@self/timeline")
local Projects = require("@self/projects")
local Page = require("@self/pagecard")
local Question = require("@self/question")
local Control = require("@self/control")
local Strip = require("@self/strip")
local ProjectMenu = require("@self/projectmenu")
local Settings = require("./settings")
local Computer = require("./computer")

local S, M = T.size, T.motion
local Panel = {}

Panel.width = ui.persist("panel_width", S.panel)
Header.openSettings = Settings.show
Composer.openSettings = Settings.show
Loadouts.openSettings = Settings.show
ProjectMenu.openSettings = Settings.show

function Panel.commands()
	ui.command { id = "toggle_panel", title = "Toggle Agent Panel", menu = "View", key = "cmd+e", reserved = true, run = function()
		H.act("toggle_panel")
	end }
	ui.command { id = "new_chat", title = "New Chat", menu = "File", key = "cmd+shift+e", reserved = true, run = function()
		Header.newChat()
		ui.after(50, Focus.guard(Composer.focus))
	end }
	ui.command { id = "stop_agent", title = "Stop Agent", menu = "View", key = "cmd+.", run = function()
		H.act("stop_agent")
	end }
	ui.command { id = "take_over", title = "Take Over From Agent", menu = "View", run = function()
		H.act("take_over")
	end }
	ui.command { id = "hand_back", title = "Hand Back to Agent", menu = "View", run = function()
		H.act("hand_back", nil)
	end }
	ui.command { id = "summarize_page", title = "Summarize Page", menu = "View", run = function()
		H.act("summarize_page")
	end }
	ui.command { id = "settings", title = "Settings…", menu = "App", key = "cmd+,", run = function()
		Settings.show()
	end }
	Loadouts.commands()
end

function Panel.content(): any
	return ui.column {
		grow = 1,
		h_full = true,
		min_w = 0,
		Header.view(),
		ui.show(function()
			return Projects.page:get() ~= 0
		end, Projects.view, function()
			return ui.column {
				grow = 1,
				min_h = 0,
				on_key = Control.key,
				Origin.view(),
				Strip.top(),
				Timeline.view(),
				ui.column { grow = 1, min_h = 0, relative = true, Messages.view(), History.rail() },
				Page.summary(),
				Computer.panel(),
				Question.view(),
				Approval.view(),
				Control.pill(),
				Composer.view(),
			}
		end),
		Projects.dialog(),
	}
end

function Panel.view(limit: () -> number, overlay: () -> boolean): any
	local function width(): number
		return math.min(Panel.width:get(), limit())
	end
	return ui.presence(function()
		return if H.panel:get() then "open" else nil
	end, function()
		return ui.column {
			w = width,
			bg = function()
				return if overlay() or not H.panel:get() then T.color.window else T.color.clear
			end,
			hit = "target",
			h_full = true,
			shrink = 0,
			relative = true,
			Panel.content(),
			ui.show(function() return limit() > S.panel_min end, function()
				return Resize { value = Panel.width, min = S.panel_min, max = S.panel_max, default = S.panel,
					displayed = width, limit = limit }
			end),
		}
	end, {
		-- Also leave the row immediately on exit, as the sidebar regains its full width.
		absolute = function() return overlay() or not H.panel:get() end,
		right = 0,
		top = 0,
		h_full = true,
		enter = if M.reduced then nil else { opacity = { 0, 1 }, x = { 10, 0 }, duration = M.medium, ease = M.ease.out },
		exit = if M.reduced then nil else { opacity = { 1, 0 }, x = { 0, 6 }, duration = M.exit, ease = M.ease.exit },
	})
end

return Panel
