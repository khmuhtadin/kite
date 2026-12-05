--!strict
-- The vertical tab sidebar: the strip the traffic lights sit in (hide, back, forward, reload), the omnibox, a New Tab
-- row and the tabs. Rows animate in and out, and slide on a spring when the list moves. The active tab carries Kite's
-- dithered orange glow; a loading one, the kite tail sweeping across it.
--
-- ⌘S hides it (`kite.sidebar`): the page takes the full width as the sidebar folds away, and resting the pointer on
-- the window's left edge peeks it back in, over the page.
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

-- Peeking: shown over the page while hidden, as the pointer rests on the left edge (or ⌘L asks for the omnibox).
Sidebar.peek = ui.state("sidebar_peek", false)

function Sidebar.toggle()
	Sidebar.peek:set(false)
	H.act("toggle_sidebar")
end

-- The omnibox field, so ⌘L and ⌘T can focus it.
Sidebar.omnibox = ui.ref()
function Sidebar.focusOmnibox()
	if not H.sidebar:peek() then
		Sidebar.peek:set(true)
	end
	local el = Sidebar.omnibox:get()
	if el then
		el:focus()
		el:select_all()
	end
end

-- Back, forward and reload (stop while loading); the sidebar's strip and the page's own while it's hidden.
function Sidebar.navButtons(): ...any
	local function active(): Tab?
		return H.active()
	end
	return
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
		})
end

function Sidebar.toggleButton(): any
	return B.icon {
		icon = "sidebar",
		tooltip = "Toggle sidebar",
		keys = "⌘S",
		on_click = Sidebar.toggle,
	}
end

-- Clear of the traffic lights.
function Sidebar.lightsInset(): number
	local area = ui.window.titlebar_area:get()
	return if area then area.x + 2 else 78
end

