--!strict
-- The vertical tab sidebar: the strip the traffic lights sit in (with back, forward and reload), the omnibox, a
-- New Tab row and the tabs. Rows animate in and out, and slide on a 520/30 spring when the list moves.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Orb = require("../kit/orb")
local Sh = require("../kit/shaders")
local Menu = require("../kit/menu")
local Tabtools = require("./tabtools")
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

-- The active tab's URL, untracked.
local function activeUrl(): string
	for _, t in H.tabs:peek() do
		if t.active then
			return t.url
		end
	end
	return ""
end

-- Suggestions under the omnibox while typing (bookmarks and history, `kite.suggestions`); `sel` is the highlighted
-- row (0: none, Enter goes to what was typed).
local function suggestions(shown: any, sel: any, go: (url: string) -> ())
	local function row(s: any, i: number): any
		local selected = ui.computed(function()
			return sel:get() == i
		end)
		return B.pressable {
			press_scale = 1,
			h = 40,
			px = 8,
			gap = 9,
			rounded = T.radius.sm,
			role = "option",
			label = s.title,
			bg = ui.tween(selected, { from = C.clear, to = C.selected, duration = M.fast, ease = M.ease.out }),
			hover = { bg = C.raised },
			on_press = function()
				go(s.url)
			end,
			ui.div { color = C.text_muted, Icons.icon(if s.kind == "bookmark" then "star" else "clock", 14) },
			ui.column {
				grow = 1,
				min_w = 0,
				gap = 1,
				ui.text { s.title, truncate = true, text_size = T.type.body.size },
				ui.text { (string.gsub(s.url, "^https?://", "")), truncate = true, color = C.text_muted, text_size = T.type.small.size },
			},
		}
	end
	return ui.show(shown, function()
		return ui.column(Menu.panel {
			mx = 8,
			p = 4,
			gap = 0,
			role = "listbox",
			ui.each(H.suggestions, row, {
				key = function(s: any)
					return s.url
				end,
				enter = { opacity = { 0, 1 }, duration = M.fast, ease = M.ease.out },
				exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
			}),
		})
	end)
end

local function omnibox()
	local text = ui.state("omnibox_text", "")
	local focused = ui.state("omnibox_focused", false)
	local sel = ui.state("omnibox_sel", 0)
	local shown = ui.state("omnibox_suggest", false)
	-- Ask for suggestions as the text changes while editing (not when it follows the tab's URL).
	ui.effect(function()
		local typed = text:get()
		sel:set(0)
		H.act("suggest", if focused:peek() and typed ~= activeUrl() then typed else "")
	end)
	ui.effect(function()
		local any = #H.suggestions:get() > 0
		if any and focused:peek() then
			shown:set(true)
		elseif not any then
			shown:set(false)
		end
	end)
	local function go(url: string)
		focused:set(false)
		shown:set(false)
		H.act("navigate", url)
	end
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
				text:set(activeUrl())
				-- After a press on a suggestion lands.
				ui.after(150, function()
					shown:set(false)
				end)
			end,
			on_key = function(e)
				local n = #H.suggestions:peek()
				if e.key == "ArrowDown" and shown:peek() then
					sel:set(math.min(sel:peek() + 1, n))
					return true
				elseif e.key == "ArrowUp" and shown:peek() then
					sel:set(math.max(sel:peek() - 1, 0))
					return true
				elseif e.key == "Enter" then
					local pick = H.suggestions:peek()[sel:peek()]
					local typed = text:peek()
					if shown:peek() and pick then
						go(pick.url)
					elseif typed ~= "" then
						go(typed)
					end
					return true
				elseif e.key == "Escape" then
					if shown:peek() then
						shown:set(false)
					else
						H.act("focus_page")
					end
					return true
				end
				return false
			end,
		},
	}, suggestions(shown, sel, go)
end

local function favicon(tab: () -> Tab?)
	local hasIcon = ui.computed(function()
		local t = tab()
		return t ~= nil and t.favicon ~= nil
	end)
	-- Faded while loading, and while the tab sleeps.
	local faded = ui.computed(function()
		local t = tab()
		return t ~= nil and (t.loading or t.sleeping)
	end)
	return ui.div {
		w = S.icon,
		h = S.icon,
		shrink = 0,
		items = "center",
		justify = "center",
		color = C.text_muted,
		opacity = ui.tween(faded, { from = 1, to = 0.45, duration = M.base }),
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
	local sleeping = ui.computed(function()
		local t = tab()
		return t ~= nil and t.sleeping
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
		context_menu = function()
			return Tabtools.tabMenu(id)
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
			opacity = ui.tween(sleeping, { from = 1, to = 0.5, duration = M.base }),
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
		ui.column { gap = 4, omnibox() },
		ui.div { h = 4 },
		Tabtools.spaces(),
		newTabRow(),
		ui.scroll {
			grow = 1,
			ui.each(H.rows, Tabtools.row(tabRow), {
				key = function(id: any)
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
