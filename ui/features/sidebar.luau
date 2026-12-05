--!strict
-- The vertical tab sidebar: the strip the traffic lights sit in (with back, forward and reload), the omnibox, a
-- New Tab row and the tabs. Rows animate in and out, and slide on a 520/30 spring when the list moves.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Orb = require("../kit/orb")
local Sh = require("../kit/shaders")
local H = require("../host")
local contract = require("../host/contract")
type Tab = contract.Tab

local C, S, M = T.color, T.size, T.motion
local Sidebar = {}

-- The omnibox field, so ⌘L and ⌘T can focus it.
Sidebar.omnibox = ui.ref()
function Sidebar.focusOmnibox()
	local el = Sidebar.omnibox:get()
	if el then
		el:focus()
		el:select_all()
	end
end

local function toolbar()
	local function active(): Tab?
		return H.active()
	end
	return ui.row {
		h = S.titlebar,
		window_drag = true,
		items = "center",
		gap = 2,
		pr = 8,
		-- Clear of the traffic lights.
		pl = function()
			local area = ui.window.titlebar_area:get()
			return if area then area.x + 4 else 78
		end,
		ui.div { grow = 1 },
		B.icon {
			icon = "back",
			tooltip = "Back",
			keys = "⌘[",
			disabled = function()
				local t = active()
				return not (t and t.can_back)
			end,
			on_click = function()
				H.act("back")
			end,
		},
		B.icon {
			icon = "forward",
			tooltip = "Forward",
			keys = "⌘]",
			disabled = function()
				local t = active()
				return not (t and t.can_forward)
			end,
			on_click = function()
				H.act("forward")
			end,
		},
		ui.switch(function()
			local t = active()
			return if t and t.loading then "stop" else "reload"
		end, {
			stop = B.icon { icon = "stop", tooltip = "Stop", on_click = function()
				H.act("stop")
			end },
			reload = B.icon { icon = "reload", tooltip = "Reload", keys = "⌘R", on_click = function()
				H.act("reload")
			end },
		}),
	}
end

local function omnibox()
	local text = ui.state("omnibox_text", "")
	local focused = ui.state("omnibox_focused", false)
	-- Follow the active tab's URL while the field isn't being edited; switching tabs always shows the new one's.
	local shownTab: number? = nil
	ui.effect(function()
		local t = H.active()
		local id, url = if t then t.id else nil, if t then t.url else ""
		if id ~= shownTab or not focused:peek() then
			shownTab = id
			text:set(url)
		end
	end)
	return ui.row {
		mx = 8,
		h = S.field,
		px = 10,
		gap = 8,
		items = "center",
		rounded = T.radius.md,
		bg = ui.tween(focused, { from = C.field, to = C.raised, duration = M.fast, ease = M.ease.out }),
		border = 1,
		border_color = ui.tween(focused, { from = C.clear, to = C.accent, duration = M.base, ease = M.ease.out }),
		color = C.text_muted,
		Icons.icon("search", 14),
		ui.input {
			ref = Sidebar.omnibox,
			label = "Address and search",
			value = text,
			placeholder = "Search or enter address",
			placeholder_color = C.text_muted,
			select_on_focus = true,
			grow = 1,
			h = S.field - 2,
			px = 0,
			py = 0,
			bg = C.clear,
			border = 0,
			color = C.text,
			text_size = T.type.body.size,
			caret_color = C.accent,
			focus = { border = 0 },
			on_focus = function()
				focused:set(true)
			end,
			on_blur = function()
				focused:set(false)
				local t = H.active()
				text:set(if t then t.url else "")
			end,
			on_key = function(e)
				if e.key == "Enter" then
					local typed = text:peek()
					if typed ~= "" then
						focused:set(false)
						H.act("navigate", typed)
					end
					return true
				elseif e.key == "Escape" then
					H.act("focus_page")
					return true
				end
				return false
			end,
		},
	}
end

local function favicon(tab: () -> Tab?)
	local hasIcon = ui.computed(function()
		local t = tab()
		return t ~= nil and t.favicon ~= nil
	end)
	local loading = ui.computed(function()
		local t = tab()
		return t ~= nil and t.loading
	end)
	return ui.div {
		w = S.icon,
		h = S.icon,
		shrink = 0,
		items = "center",
		justify = "center",
		color = C.text_muted,
		opacity = ui.tween(loading, { from = 1, to = 0.45, duration = M.base }),
		ui.show(
			hasIcon,
			function()
				return ui.image {
					src = function()
						local t = tab()
						return if t then t.favicon or "" else ""
					end,
					w = S.icon,
					h = S.icon,
					rounded = 3,
				}
			end,
			function()
				return Icons.icon("globe", 14)
			end
		),
	}