local function toolbar()
	return ui.row {
		h = S.titlebar,
		window_drag = true,
		items = "center",
		gap = 2,
		pr = 10,
		pl = Sidebar.lightsInset,
		Sidebar.toggleButton(),
		ui.div { grow = 1 },
		Sidebar.navButtons(),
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
			h = 46,
			px = 10,
			gap = 11,
			rounded = T.radius.sm,
			role = "option",
			label = s.title,
			bg = ui.tween(selected, { from = C.clear, to = C.selected, duration = M.fast, ease = M.ease.out }),
			hover = { bg = C.raised },
			on_press = function()
				go(s.url)
			end,
			ui.div {
				w = 26,
				h = 26,
				rounded = T.radius.sm,
				items = "center",
				justify = "center",
				bg = C.inset,
				color = if s.kind == "bookmark" then C.accent_text else C.text_muted,
				Icons.icon(if s.kind == "bookmark" then "star" else "clock", 14),
			},
			ui.column {
				grow = 1,
				min_w = 0,
				gap = 2,
				ui.text { s.title, truncate = true, text_size = T.type.body.size },
				ui.text { (string.gsub(s.url, "^https?://", "")), truncate = true, color = C.text_muted, text_size = T.type.small.size, font = T.font.mono },
			},
		}
	end
	return ui.show(shown, function()
		return ui.column(Menu.panel {
			mx = 10,
			p = 5,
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
		mx = 10,
		h = S.field,
		px = 12,
		gap = 9,
		items = "center",
		rounded = T.radius.md,
		bg = ui.tween(focused, { from = C.field, to = C.inset, duration = M.fast, ease = M.ease.out }),
		border = 1,
		border_color = ui.tween(focused, { from = C.line_subtle, to = C.accent, duration = M.base, ease = M.ease.out }),
		color = ui.tween(focused, { from = C.text_muted, to = C.accent_text, duration = M.base, ease = M.ease.out }),
		Icons.icon("search", 15),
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
		opacity = ui.tween(faded, { from = 1, to = 0.4, duration = M.base }),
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
					rounded = 4,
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
	-- The moon shows on a sleeping row until the pointer brings the close button.
	local moonShown = ui.computed(function()
		return sleeping:get() and not closeShown:get()
	end)
	return B.pressable {
		press_scale = 1, -- rows select on press, they don't squish
		h = S.row,
		mx = 10,
		pl = 11,
		pr = 4,
		gap = 10,
		relative = true,
		rounded = T.radius.md,
		hover = { bg = C.raised },
		-- The selection slides to the row that takes it (layout_id hands its box over): a lit fill, Kite's dithered
		-- orange glow from the left edge, and the notch.
		ui.show(active, function()
			return ui.div {
				absolute = true,
				left = 0,
				top = 0,
				right = 0,
				bottom = 0,
				rounded = T.radius.md,
				bg = C.selected,
				border = 1,
				border_color = C.line_subtle,
				overflow = "hidden",
				layout_id = "tab_selection",
				ui.div(Sh.fill({ absolute = true, left = 0, top = 0, bottom = 0, w = "70%" }, Sh.recipe.glow, C.accent, 0.34)),
				ui.div { absolute = true, left = 0, top = 9, bottom = 9, w = 3, rounded = 2, bg = C.accent },
			}
		end),
		-- The kite tail sweeps the row while its page loads.
		ui.show(loading, function()
			return ui.div(Sh.fill({
				absolute = true,
				left = 0,
				top = 0,
				right = 0,
				bottom = 0,
				rounded = T.radius.md,
				pointer_events = false,
			}, Sh.recipe.loading, C.accent, 0.2))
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
			weight = function()
				return if active:get() then 500 else 400
			end,
			color = ui.tween(active, { from = C.text_secondary, to = C.text, duration = M.fast }),
			opacity = ui.tween(sleeping, { from = 1, to = 0.5, duration = M.base }),
		},
		ui.div {
			relative = true,
			w = S.icon_button,
			h = S.icon_button,
			shrink = 0,
			ui.div {
				absolute = true,
				left = 0,
				top = 0,
				w = S.icon_button,
				h = S.icon_button,
				items = "center",
				justify = "center",
				color = C.text_faint,
				pointer_events = false,
				opacity = ui.tween(moonShown, { from = 0, to = 1, duration = M.fast, ease = M.ease.out }),
				Icons.icon("moon", 13),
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
		},
	}
end

local function newTabRow()
	return B.pressable {
		h = S.row,
		mx = 10,
		pl = 11,
		pr = 12,
		gap = 10,
		rounded = T.radius.md,
		color = C.text_muted,
		hover = { bg = C.raised, color = C.text },
		on_click = function()
			H.act("new_tab")
			Sidebar.focusOmnibox()
		end,
		ui.div { w = S.icon, items = "center", Icons.icon("plus", 16) },
		ui.text { "New Tab", grow = 1, text_size = T.type.body.size },
		ui.text { "⌘T", color = C.text_faint, text_size = T.type.small.size },
	}
end

-- The agent button at the sidebar's foot: the status orb, the open chat, and the panel's shortcut.
local function agentRow()
	return B.pressable {
		h = 44,
		mx = 10,
		mb = 10,
		pl = 10,
		pr = 12,
		gap = 10,
		rounded = T.radius.lg,
		color = C.text_secondary,
		border = 1,
		border_color = ui.tween(H.panel, { from = C.line_subtle, to = C.accent_line, duration = M.base, ease = M.ease.out }),
		hover = { bg = C.raised, color = C.text },
		bg = ui.tween(H.panel, { from = C.card, to = C.raised, duration = M.base, ease = M.ease.out }),
		on_click = function()
			H.act("toggle_panel")
		end,
		Orb { status = H.status, size = 20 },
		ui.text {
			function()
				local chat = H.chat:get()
				return if chat and chat.title ~= "New chat" then chat.title else "Agent"
			end,
			grow = 1,
			truncate = true,
			weight = 500,
		},
		ui.text { "⌘E", color = C.text_faint, text_size = T.type.small.size },
	}
end

-- The sidebar's content, as tall as its column.
function Sidebar.view(): any
	return ui.column {
		w = S.sidebar,
		shrink = 0,
		h_full = true,
		gap = 6,
		toolbar(),
		ui.column { gap = 4, omnibox() },
		ui.div { h = 6 },
		Tabtools.spaces(),
		newTabRow(),
		ui.text {
			"TABS",
			px = 21,
			pt = 10,
			pb = 4,
			color = C.text_faint,
			text_size = T.type.caps.size,
			weight = T.type.caps.weight,
			letter_spacing = 0.8,
		},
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

-- The pointer on the left edge or over the peeking sidebar; it goes a moment after the pointer leaves both.
local edgeHot, sidebarHot = false, false
local function hoverChanged()
	if edgeHot then
		Sidebar.peek:set(true)
	elseif not sidebarHot then
		ui.after(220, function()
			if not edgeHot and not sidebarHot then
				Sidebar.peek:set(false)
			end
		end)
	end
end

-- The sidebar in the window: a spacer whose width folds between the sidebar's and nothing (the page reflows with
-- it, the web view included), and the sidebar itself over it, sliding out as it hides. Hidden, a thin zone on the
-- left edge peeks it in over the page, lifted on the overlay shadow. Returns the spacer, the edge and the sidebar:
-- put the spacer first in the window's row and the other two last.
function Sidebar.dock(): (any, any, any)
	local hidden = ui.computed(function()
		return not H.sidebar:get()
	end)
	local shown = ui.computed(function()
		return H.sidebar:get() or Sidebar.peek:get()
	end)
	local spacer = ui.div {
		w = ui.tween(H.sidebar, { from = 0, to = S.sidebar, duration = M.sidebar, ease = M.ease.move }),
		shrink = 0,
		h_full = true,
	}
	local edge = ui.show(hidden, function()
		return ui.div {
			absolute = true,
			left = 0,
			top = S.titlebar,
			bottom = 0,
			w = S.edge,
			z = 4,
			on_hover = function(inside: boolean)
				edgeHot = inside
				hoverChanged()
			end,
		}
	end)
	local sidebar = ui.column {
		absolute = true,
		left = 0,
		top = 0,
		bottom = 0,
		w = S.sidebar,
		z = 5,
		hit = "target",
		x = ui.tween(shown, { from = -S.sidebar - 32, to = 0, duration = M.sidebar, ease = M.ease.enter }),
		bg = C.window,
		border_sides = { 0, 1, 0, 0 },
		border_color = ui.tween(hidden, { from = C.clear, to = C.line, duration = M.base }),
		shadow = function()
			return if H.sidebar:get() then false else T.shadow.overlay
		end,
		on_hover = function(inside: boolean)
			sidebarHot = inside
			hoverChanged()
		end,
		Sidebar.view(),
	}
	return spacer, edge, sidebar
end

return Sidebar