end

local function tabRow(id: number)
	local function tab(): Tab?
		return H.tab(id)
	end
	local hovered = ui.use_state(false)
	local active = ui.computed(function()
		local t = tab()
		return t ~= nil and t.active
	end)
	local closeShown = ui.computed(function()
		return hovered:get() or active:get()
	end)
	local loading = ui.computed(function()
		local t = tab()
		return t ~= nil and t.loading
	end)
	return B.pressable {
		press_scale = 1, -- rows select on press, they don't squish
		h = S.row,
		mx = 8,
		pl = 10,
		pr = 4,
		gap = 9,
		relative = true,
		rounded = T.radius.md,
		hover = { bg = C.raised },
		-- The selection slides to the row that takes it (layout_id hands its box over).
		ui.show(active, function()
			return ui.div {
				absolute = true,
				left = 0,
				top = 0,
				right = 0,
				bottom = 0,
				rounded = T.radius.md,
				bg = C.selected,
				layout_id = "tab_selection",
			}
		end),
		-- A dithered wash sweeps the row while its page loads.
		ui.show(loading, function()
			return ui.div(Sh.fill({
				absolute = true,
				left = 0,
				top = 0,
				right = 0,
				bottom = 0,
				rounded = T.radius.md,
				pointer_events = false,
			}, Sh.recipe.loading, C.text, 0.14))
		end),
		on_hover = function(inside: boolean)
			hovered:set(inside)
		end,
		on_press = function()
			H.act("select_tab", id)
		end,
		favicon(tab),
		ui.text {
			function()
				local t = tab()
				return if t then t.title else ""
			end,
			grow = 1,
			truncate = true,
			text_size = T.type.body.size,
			color = ui.tween(active, { from = C.text_secondary, to = C.text, duration = M.fast }),
		},
		ui.div {
			opacity = ui.tween(closeShown, { from = 0, to = 1, duration = M.fast, ease = M.ease.out }),
			B.icon {
				icon = "close",
				tooltip = "Close Tab",
				keys = "⌘W",
				on_click = function()
					H.act("close_tab", id)
				end,
			},
		},
	}
end

local function newTabRow()
	return B.pressable {
		h = S.row,
		mx = 8,
		pl = 10,
		gap = 9,
		rounded = T.radius.md,
		color = C.text_muted,
		hover = { bg = C.raised, color = C.text_secondary },
		on_click = function()
			H.act("new_tab")
			Sidebar.focusOmnibox()
		end,
		Icons.icon("plus", 15),
		ui.text { "New Tab", text_size = T.type.body.size },
	}
end

-- The agent button at the sidebar's foot: the status orb, and the panel's shortcut.
local function agentRow()
	return B.pressable {
		h = 34,
		mx = 8,
		mb = 8,
		pl = 9,
		pr = 10,
		gap = 9,
		rounded = T.radius.md,
		color = C.text_secondary,
		hover = { bg = C.raised, color = C.text },
		bg = ui.tween(H.panel, { from = C.clear, to = C.raised, duration = M.base, ease = M.ease.out }),
		on_click = function()
			H.act("toggle_panel")
		end,
		Orb { status = H.status, size = 16 },
		ui.text {
			function()
				local chat = H.chat:get()
				return if chat and chat.title ~= "New chat" then chat.title else "Agent"
			end,
			grow = 1,
			truncate = true,
		},
		ui.text { "⌘E", color = C.text_muted, text_size = T.type.small.size },
	}
end

function Sidebar.view(): any
	return ui.column {
		w = S.sidebar,
		shrink = 0,
		h_full = true,
		gap = 6,
		toolbar(),
		omnibox(),
		ui.div { h = 4 },
		newTabRow(),
		ui.scroll {
			grow = 1,
			ui.each(H.tabIds, tabRow, {
				key = function(id: number)
					return id
				end,
				gap = 2,
				pb = 8,
				animate = { spring = T.spring() },
				enter = { opacity = { 0, 1 }, x = { -8, 0 }, duration = M.medium, ease = M.ease.enter },
				exit = { opacity = { 1, 0 }, scale = { 1, 0.96 }, duration = M.exit, ease = M.ease.exit },
			}),
		},
		agentRow(),
	}
end

return Sidebar
