--!strict
-- One window-wide title row holds navigation and the address, independent of the vertical tab sidebar.
-- The tabs animate in and out and slide on a spring as the list moves; the active row has an accent bar.
--
-- ⌘S hides it (`kite.sidebar`): the page takes the full width as the sidebar folds away, and resting the pointer on
-- the window's left edge peeks it back in, over the page. Its right edge drags to resize it (`kite.sidebar_width`,
-- 160–480 points, kept; a double click puts the default back), and the page follows. Dragged under 120 it slides
-- off and fades, and let go there it folds away as ⌘S does (⌘S, or dragging the peeked sidebar's edge out, brings
-- it back at its width); let go between 120 and 160, it springs back to 160. Under 200 it goes compact: rows keep
-- their × for the pointer, Tidy waits in the space's menu.
--
-- Top to bottom: pinned tabs, Bookmarks, recent agent chats, Tidy, New Tab and the space's tabs,
-- and the foot (downloads, the space's name with its menu).
local T = require("../kit/tokens")
local Focus = require("../kit/focus")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Logos = require("../kit/logos")
local Menu = require("../kit/menu")
local Tabtools = require("./tabtools")
local Pages = require("./pages")
local Profiles = require("./profiles")
local Activity = require("./activity")
local Bookmarks = require("./bookmarks")
local Working = require("./working")
local Extensions = require("./extensions")
local Settings = require("./settings")
local Header = require("./agent/header")
local Resize = require("../kit/resize")
local Tip = require("../kit/tooltip")
local H = require("../host")
local contract = require("../host/contract")
type Tab = contract.Tab

local C, S, M = T.color, T.size, T.motion
local PAD = Tabtools.PAD
local GAP = 16 -- between sections
local ROW_INSET, TITLE_GAP = 10, 10
local BADGE, KEEP_ICON, AGENT_LABEL = 18, 24, 56
local BUTTON_GAP = 3 -- keep adjacent hover targets distinct, including the title bar buttons

-- Centre the last control as far from the right edge as the favicon is from the left.
local function tailInset(): number
	return ROW_INSET + (S.icon - S.icon_button) / 2
end

local function rowGap(): number
	return if S.tab_row > 36 then 5 else 3
end
local Sidebar = {}

-- Peeking: shown over the page while hidden, as the pointer rests on the left edge.
Sidebar.peek = ui.state("sidebar_peek", false)
local edgeHot, sidebarHot = false, false
local omniboxFocused = ui.state("omnibox_focused", false)
local omniboxText = ui.state("omnibox_text", "")
local omniboxSel = ui.state("omnibox_sel", 0)
local omniboxShown = ui.state("omnibox_suggest", false)
local locked = ui.computed(Pages.privateLocked)
local cancelHide: (() -> ())? = nil

-- The width: the drag's while one goes on (never under the minimum: narrower, the sidebar slides off instead),
-- else `kite.sidebar_width` (tracked).
local dragging = ui.state("sidebar_dragging", false)
local dragWidth = ui.state("sidebar_drag_width", S.sidebar)
-- The shell supplies the current constraints; standalone gallery scenes have none.
Sidebar.limit = function(): number return S.sidebar_max end
Sidebar.floating = function(): boolean return false end
function Sidebar.docked(): boolean
	return H.sidebar:get() and not Sidebar.floating()
end

function Sidebar.width(): number
	local want = if dragging:get() then math.max(dragWidth:get(), S.sidebar_min) else H.sidebar_width:get()
	return math.min(want, Sidebar.limit())
end
Tabtools.sidebarWidth = Sidebar.width

-- Compact: rows drop their hints and keep × for the pointer.
local NARROW = 200
function Sidebar.narrow(): boolean
	return Sidebar.width() < NARROW
end

-- Dragged under the collapse threshold: let go, it folds away (`Sidebar.collapsing` is the gallery's handle).
local collapsing = ui.computed(function()
	return dragging:get() and dragWidth:get() < S.sidebar_collapse
end)
Sidebar.dragging, Sidebar.dragWidth = dragging, dragWidth

-- Only one delayed hide can be pending. Editing the top address never pins the sidebar.
local function hoverChanged()
	if cancelHide then
		cancelHide()
		cancelHide = nil
	end
	if edgeHot then
		Sidebar.peek:set(true)
	elseif Sidebar.peek:peek() and not sidebarHot then
		cancelHide = ui.after(220, function()
			cancelHide = nil
			if not edgeHot and not sidebarHot and not dragging:peek() then
				Sidebar.peek:set(false)
			end
		end)
	end
end

-- The page eases horizontally only. Keep CEF at the wider size during the slide.
local function toggle(preference: boolean?)
	edgeHot, sidebarHot = false, false
	if Sidebar.floating() and not preference then
		if cancelHide then
			cancelHide()
			cancelHide = nil
		end
		Sidebar.peek:set(not Sidebar.peek:peek())
		return
	end
	Sidebar.peek:set(false)
	hoverChanged()
	if not M.reduced and not Sidebar.floating() then
		local hiding = H.sidebar:peek()
		H.act("hold_pages", { w = if hiding then Sidebar.width() - S.gap else 0 })
	end
	H.act("toggle_sidebar")
end

-- Shared by the search palette and Appearance without a settings/sidebar import cycle.
Tabtools.toggleSidebar = toggle
function Sidebar.toggle()
	toggle(false)
end

-- ⌘D: bookmark the page.
function Sidebar.commands()
	Bookmarks.commands()
end

-- ⌘L focuses the same mounted field, without opening a hidden sidebar.
Sidebar.omnibox = ui.ref()
function Sidebar.focusOmnibox()
	if locked:peek() then return end
	local el = Sidebar.omnibox:get()
	if el then
		Focus.claim()
		el:focus()
		el:select_all()
	end
end

-- Back, forward and reload (stop while loading).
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

-- The strip's ⋯ when it's too narrow for back, forward and reload.
local moreOpen = ui.state("sidebar_more_open", false)
Sidebar.moreOpen = moreOpen
local function moreMenu(): any
	return Menu.menu {
		open = moreOpen,
		label = "More",
		w = 216,
		placement = { side = "bottom", align = "start", offset = 6 },
		anchor = B.icon { icon = "dots", tooltip = "More", on_click = function()
			moreOpen:set(not moreOpen:peek())
		end },
		build = function()
			local t = H.active()
			return ui.column {
				Menu.item { label = "Back", icon = "back", shortcut = "⌘[", disabled = not (t and t.can_back), on_click = function()
					H.act("back")
				end },
				Menu.item { label = "Forward", icon = "forward", shortcut = "⌘]", disabled = not (t and t.can_forward),
					on_click = function()
						H.act("forward")
					end },
				Menu.item { label = "Reload", icon = "reload", shortcut = "⌘R", on_click = function()
					H.act("reload")
				end },
			}
		end,
	}
end

-- The active tab's URL, untracked ("" on a new tab: the field shows its placeholder).
local function activeUrl(): string
	if locked:peek() then return "" end
	for _, t in H.tabs:peek() do
		if t.active and t.url ~= "about:blank" then
			return t.url
		end
	end
	return ""
end

-- The address as the omnibox shows it at rest: no scheme, no "www.", no trailing slash (unless Settings › Appearance
-- › Show full URL).
local function display(url: string): string
	if H.appearance:get().full_url then
		return url
	end
	local s = string.gsub(url, "^https?://", "")
	s = string.gsub(s, "^www%.", "")
	return (string.gsub(s, "/$", ""))
end

-- Suggestions under the omnibox while typing (bookmarks and history, `kite.suggestions`); `sel` is the highlighted
-- row (0: none, Enter goes to what was typed).
local function suggestions(shown: any, sel: any, go: (url: string) -> (), viewport: any)
	local rowHeight = 46
	local listHeight = ui.use_state(0)
	local function row(s: any): any
		local ref = ui.ref()
		local selected = ui.computed(function()
			local item = H.suggestions:get()[sel:get()]
			return item ~= nil and item.url == s.url
		end)
		ui.effect(function()
			if selected:get() and listHeight:get() > 0 then
				-- After the new scroll bounds settle, including a live zoom change.
				ui.after(1, function()
					local el = ref:get()
					if el and selected:peek() then
						el:scroll_into_view({ block = "nearest", animate = false })
					end
				end)
			end
		end)
		return B.pressable {
			ref = ref,
			press_scale = 1,
			shrink = 0,
			h = rowHeight,
			px = 10,
			gap = 11,
			rounded = T.radius.sm,
			role = "option",
			label = s.title,
			checked = selected,
			bg = ui.tween(selected, { from = C.clear, to = C.selected, duration = M.fast, ease = M.ease.out }),
			hover = { bg = C.raised },
			on_press = function()
				go(s.url)
			end,
			ui.div {
				w = 28,
				h = 28,
				rounded = T.radius.sm,
				items = "center",
				justify = "center",
				bg = C.field,
				color = if s.kind == "bookmark" then C.accent_text else C.text_muted,
				Icons.icon(if s.kind == "bookmark" then "star" else "clock", 14),
			},
			ui.column {
				grow = 1,
				min_w = 0,
				gap = 2,
				ui.text { s.title, truncate = true, text_size = T.type.body.size, weight = 600 },
				ui.text { (string.gsub(s.url, "^https?://", "")), truncate = true, color = C.text_muted, text_size = T.type.small.size },
			},
		}
	end
	return ui.show(shown, function()
		return ui.column(Menu.panel {
			-- Sibling of the field, out of flow. Results overlay the web view;
			-- typing never resizes it or moves the first row in the sidebar.
			absolute = true,
			top = S.titlebar + 2,
			left = 0,
			right = 0,
			z = 8,
			p = 8,
			gap = 0,
			role = "listbox",
			ui.scroll {
				-- Actual logical height after UI zoom. Leave room for the offset,
				-- panel padding and hairlines, and an eight-point bottom margin.
				h = function()
					return math.min(rowHeight * #H.suggestions:get(), math.max(0, viewport:get() - S.titlebar - 28))
				end,
				on_resize = function(size: any)
					listHeight:set(size.h)
				end,
				ui.each(H.suggestions, row, {
					key = function(s: any)
						return s.url
					end,
				}),
			},
		})
	end)
end

local function omnibox(viewport: any)
	local width = ui.use_state(360)
	local text, focused, sel, shown = omniboxText, omniboxFocused, omniboxSel, omniboxShown
	-- Ask for suggestions as the text changes while editing (not when it follows the tab's URL).
	ui.effect(function()
		local typed = text:get()
		if locked:get() then return end
		sel:set(0)
		H.act("suggest", if focused:peek() and typed ~= activeUrl() then typed else "")
	end)
	ui.effect(function()
		local any = #H.suggestions:get() > 0
		if any and focused:peek() and not locked:peek() then
			shown:set(true)
		elseif not any then
			shown:set(false)
		end
	end)
	local function go(url: string)
		if locked:peek() then return end
		focused:set(false)
		shown:set(false)
		H.act("navigate", url)
	end
	-- Follow the active tab's URL while the field isn't being edited; switching tabs always shows the new one's.
	local shownTab: number? = nil
	ui.effect(function()
		if locked:get() then return end
		local t = H.active()
		local id, url = if t then t.id else nil, if t and t.url ~= "about:blank" then t.url else ""
		if id ~= shownTab or not focused:peek() then
			shownTab = id
			text:set(if focused:peek() then url else display(url))
		end
	end)
	-- Borderless, on the window ground. A subtle wash and accent caret mark keyboard focus.
	-- Dropping a tab over the address still adds the first pin when the grid is empty.
	local pinOver = ui.use_state(false)
	return ui.row {
		h = S.titlebar - 8,
		px = 10,
		gap = 10,
		items = "center",
		relative = true,
		rounded = T.radius.md,
		bg = if M.reduced then function()
			return if focused:get() then C.field else C.clear
		end else ui.tween(focused, { from = C.clear, to = C.field, duration = M.fast }),
		on_resize = function(size: any)
			width:set(size.w)
		end,
		color = C.text_muted,
		drop_when = function(p: any)
			return type(p) == "table" and p.tab ~= nil and #Tabtools.pinned:peek() == 0
		end,
		on_drag_over = function()
			Tabtools.leaveList()
			pinOver:set(true)
		end,
		on_drag_leave = function()
			pinOver:set(false)
		end,
		on_drop = function(p: any)
			pinOver:set(false)
			H.act("pin_tab", { id = p.tab, pinned = true })
		end,
		ui.show(pinOver, function()
			return ui.row {
				absolute = true,
				left = 0,
				top = 0,
				right = 0,
				bottom = 0,
				z = 1,
				gap = 8,
				items = "center",
				justify = "center",
				rounded = T.radius.md,
				bg = C.window,
				border = 1.5,
				border_color = C.accent,
				color = C.text,
				pointer_events = false,
				Icons.icon("pin", 14),
				ui.text { "Pin tab", text_size = T.type.label.size, weight = T.type.label.weight },
			}
		end),
		-- The page's icon (the glass on a new tab, the lock chip on a private one).
		ui.show(Pages.activePrivate, function()
			-- Keep the editor usable at minimum window width and high UI zoom.
			return ui.show(function()
				return width:get() < 420
			end, function()
				return ui.div(Tip.add({
					role = "img", w = 14, h = 14, shrink = 0,
					Icons.icon("lock", 14),
				}, "Private browsing"))
			end, Pages.privateChip)
		end, function()
			return ui.switch(function()
				local t = H.active()
				return if t and string.match(t.url, "^https?://") then tostring(t.id) else "search"
			end, {
				search = function()
					return Icons.icon("search", 14)
				end,
			}, function(key: string)
				return Tabtools.favicon(tonumber(key) :: number, 14)
			end)
		end),
		ui.input {
			ref = Sidebar.omnibox,
			label = "Address and search",
			value = text,
			placeholder = "Search or URL",
			placeholder_color = C.text_muted,
			select_on_focus = true,
			grow = 1,
			min_w = 0,
			h = S.titlebar - 8,
			px = 0,
			py = 0,
			bg = C.clear,
			border = 0,
			color = C.text,
			text_size = T.type.body.size,
			caret_color = C.accent,
			focus = { border = 0 },
			on_press = Focus.claim,
			on_focus = function()
				if locked:peek() then return end
				Focus.claim()
				focused:set(true)
				text:set(activeUrl())
				local el = Sidebar.omnibox:get()
				if el then
					el:select_all()
				end
			end,
			on_blur = function()
				focused:set(false)
				text:set(display(activeUrl()))
				-- A suggestion press can finish, but don't dismiss a freshly refocused list.
				ui.after(150, function()
					if not focused:peek() then
						shown:set(false)
					end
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
		-- Adapt to the actual field, not the sidebar's saved width (including UI zoom).
		ui.show(function()
			return width:get() >= 300
		end, Pages.chips),
		-- The star and the site controls, the last glyph on the field's padding.
		ui.row { shrink = 0, mx = -5, gap = BUTTON_GAP, items = "center",
		-- The star: bookmark the page (⌘D), or remove its bookmark.
		ui.show(function()
			local t = H.active()
			return t ~= nil and string.match(t.url, "^https?://") ~= nil and width:get() >= 220
		end, function()
			return B.pressable(Tip.add({
				w = 22,
				h = 22,
				shrink = 0,
				justify = "center",
				rounded = T.radius.xs,
				color = function()
					return if Bookmarks.marked() then C.accent_text else C.text_muted
				end,
				hover = { bg = C.field },
				on_click = function()
					H.act("toggle_bookmark")
				end,
				ui.switch(function()
					return if Bookmarks.marked() then "on" else "off"
				end, {
					on = function()
						return Icons.icon("star_fill", 13)
					end,
					off = function()
						return Icons.icon("star", 13)
					end,
				}),
			}, "Bookmark this page", "⌘D"))
		end),
		-- Site controls: the page's actions, its permissions and blockers, the extensions.
		Extensions.button(B.pressable(Tip.add({
			w = 22,
			h = 22,
			shrink = 0,
			justify = "center",
			rounded = T.radius.xs,
			color = C.text_muted,
			hover = { bg = C.field, color = C.text },
			on_click = Extensions.toggle,
			Icons.icon("sliders", 13),
		}, "Site controls"))),
		},
	}, suggestions(shown, sel, go, viewport)
end

-- A single fixed-height row across the window, above both side panels. Empty parts are drag
-- handles. Reserve the same trailing space when Activity lives in the open sidebar, so neither
-- the text nor the controls shift when the sidebar folds.
function Sidebar.toolbar(viewport: any): any
	local width = ui.use_state(640)
	-- A private lock removes the editor, including its accessible value and popovers.
	-- Clear retained state too; unlocking must derive fresh text from the active tab.
	ui.effect(function()
		if locked:get() then
			omniboxFocused:set(false)
			omniboxText:set("")
			omniboxShown:set(false)
			omniboxSel:set(0)
			moreOpen:set(false)
			Extensions.open:set(false)
			Pages.closeAddressMenus()
			H.act("suggest", "")
		end
	end)
	return ui.row {
		w_full = true,
		h = S.titlebar,
		shrink = 0,
		window_drag = true,
		items = "center",
		relative = true,
		z = 7,
		pl = Sidebar.lightsInset,
		pr = 8,
		gap = 6,
		on_resize = function(size: any)
			width:set(size.w)
		end,
		-- Folding must not throw away an unfinished address or move Home's caret.
		ui.row { focus_on_press = false, shrink = 0, Sidebar.toggleButton() },
		ui.show(locked, function()
			return ui.row {
				grow = 1,
				min_w = 0,
				items = "center",
				gap = 8,
				pl = 10,
				color = C.text_muted,
				Icons.icon("lock", 14),
				ui.text { "Private tabs locked", truncate = true },
			}
		end, function()
			return ui.row {
				grow = 1,
				min_w = 0,
				h_full = true,
				gap = 6,
				items = "center",
				ui.show(function()
					return not moreOpen:get() and width:get() - Sidebar.lightsInset() >= 460
				end, function()
					return ui.row { gap = BUTTON_GAP, items = "center", Sidebar.navButtons() }
				end, moreMenu),
				ui.column {
					grow = 1,
					basis = 0,
					min_w = 0,
					h_full = true,
					justify = "center",
					relative = true,
					omnibox(viewport),
				},
			}
		end),
		ui.row {
			w = 48,
			shrink = 0,
			justify = "center",
			items = "center",
			ui.show(function()
				return not Sidebar.docked()
			end, Activity.button),
		},
	}
end

-- An agent's tab's status colour: the accent while the agent works, green once it is done.
local function agentColor(tab: () -> Tab?): string
	local t = tab() :: any
	return if t and t.agent_done then C.done else C.working
end

-- A tab's icon in a row, a tile or a split cell: an accent ring while its page loads, dimmed while the tab sleeps.
-- `corner`: an agent's tab carries its status square on the icon's corner (a row shows it at its end instead).
local function favicon(tab: () -> Tab?, id: number, size: number, corner: boolean)
	local loading = ui.computed(function()
		local t = tab()
		return t ~= nil and t.loading
	end)
	local sleeping = ui.computed(function()
		local t = tab()
		return t ~= nil and t.sleeping
	end)
	return ui.div {
		w = size,
		h = size,
		shrink = 0,
		relative = true,
		items = "center",
		justify = "center",
		color = C.text_muted,
		ui.show(loading, function()
			-- The ring breathes while the page loads, and goes with it.
			local ref = ui.ref()
			return ui.div {
				ref = ref,
				w = size - 2,
				h = size - 2,
				rounded = T.radius.pill,
				border = 1.5,
				border_color = C.accent,
				on_mount = function()
					if not M.reduced then
						anime.animate(ref, { opacity = { 1, 0.3 }, duration = 600, loop = true, alternate = true, ease = M.ease.move })
					end
				end,
			}
		end, function()
			return ui.div {
				opacity = ui.tween(sleeping, { from = 1, to = 0.6, duration = M.base }),
				Tabtools.favicon(id, size),
			}
		end),
		ui.show(function()
			local t = tab() :: any
			return corner and t ~= nil and t.agent_chat ~= nil
		end, function()
			-- Further out on a split cell's small icon, or the square would cover it.
			local out = if size < S.icon then -7 else -4
			return ui.div {
				absolute = true,
				right = out,
				bottom = out,
				p = 1.5,
				bg = C.window,
				Tabtools.mark(function()
					return agentColor(tab)
				end),
			}
		end),
	}
end

-- The name of the agent whose chat opened a tab ("Claude Code"), tracked.
local function agentName(chat: number): string
	for _, c in H.chats:get() do
		if c.id == chat then
			local a = H.agent(c.agent)
			return if a then a.name else c.agent
		end
	end
	return "Agent"
end

-- A tab's hover card: its last picture, title and address.
local function previewCard(id: number): any
	local ref = ui.ref()
	return ui.column {
		ref = ref,
		w = 248,
		p = 6,
		gap = 6,
		rounded = T.radius.lg,
		bg = C.elevated,
		border = 1,
		border_color = C.line,
		shadow = T.shadow.raised,
		on_mount = function()
			if not M.reduced then
				anime.animate(ref, { opacity = { 0, 1 }, x = { -4, 0 }, duration = M.overlay_enter, ease = M.ease.out })
			end
		end,
		Tabtools.picture(id, { h = 132, rounded = T.radius.md }),
		ui.column {
			px = 6,
			pb = 4,
			gap = 2,
			ui.text { function()
				local t = H.tab(id)
				return if t then t.title else ""
			end, truncate = true, weight = 500, text_size = T.type.label.size },
			ui.text { function()
				local t = H.tab(id)
				return if t then Tabtools.host(t.url) else ""
			end, truncate = true, color = C.text_muted, text_size = T.type.small.size, font = T.font.mono },
		},
	}
end

-- A drag of a tab: what it carries and what follows the pointer.
local function hoverCard(id: number, props: { [string]: any }): { [string]: any }
	props.tooltip = previewCard(id)
	props.tooltip_delay = 700
	props.tooltip_placement = { side = "right", align = "start", offset = 14 }
	return props
end

-- What follows the pointer while a tab is dragged: the row itself, lifted off the list (a little larger, on a
-- shadow, see-through); its place in the list stays open where it would land.
local function liftedRow(id: number, w: number): any
	local ref = ui.ref()
	-- The tilt is on a wrapper: the row's own transform is the lift's scale.
	return ui.div { rotate = Tabtools.chipTilt, ui.row(Tabtools.lifted {
		ref = ref,
		w = w,
		h = S.tab_row,
		px = ROW_INSET,
		gap = TITLE_GAP,
		opacity = 0.92,
		on_mount = function()
			if not M.reduced then
				anime.animate(ref, { scale = { 1, 1.02 }, duration = M.base, ease = M.ease.out })
			end
		end,
		Tabtools.favicon(id, S.icon),
		ui.text { (H.tab(id) or { title = "" } :: any).title, grow = 1, min_w = 0, truncate = true, text_size = T.type.tab.size,
			weight = T.type.label.weight },
	}) }
end

-- A pinned tile lifted the same way.
local function liftedTile(id: number, w: number, h: number): any
	local ref = ui.ref()
	-- The tilt is on a wrapper: the row's own transform is the lift's scale.
	return ui.div { rotate = Tabtools.chipTilt, ui.row(Tabtools.lifted {
		ref = ref,
		w = w,
		h = h,
		justify = "center",
		opacity = 0.92,
		on_mount = function()
			if not M.reduced then
				anime.animate(ref, { scale = { 1, 1.04 }, duration = M.base, ease = M.ease.out })
			end
		end,
		Tabtools.favicon(id, S.icon),
	}) }
end

-- Let go over the pinned grid: the tab goes where the grid showed it (last: pinned at the end).
local function dropInGrid(tab: number)
	local at = Tabtools.pinPreview:peek()
	Tabtools.pinPreview:set(nil)
	if not at or at.tab ~= tab then
		return
	end
	if at.before ~= 0 then
		H.act("move_tab", { tab = tab, before = at.before })
		return
	end
	-- Last: after the last other tile (pin_tab leaves a pinned tab where it is).
	local last = nil
	for _, t in Tabtools.pinned:peek() do
		if t ~= tab then
			last = t
		end
	end
	if last then
		H.act("move_tab", { tab = tab, after = last })
	else
		H.act("pin_tab", { id = tab, pinned = true })
	end
end

-- A tab's drag (`props.drag_preview` builds what follows the pointer).
local function dragProps(id: number, props: { [string]: any }): { [string]: any }
	props.on_drag = function()
		Tabtools.dragging:set(id)
		return { tab = id }
	end
	-- Let go over its own open slot (not a drop target: the dragged row is see-through), it lands where the list or
	-- the grid shows it, as a drop on a row would.
	props.on_drag_end = function()
		Tabtools.dragging:set(nil)
		dropInGrid(id)
		Tabtools.dropInList(id)
		Tabtools.dropFolder:set(0)
		Tabtools.splitSide:set("")
	end
	return props
end

local function tabRow(id: number)
	local function tab(): Tab?
		return H.tab(id)
	end
	local hovered = ui.use_state(false)
	-- The split's row dragged over it: a line above.
	local dropping = ui.use_state(false)
	-- Dragged: its place stays open in the list, a slot (the lifted copy follows the pointer); let go, it settles
	-- back in.
	local ref = ui.ref()
	local lifted = ui.computed(function()
		return Tabtools.dragging:get() == id
	end)
	local wasLifted = false
	ui.effect(function()
		local now = lifted:get()
		if wasLifted and not now and not M.reduced then
			anime.animate(ref, { scale = { 1.02, 1 }, ease = T.reorderSpring() })
		end
		wasLifted = now
	end)
	-- In an agent group: the group row names the chat, so the row doesn't.
	local grouped = ui.computed(function()
		return Tabtools.agentGroup(id) ~= nil
	end)
	local active = ui.computed(function()
		local t = tab()
		return t ~= nil and t.active
	end)
	-- Compact, the active row's × waits for the pointer too, and its place goes to the title.
	local closeShown = ui.computed(function()
		return hovered:get() or (active:get() and not Sidebar.narrow())
	end)
	local sleeping = ui.computed(function()
		local t = tab()
		return t ~= nil and t.sleeping
	end)
	local private = ui.computed(function()
		return Pages.private(id)
	end)
	local agentChat = ui.computed(function(): number?
		local t = tab() :: any
		return if t then t.agent_chat else nil
	end)
	local function folder(): number?
		local t = tab() :: any
		return t and t.folder
	end
	-- Under a tab group's or an agent group's header the row carries the group's bar: its colour, else nil.
	local bar = ui.computed(function(): string?
		if grouped:get() then
			return C.accent
		end
		local g = Tabtools.group(folder())
		return if g then Tabtools.tint(g) else nil
	end)
	-- What the row's end shows while the close button doesn't: the moon on a sleeping tab, an agent's status square.
	local mark = ui.computed(function(): string
		local t = tab() :: any
		if not t then
			return "none"
		elseif t.sleeping then
			return "moon"
		elseif t.agent_chat ~= nil then
			return "agent"
		end
		return "none"
	end)
	-- What the row always shows, the close button or not: the lock on a private tab, the initial of a profile other
	-- than "default".
	local kept = ui.computed(function(): string
		local t = tab() :: any
		if private:get() then
			return "lock"
		elseif t and t.profile ~= nil and t.profile ~= "default" then
			return "profile"
		end
		return "none"
	end)
	-- Allow deep indentation only while a title, the smallest actions and both insets still fit.
	-- A subagent with a profile can otherwise push the close target outside a 160-point sidebar.
	local function chromeWidth(): number
		local badge = if kept:get() == "none" then 0 else BADGE + BUTTON_GAP
		return ROW_INSET + S.icon + TITLE_GAP + badge + BUTTON_GAP + S.icon_button + tailInset()
	end
	local function left(): number
		local indent = Tabtools.inset(id)
		if indent == 0 then
			return PAD
		end
		local action = if agentChat:get() then KEEP_ICON + BUTTON_GAP else 0
		local spare = Sidebar.width() - 2 * PAD - chromeWidth() - action - S.icon
		return PAD + math.clamp(spare, 0, indent)
	end
	local function rowWidth(): number
		return Sidebar.width() - PAD - left()
	end
	local function stroke(): number
		return if private:get() then 1 else 0
	end
	local function compactAction(): boolean
		return grouped:get() or Sidebar.narrow() or rowWidth() - chromeWidth() < AGENT_LABEL + BUTTON_GAP + 40
	end
	local function keep()
		H.act("take_tab", { tab = id })
	end
	-- Keep the newly active tab reachable when upper sections or a short window leave few rows.
	ui.effect(function()
		if active:get() and not Tabtools.dragging:peek() then
			local el = ref:get()
			if el then
				el:scroll_into_view({ block = "nearest", animate = false })
			end
		end
	end)
	-- The hover card is on the button, not on this row: a row with one doesn't slide as the list reorders.
	return ui.row {
		relative = true,
		pl = left,
		pr = PAD,
		ui.show(lifted, function()
			return Tabtools.slot { left = left, right = PAD, top = 0, bottom = 0 }
		end),
		B.pressable(hoverCard(id, dragProps(id, {
		ref = ref,
		opacity = ui.tween(lifted, { from = 1, to = 0, duration = M.fast, ease = M.ease.out }),
		drag_preview = function()
			return liftedRow(id, rowWidth())
		end,
		press_scale = 1, -- rows select on press, they don't squish
		-- Joining a split the row morphs into its cell in the split's row, and back (splitRow).
		layout_id = if M.reduced then nil else "tab_box" .. id,
		layout_duration = M.medium,
		layout_ease = M.ease.move,
		h = S.tab_row,
		w = rowWidth,
		-- A private tab's hairline is part of the inset, not extra padding.
		pl = function()
			return ROW_INSET - stroke()
		end,
		pr = function()
			return tailInset() - stroke()
		end,
		gap = BUTTON_GAP,
		relative = true,
		rounded = T.radius.md,
		-- A private tab: a card of its own, hairlined.
		bg = function()
			return if private:get() then C.elevated else C.clear
		end,
		border = stroke,
		border_color = C.line,
		hover = { bg = C.field },
		label = function()
			local t = tab() :: any
			if not t then
				return ""
			end
			local p = if t.profile and t.profile ~= "default" then H.profile(t.profile) else nil
			return if p then t.title .. " (" .. p.name .. ")" else t.title
		end,
		-- A group's bar at the start of its rows.
		ui.show(function()
			return bar:get() ~= nil
		end, function()
			return ui.div {
				absolute = true,
				left = 0,
				top = 9,
				bottom = 9,
				w = 3,
				rounded = 2,
				bg = function()
					return bar:get() or C.clear
				end,
			}
		end),
		-- The selection slides to the row that takes it (layout_id hands its box over): the lit fill on its shadow,
		-- and the accent bar at its start.
		ui.show(active, function()
			return ui.div {
				absolute = true,
				left = 0,
				top = 0,
				right = 0,
				bottom = 0,
				rounded = T.radius.md,
				bg = C.selected,
				shadow = T.shadow.row,
				layout_id = if M.reduced then nil else "tab_selection",
				ui.div { absolute = true, left = 0, top = 9, bottom = 9, w = 3, rounded = 2, bg = C.accent },
			}
		end),
		-- Where a dragged tab lands: a line above this row.
		ui.show(dropping, function()
			return ui.div { absolute = true, left = 6, right = 6, top = -2, h = 2, rounded = 1, bg = C.accent, pointer_events = false }
		end),
		on_hover = function(inside: boolean)
			hovered:set(inside)
		end,
		-- A click selects; a drag moves the tab and selects nothing.
		on_click = function()
			H.act("select_tab", id)
		end,
		on_aux_click = function()
			H.act("close_tab", id)
		end,
		context_menu = function()
			return Tabtools.tabMenu(id)
		end,
		-- A tab (itself too: the row under the pointer is the dragged one's once the others made room), or the
		-- split's row (all its tabs move).
		drop_when = function(p: any)
			return type(p) == "table" and (p.tab ~= nil or p.split == true)
		end,
		on_drag_over = function(p: any, e: any)
			if p.split then
				dropping:set(true)
			else
				Tabtools.dragOverRow(p.tab, id, e.local_y / e.h)
			end
		end,
		on_drag_leave = function()
			dropping:set(false)
		end,
		on_drop = function(p: any)
			dropping:set(false)
			if p.split then
				H.act("move_split", { before = id })
			else
				Tabtools.dropInList(p.tab)
			end
		end,
		favicon(tab, id, S.icon, false),
		ui.text {
			ml = TITLE_GAP - BUTTON_GAP,
			function()
				local t = tab()
				return if t then t.title else ""
			end,
			grow = 1,
			min_w = 0,
			truncate = true,
			text_size = T.type.tab.size,
			weight = function()
				return if active:get() then T.type.label.weight else T.type.tab.weight
			end,
			color = function()
				return if active:get() or hovered:get() then C.text else C.text_muted
			end,
			opacity = ui.tween(sleeping, { from = 1, to = 0.7, duration = M.base }),
		},
		-- The agent name and Keep share one slot. Group headers already name the agent.
		ui.show(function()
			return agentChat:get() ~= nil
		end, function()
			return ui.show(compactAction, function()
				return ui.row { w = KEEP_ICON, shrink = 0, ui.show(hovered, function()
					return B.button(Tip.add({
						icon = "hand", label = "Keep", size = "sm", w = KEEP_ICON, h = KEEP_ICON,
						px = 0, tone = "secondary", on_click = keep,
					}, "Keep"))
				end) }
			end, function()
				return ui.row { w = AGENT_LABEL, shrink = 0, justify = "end", ui.show(hovered, function()
					return B.button { "Keep", size = "sm", h = KEEP_ICON, px = 8, tone = "secondary", on_click = keep }
				end, function()
					return ui.text {
						function()
							local t = tab() :: any
							if not t or not t.agent_chat then
								return ""
							end
							return if t.agent_done then "Done" else agentName(t.agent_chat)
						end,
						max_w = AGENT_LABEL,
						truncate = true,
						color = function()
							local t = tab() :: any
							return if t and t.agent_done then C.done else C.text_muted
						end,
						text_size = T.type.small.size,
					}
				end) }
			end)
		end),
		ui.show(function()
			return kept:get() ~= "none"
		end, function()
			return ui.row {
				shrink = 0,
				w = BADGE,
				justify = "center",
				items = "center",
				color = C.text_muted,
				ui.switch(kept, {
					lock = function()
						return Icons.icon("lock", 12)
					end,
				}, function()
					return Profiles.mark(function()
						local t = tab() :: any
						return t and t.profile
					end, BADGE)
				end),
			}
		end),
		-- Keep the status and close on one axis. Only a plain compact title can borrow the idle slot.
		ui.show(function()
			return not Sidebar.narrow() or closeShown:get() or mark:get() ~= "none" or kept:get() ~= "none"
		end, function()
			return ui.div {
				relative = true,
				w = S.icon_button,
				h = S.icon_button,
				shrink = 0,
				ui.row {
					absolute = true,
					left = 0,
					top = 0,
					w = S.icon_button,
					h = S.icon_button,
					items = "center",
					justify = "center",
					color = C.text_muted,
					pointer_events = false,
					opacity = ui.tween(closeShown, { from = 1, to = 0, duration = M.fast, ease = M.ease.out }),
					ui.switch(mark, {
						moon = function()
							return ui.div { opacity = 0.7, Icons.icon("moon", 13) }
						end,
						agent = function()
							return Tabtools.mark(function()
								return agentColor(tab)
							end)
						end,
						none = function()
							return ui.div {}
						end,
					}),
				},
				ui.div {
					pointer_events = function()
						return closeShown:get()
					end,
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
		end),
	}))),
	}
end

-- One pane of the split's row: its icon and short title (the title goes when the cell is narrow), on glass; the
-- focused pane's is lit, with the accent stroke and its glow. A pin on a pinned tab. Its × closes the tab (a pinned
-- one only leaves the split); dragged out, the tab leaves the split and lands where it is dropped.
local SPLIT_GAP, SPLIT_HANDLE = 4, 16
local function splitCell(id: number, width: () -> number): any
	local function tab(): Tab?
		return H.tab(id)
	end
	local hovered = ui.use_state(false)
	local active = ui.computed(function()
		local t = tab()
		return t ~= nil and t.active
	end)
	local pinned = ui.computed(function()
		local t = tab()
		return t ~= nil and t.pinned
	end)
	local wide = ui.computed(function()
		return width() >= 64
	end)
	local function close()
		H.act(if pinned:peek() then "unsplit_tab" else "close_tab", id)
	end
	return B.pressable(hoverCard(id, {
		press_scale = 1,
		layout_id = if M.reduced then nil else "tab_box" .. id,
		layout_duration = M.medium,
		layout_ease = M.ease.move,
		w = width,
		h = S.tab_row,
		shrink = 0,
		px = function()
			if not wide:get() then
				return 0
			end
			return if #Tabtools.splitTabs:get() > 2 then 6 else 8
		end,
		gap = function()
			return if #Tabtools.splitTabs:get() > 2 then 5 else 6
		end,
		justify = function()
			return if wide:get() then "start" else "center"
		end,
		relative = true,
		rounded = T.radius.md,
		bg = C.field,
		hover = { bg = C.glass_hover },
		label = function()
			local t = tab()
			return if t then t.title else ""
		end,
		on_hover = function(inside: boolean)
			hovered:set(inside)
		end,
		on_click = function()
			H.act("select_tab", id)
		end,
		on_aux_click = close,
		context_menu = function()
			return Tabtools.splitMenu(id)
		end,
		on_drag = function()
			Tabtools.dragging:set(id)
			return { tab = id }
		end,
		-- Dropped anywhere but the page: out of the split (the drop moved it).
		on_drag_end = function(_: any, accepted: boolean)
			local page = Tabtools.splitSide:peek() ~= ""
			Tabtools.dragging:set(nil)
			Tabtools.pinPreview:set(nil)
			Tabtools.dropFolder:set(0)
			Tabtools.splitSide:set("")
			if accepted and not page then
				H.act("unsplit_tab", id)
			end
		end,
		drag_preview = function()
			return ui.row(Tabtools.lifted {
				h = S.tab_row,
				px = 10,
				gap = 10,
				max_w = 220,
				rotate = Tabtools.chipTilt,
				Tabtools.favicon(id, S.icon),
				ui.text { (tab() or { title = "" } :: any).title, truncate = true, text_size = T.type.tab.size,
					weight = T.type.label.weight },
			})
		end,
		-- The selection, handed over between rows and cells (tabRow's layout_id).
		ui.show(active, function()
			return ui.div {
				absolute = true,
				left = 0,
				top = 0,
				right = 0,
				bottom = 0,
				rounded = T.radius.md,
				bg = C.selected,
				border = 1.5,
				border_color = C.accent,
				shadow = T.shadow.glow,
				layout_id = if M.reduced then nil else "tab_selection",
			}
		end),
		favicon(tab, id, 12, true),
		-- A pinned tab: a pin after its icon (it stays in the grid too).
		ui.show(pinned, function()
			return ui.div { shrink = 0, ml = -2, color = C.accent_text, Icons.icon("pin", 11) }
		end),
		ui.show(wide, function()
			return ui.text {
				function()
					local t = tab()
					return if t then t.title else ""
				end,
				grow = 1,
				min_w = 0,
				truncate = true,
				text_size = function()
					return if #Tabtools.splitTabs:get() > 2 then T.type.small.size else T.type.note.size
				end,
				weight = function()
					return if active:get() then T.type.label.weight else T.type.tab.weight
				end,
				color = function()
					return if active:get() then C.text else C.text_muted
				end,
			}
		end),
		ui.div {
			absolute = true,
			right = 4,
			top = 0,
			bottom = 0,
			justify = "center",
			opacity = ui.tween(hovered, { from = 0, to = 1, duration = M.fast, ease = M.ease.out }),
			pointer_events = function()
				return hovered:get()
			end,
			B.pressable(Tip.add({
				w = 20,
				h = 20,
				justify = "center",
				rounded = T.radius.xs,
				bg = C.elevated,
				color = C.text_muted,
				hover = { color = C.text },
				label = "Close",
				on_click = close,
				Icons.icon("close", 12),
			}, if pinned:peek() then "Remove From Split" else "Close Tab")),
		},
	}))
end

-- The split as one row: its tabs side by side, a cell each. A click on a cell focuses that pane; dragged by its
-- mark, the row moves all its tabs; its menu separates them. Tabs join and leave it by morphing between rows and
-- cells.
local function splitRow(): any
	local panes = Tabtools.splitTabs
	-- Set in as its first tab outside the grid (none: the top of the space).
	local function inset(): number
		for _, id in panes:get() do
			local t = H.tab(id) :: any
			if t and not (t.pinned and t.folder == nil) then
				return Tabtools.folderInset(t.folder)
			end
		end
		return 0
	end
	local function width(): number
		return Sidebar.width() - 2 * PAD - inset()
	end
	local function cellWidth(): number
		local n = math.max(#panes:get(), 1)
		return (width() - SPLIT_HANDLE - SPLIT_GAP * n) / n
	end
	return ui.row {
		pl = function()
			return PAD + inset()
		end,
		pr = PAD,
		B.pressable {
			press_scale = 1,
			h = S.tab_row,
			w = width,
			label = function()
				local titles = {}
				for _, id in panes:get() do
					local t = H.tab(id)
					table.insert(titles, if t then t.title else "")
				end
				return "Split: " .. table.concat(titles, ", ")
			end,
			context_menu = function()
				return Tabtools.splitMenu(nil)
			end,
			on_drag = function()
				return { split = true }
			end,
			drag_preview = function()
				local icons = {}
				for _, id in panes:peek() do
					table.insert(icons, Tabtools.favicon(id, S.icon))
				end
				return ui.row(Tabtools.lifted {
					h = S.tab_row,
					px = 10,
					gap = 8,
					ui.div { color = C.text_muted, Icons.icon("columns", 14) },
					table.unpack(icons),
				})
			end,
			-- The split's mark, and where the row is held to move the whole split (a cell dragged leaves it).
			ui.div(Tip.add({
				w = SPLIT_HANDLE,
				h = S.tab_row,
				mr = SPLIT_GAP,
				shrink = 0,
				items = "center",
				justify = "center",
				color = C.text_muted,
				cursor = "grab",
				Icons.icon("columns", 12),
			}, "Drag to move the split")),
			ui.each(panes, function(id: number): any
				return splitCell(id, cellWidth)
			end, {
				key = function(id: number)
					return id
				end,
				direction = "row",
				gap = SPLIT_GAP,
				-- No `animate` here: a cell's own layout_id moves and resizes it.
				enter = { opacity = { 0, 1 }, duration = M.medium, ease = M.ease.enter },
				exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
			}),
		},
	}
end

-- The pinned tiles: three across, wrapping after.
local GRID_GAP, TILE_H = 8, 40
local function gridColumns(): number
	return 3
end
local function tileWidth(): number
	local n = gridColumns()
	-- Fractional tiles may round up and push a third pin onto its own line.
	return math.floor((Sidebar.width() - 2 * PAD - GRID_GAP * (n - 1)) / n)
end

-- A pinned tab in the grid: just its icon on a card, lit while active.
local function pinnedTile(id: number): any
	local function tab(): Tab?
		return H.tab(id)
	end
	local active = ui.computed(function()
		local t = tab()
		return t ~= nil and t.active
	end)
	-- Dragged: its cell is an empty slot where it would land (the lifted copy follows the pointer); its icon stays
	-- out of it, or two would show, the lifted one over the slot's. Dragged off the grid, its cell waits, faint.
	local moving = ui.computed(function()
		return Tabtools.dragging:get() == id and Tabtools.pinPreview:get() ~= nil
	end)
	local away = ui.computed(function()
		return Tabtools.dragging:get() == id and Tabtools.pinPreview:get() == nil
	end)
	-- Closed (⌘W) or asleep: no page, the tile is only an outline.
	local closed = ui.computed(function()
		local t = tab()
		return t ~= nil and t.sleeping and not active:get()
	end)
	-- In the split: glass, and the focused pane's wears the accent stroke and its glow, as its cell in the split's
	-- row does.
	local split = ui.computed(function()
		return Tabtools.inSplit(id)
	end)
	-- The split's tiles side by side on one grid row sit as a pair: 2 points apart, not the grid's gap. `step` 1 is
	-- the tile after this one, -1 the one before.
	local PAIR_GAP = 2
	local function paired(step: number): boolean
		local list = Tabtools.pinned:get()
		local i = table.find(list, id)
		local other = if i then list[i + step] else nil
		if not i or not other or not split:get() or not Tabtools.inSplit(other) then
			return false
		end
		local n = gridColumns()
		return (i - 1) // n == (i + step - 1) // n
	end
	local function width(): number
		local half = (GRID_GAP - PAIR_GAP) / 2
		return tileWidth() + (if paired(1) then half else 0) + (if paired(-1) then half else 0)
	end
	-- In a plain box: a tile with the hover card on it doesn't slide as the grid reorders.
	return ui.div {
		mr = function()
			return if paired(1) then PAIR_GAP - GRID_GAP else 0
		end,
		B.pressable(hoverCard(id, dragProps(id, {
		press_scale = 1,
		drag_preview = function()
			return liftedTile(id, tileWidth(), TILE_H)
		end,
		opacity = ui.tween(away, { from = 1, to = 0.3, duration = M.fast, ease = M.ease.out }),
		h = TILE_H,
		w = width,
		justify = "center",
		relative = true,
		rounded = T.radius.md,
		bg = function()
			if moving:get() or closed:get() then
				return C.clear
			elseif active:get() then
				return C.selected
			end
			return if split:get() then C.field else C.elevated
		end,
		border = 1,
		border_color = function()
			return if closed:get() and not moving:get() then C.line else C.clear
		end,
		shadow = function()
			return if active:get() and not moving:get() then T.shadow.row else false
		end,
		hover = { bg = C.selected },
		label = function()
			local t = tab()
			return if t then t.title else ""
		end,
		-- A click selects; a drag moves the tab and selects nothing.
		on_click = function()
			H.act("select_tab", id)
		end,
		context_menu = function()
			return Tabtools.tabMenu(id)
		end,
		-- Dragged within the grid: the dashed slot where it would land.
		ui.show(moving, function()
			return Tabtools.slot { left = 0, right = 0, top = 0, bottom = 0 }
		end),
		ui.show(function()
			return active:get() and split:get() and not moving:get()
		end, function()
			return ui.div {
				absolute = true,
				left = -1,
				top = -1,
				right = -1,
				bottom = -1,
				rounded = T.radius.md,
				bg = C.selected,
				border = 1.5,
				border_color = C.accent,
				shadow = T.shadow.glow,
				pointer_events = false,
			}
		end),
		ui.div {
			opacity = function()
				return if moving:get() then 0 else 1
			end,
			favicon(tab, id, S.icon, true),
		},
		-- The page's unread count ("(12) Inbox"), in the tile's corner.
		ui.show(function()
			local t = tab() :: any
			return t ~= nil and t.badge ~= nil and not moving:get()
		end, function()
			return ui.div {
				absolute = true,
				right = 1,
				top = 1,
				h = 14,
				min_w = 14,
				px = 4,
				rounded = T.radius.pill,
				items = "center",
				justify = "center",
				bg = C.accent,
				pointer_events = false,
				ui.text {
					function()
						local t = tab() :: any
						return if t then t.badge or "" else ""
					end,
					color = C.on_accent,
					text_size = 9,
					weight = 700,
					tabular = true,
				},
			}
		end),
	}))) }
end

-- The space's pinned tabs as a grid of tiles. A tab dragged over it (a tile, or a row of the list) takes the
-- cell under the pointer, the other tiles making room as it moves; let go, it is pinned there. Dragged off the
-- grid, the tiles go back. With none pinned it is empty.
local function pinnedGrid(): any
	local function cells(): number
		return #Tabtools.pinned:get()
	end
	-- The cell at a point of the grid (0-based), as an index among the other tiles.
	local function slot(x: number, y: number, tab: number): { tab: number, before: number }
		local n = gridColumns()
		local cellW = (Sidebar.width() - 2 * PAD + GRID_GAP) / n
		local col = math.clamp(math.floor(x / cellW), 0, n - 1)
		local row = math.max(math.floor(y / (TILE_H + GRID_GAP)), 0)
		local others = {}
		for _, t in Tabtools.pinned:peek() do
			if t ~= tab then
				table.insert(others, t)
			end
		end
		local at = math.min(row * n + col + 1, #others + 1)
		return { tab = tab, before = others[at] or 0 }
	end
	return ui.div {
		mx = PAD,
		-- With none pinned it takes no room (not the sidebar's gap either), during a drag too: a slot opening above
		-- the list would push every row down under the pointer as the drag starts (pin from the tab's menu).
		mb = function()
			return if cells() > 0 then 0 else -GAP
		end,
		drop_when = function(p: any)
			return type(p) == "table" and p.tab ~= nil
		end,
		on_drag_over = function(p: any, e: any)
			Tabtools.leaveList()
			local next = slot(e.local_x, e.local_y, p.tab)
			local cur = Tabtools.pinPreview:peek()
			-- Moving between tiles, the tile under the pointer gives way once the pointer is past its first quarter
			-- (half a tile from the dragged one's middle), not at its edge.
			local n = gridColumns()
			local cellW = (Sidebar.width() - 2 * PAD + GRID_GAP) / n
			local fx = (e.local_x / cellW) % 1
			local fy = (e.local_y / (TILE_H + GRID_GAP)) % 1
			if cur and cur.tab == next.tab and (fx < 0.25 or fx > 0.75 or fy < 0.2 or fy > 0.8) then
				return
			end
			if not cur or cur.tab ~= next.tab or cur.before ~= next.before then
				Tabtools.pinPreview:set(next)
			end
		end,
		on_drag_leave = function()
			Tabtools.pinPreview:set(nil)
		end,
		on_drop = function(p: any)
			dropInGrid(p.tab)
		end,
		ui.each(Tabtools.pinned, pinnedTile, {
			key = function(id: number)
				return id
			end,
			direction = "row",
			flex_wrap = true,
			gap = GRID_GAP,
			-- The tiles slide aside live as a tab moves over the grid (reduce motion: they jump).
			animate = if M.reduced then nil else { spring = T.reorderSpring() },
			enter = if M.reduced then nil else { opacity = { 0, 1 }, scale = { 0.96, 1 }, duration = M.base, ease = M.ease.out },
			exit = if M.reduced then nil else { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
		}),
	}
end

local function newTabRow()
	return B.pressable {
		h = S.tab_row,
		shrink = 0,
		mx = PAD,
		px = ROW_INSET,
		gap = TITLE_GAP,
		rounded = T.radius.md,
		color = C.text_muted,
		hover = { bg = C.field, color = C.text },
		-- A real new tab: it shows Kite's new tab page (Search | Agent).
		on_click = function()
			H.act("new_tab")
		end,
		context_menu = function()
			local items = {
				Menu.item { label = "New Tab", icon = "plus", shortcut = "⌘T", on_click = function()
					H.act("new_tab")
				end },
			}
			if #H.profiles:peek() > 1 then
				-- The space's own profile carries the mark.
				local profiles = Profiles.menuItems(function(id: string)
					H.act("new_tab_in_profile", id)
				end, H.space_profiles:peek()[tostring(H.space:peek())] or "default")
				table.insert(profiles, Menu.separator())
				table.insert(profiles, Menu.item { label = "Manage profiles…", icon = "gear", on_click = function()
					Settings.show("profiles")
				end })
				table.insert(items, Menu.submenu {
					label = "New Tab in Profile",
					open = ui.state("new_tab_profiles", false),
					table.unpack(profiles),
				})
			end
			table.insert(items, Menu.item { label = "New Private Tab", icon = "lock", shortcut = "⇧⌘N", on_click = function()
				H.act("new_private_tab")
			end })
			return items
		end,
		ui.div { w = S.icon, shrink = 0, items = "center", Icons.icon("plus", 16) },
		ui.text { "New Tab", grow = 1, truncate = true, text_size = T.type.tab.size },
		ui.show(function()
			return not Sidebar.narrow()
		end, function()
			return ui.text { "⌘T", text_size = T.type.small.size }
		end),
	}
end

-- Recent agent chats, a line each: its agent's provider logo, the title, its status square while it runs and when
-- it was last touched. The header folds them, and holds Activity and New Chat.
local chatsOpen = ui.persist("sidebar_chats_open", true)
-- Keep the initial list small without losing the route to the rest of the history.
local RECENT = 4
local chatLimit = ui.state("sidebar_chat_limit", RECENT)
local savedChats = ui.computed(function(): { any }
	local list = {}
	for _, c in H.chats:get() do
		local row = c :: any
		if row.parent == nil and not row.archived and not row.draft then
			table.insert(list, c)
		end
	end
	return list
end)
local recentChats = ui.computed(function(): { any }
	local list = savedChats:get()
	return table.move(list, 1, math.min(#list, chatLimit:get()), 1, {})
end)
local visibleById = ui.computed(function(): { [string]: any }
	local byId = {}
	for _, c in recentChats:get() do
		byId[tostring(c.id)] = c
	end
	return byId
end)

-- "22:22" today, "4 Dec" before.
local function when(t: number): string
	if os.date("%Y%j", t) == os.date("%Y%j") then
		return os.date("%H:%M", t) :: string
	end
	return (string.gsub(os.date("%d %b", t) :: string, "^0", ""))
end

local function chatRow(c: any): any
	-- A title or timestamp change is not a new chat. Update its labels without replaying the
	-- enter/exit animation (especially on a busy chat with frequent activity updates).
	local function current(): any
		return visibleById:get()[tostring(c.id)] or c
	end
	local function title(): string
		return current().title
	end
	local running = ui.computed(function(): string?
		for _, r in H.running:get() do
			if r.chat == c.id then
				return if r.pending_approval then "waiting" else r.status
			end
		end
		return nil
	end)
	return B.pressable {
		press_scale = 1,
		h = S.tab_row,
		w = function()
			return Sidebar.width() - 2 * PAD
		end,
		mx = PAD,
		px = ROW_INSET,
		gap = TITLE_GAP,
		rounded = T.radius.md,
		-- A running chat's title is lit.
		color = function()
			return if running:get() then C.text else C.text_muted
		end,
		hover = { bg = C.field, color = C.text },
		label = title,
		on_click = function()
			H.act("open_chat", c.id)
		end,
		Logos.mark(c.agent, S.icon),
		ui.text { title, grow = 1, min_w = 0, truncate = true, text_size = T.type.tab.size },
		ui.show(function()
			return running:get() ~= nil
		end, function()
			return Tabtools.mark(function()
				return (C :: any)[running:get() or "idle"] or C.idle
			end)
		end),
		ui.text { function() return when(current().updated) end, shrink = 0, color = C.text_muted, text_size = T.type.small.size, tabular = true },
	}
end

local function chats(): any
	return ui.show(H.ai_enabled, function()
		return ui.column {
			gap = rowGap(),
			ui.row {
				h = S.icon_button,
				mx = PAD,
				pl = 4,
				pr = 3,
				items = "center",
				B.pressable {
					press_scale = 1,
					h = 22,
					px = 6,
					rounded = T.radius.xs,
					hover = { bg = C.field },
					role = "button",
					label = "Chats",
					expanded = chatsOpen,
					gap = 4,
					on_click = function()
						chatsOpen:set(not chatsOpen:peek())
						chatLimit:set(RECENT)
					end,
					Tabtools.caps("CHATS"),
					ui.show(function()
						return not Sidebar.narrow() and #savedChats:get() > 0
					end, function()
						return ui.text { function() return tostring(#savedChats:get()) end, color = C.text_muted, text_size = T.type.small.size, tabular = true }
					end),
					ui.div {
						color = C.text_muted,
						rotate = ui.tween(chatsOpen, { from = 0, to = 90, duration = M.base, ease = M.ease.out }),
						Icons.icon("chevron_right", 12),
					},
				},
				ui.div { grow = 1 },
				ui.row {
					items = "center",
					gap = BUTTON_GAP,
					Activity.button(),
					B.icon { icon = "compose", tooltip = "New chat", keys = "⌘⇧E", size = 14, on_click = Header.newChat },
				},
			},
			ui.show(chatsOpen, function()
				return ui.each(recentChats, chatRow, {
					gap = rowGap(),
					key = function(c: any)
						return c.id .. ":" .. c.agent
					end,
					enter = if M.reduced then nil else { opacity = { 0, 1 }, duration = M.fast, ease = M.ease.out },
					exit = if M.reduced then nil else { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
				})
			end),
			ui.show(function()
				return chatsOpen:get() and #savedChats:get() > RECENT
			end, function()
				local function label(): string
					return if #savedChats:get() > chatLimit:get() then "Show more chats" else "Show fewer chats"
				end
				return B.pressable {
					press_scale = 1,
					h = S.icon_button,
					mx = PAD,
					px = 10,
					rounded = T.radius.md,
					color = C.text_muted,
					hover = { bg = C.field, color = C.text },
					label = label,
					on_click = function()
						local limit = chatLimit:peek()
						chatLimit:set(if #savedChats:peek() > limit then limit + 20 else RECENT)
					end,
					ui.text { label, text_size = T.type.small.size, truncate = true },
				}
			end),
		}
	end)
end

-- The title of chat `id` (tracked), "" when it isn't listed.
local function chatTitle(id: number): string
	for _, c in H.chats:get() do
		if c.id == id then
			return c.title
		end
	end
	return ""
end

-- The agent of chat `id` (tracked), "" when it isn't listed.
local function chatAgent(id: number): string
	for _, c in H.chats:get() do
		if c.id == id then
			return c.agent
		end
	end
	return ""
end

-- The tabs an agent opened, as one row per chat (subagents' tabs under their parent's), on the accent's wash: its
-- agent's provider logo, the chat, its square (the accent while it works, green once done) and how many tabs; folded, so they don't fill the
-- list. A click opens it (its tabs follow, set in); × closes them all. Once the chat is done they sleep (Rust
-- releases them), and stay here until opened or closed.
local function agentGroupRow(g: number): any
	local key = tostring(g)
	local hovered = ui.use_state(false)
	local open = ui.computed(function()
		return Tabtools.agentOpen:get()[key] == true
	end)
	local function toggle()
		Tabtools.agentOpen:set_key(key, if open:peek() then nil else true)
	end
	local function count(): number
		return #Tabtools.agentTabs(g)
	end
	local working = ui.computed(function()
		for _, id in Tabtools.agentTabs(g) do
			local t = H.tab(id) :: any
			if t and not t.agent_done then
				return true
			end
		end
		return false
	end)
	local function closeAll()
		H.act("close_agent_tabs", { chat = g })
	end
	return ui.row {
		px = PAD,
		B.pressable {
			press_scale = 1,
			h = S.tab_row,
			w = function()
				return Sidebar.width() - 2 * PAD
			end,
			pl = ROW_INSET,
			pr = tailInset(),
			gap = TITLE_GAP,
			rounded = T.radius.md,
			bg = C.accent_wash,
			color = C.text,
			hover = { bg = C.accent_line },
			role = "button",
			expanded = open,
			label = function()
				return (if chatTitle(g) ~= "" then chatTitle(g) else "Agent") .. ", " .. count() .. " tabs"
			end,
			on_hover = function(inside: boolean)
				hovered:set(inside)
			end,
			on_click = toggle,
			context_menu = function()
				return {
					ui.menu_item { if open:peek() then "Fold Tabs" else "Show Tabs", on_click = toggle },
					ui.menu_item { "Open Chat", on_click = function()
						H.act("open_chat", g)
					end },
					ui.menu_item { "Keep All Tabs", on_click = function()
						for _, id in Tabtools.agentTabs(g) do
							H.act("take_tab", { tab = id })
						end
					end },
					ui.menu_item { "Close All Tabs", on_click = closeAll },
				}
			end,
			ui.div {
				w = 8,
				shrink = 0,
				items = "center",
				justify = "center",
				color = C.text_muted,
				rotate = ui.tween(open, { from = 0, to = 90, duration = M.base, ease = M.ease.out }),
				Icons.icon("chevron_right", 12),
			},
			ui.switch(function()
				return chatAgent(g)
			end, {}, function()
				return Logos.mark(chatAgent(g), S.icon)
			end),
			ui.text {
				function()
					local title = chatTitle(g)
					return if title ~= "" then title else "Agent"
				end,
				grow = 1,
				min_w = 0,
				truncate = true,
				text_size = T.type.tab.size,
				weight = T.type.label.weight,
			},
			Tabtools.mark(function()
				return if working:get() then C.working else C.done
			end),
			-- A set width, so the title doesn't move as the count and × swap.
			ui.row { w = S.icon_button, shrink = 0, justify = "center", ui.show(hovered, function()
				return B.icon { icon = "close", tooltip = "Close all", on_click = closeAll }
			end, function()
				return ui.text {
					function()
						return tostring(count())
					end,
					shrink = 0,
					color = C.text_muted,
					text_size = T.type.small.size,
					tabular = true,
				}
			end) },
		},
	}
end

-- The foot menu's app entries, after the spaces and the space's actions: new tabs, the browser's panels,
-- Settings and Quit. Panels open once the menu has gone.
local function appMenuItems(): { any }
	local function later(f: () -> ()): () -> ()
		return function()
			ui.after(M.overlay_exit + 20, f)
		end
	end
	return {
		Menu.separator(),
		Menu.item { label = "New Tab", icon = "plus", shortcut = "⌘T", on_click = function()
			H.act("new_tab")
		end },
		Menu.item { label = "New Private Tab", icon = "lock", shortcut = "⇧⌘N", on_click = function()
			H.act("new_private_tab")
		end },
		Menu.separator(),
		Menu.item { label = "Extensions", icon = "puzzle", on_click = later(function()
			Extensions.view:set("manage")
			Extensions.open:set(true)
		end) },
		Menu.item { label = "Downloads", icon = "download", on_click = later(function()
			Pages.downloadsOpen:set(true)
		end) },
		Menu.separator(),
		Menu.item { label = "Settings", icon = "gear", shortcut = "⌘,", on_click = later(function()
			Settings.show()
		end) },
		Menu.separator(),
		Menu.item { label = "Quit Kite", icon = "power", shortcut = "⌘Q", danger = true, on_click = function()
			H.act("quit")
		end },
	}
end

-- The sidebar's content, as tall as its column: its sections GAP apart, 12 in from its sides.
local height = ui.state("sidebar_height", 800)
local function sections(short: boolean): any
	local upper = ui.use_state(240)
	-- When there's not enough height for two useful viewports, put the whole sidebar
	-- in one scroll instead. Don't leave a zero-height scroll over the chats.
	local region = if short then ui.column else ui.scroll
	local body = ui.column {
		w = Sidebar.width,
		shrink = 0,
		h_full = not short,
		gap = GAP,
		pt = S.gap,
		-- Only scroll the upper sections if space runs out. A full bookmarks list and recent chats
		-- must not squeeze the actual tabs out of the window at its minimum height.
		ui.show(function()
			return H.ai_enabled:get() or #H.bookmarks:get() > 0 or #Tabtools.pinned:get() > 0
		end, function()
			return region {
				h = if short then nil else function()
					return math.min(upper:get(), math.floor(height:get() * 0.45))
				end,
				min_h = 0,
				shrink = 1,
				ui.column {
					gap = GAP,
					on_resize = function(size: any)
						upper:set(size.h)
					end,
					pinnedGrid(),
					Bookmarks.section(Sidebar.width, function()
						return height:get()
					end, rowGap()),
					chats(),
				},
			}
		end),
		-- Tidy, New Tab and at least two tab rows. The rest of the room is for the tab list.
		ui.column {
			grow = 1,
			basis = if short then nil else 0,
			min_h = 24 + 3 * (S.tab_row + rowGap()),
			gap = rowGap(),
			Tabtools.header(Sidebar.narrow),
			newTabRow(),
			region {
				grow = 1,
				on_navigate = function(e: any)
					H.act("space_step", if e.direction == "forward" then 1 else -1)
				end,
				ui.each(Tabtools.rows, function(key: any): any
					if key == "split" then
						return splitRow()
					elseif type(key) == "string" then
						-- Add one gutter before a group, never between its header and its first tab.
						local id = tonumber(string.sub(key, 2)) :: number
						return ui.column {
							pt = rowGap(),
							if string.sub(key, 1, 1) == "a" then agentGroupRow(id) else Tabtools.folderRow(id),
						}
					end
					return tabRow(key)
				end, {
					key = function(id: any)
						return id
					end,
					gap = rowGap(),
					-- Room under the last row for the active row's shadow.
					pb = 16,
					-- Rows slide on a spring as the list moves, live while a tab is dragged over it (reduce motion: they jump).
					animate = if M.reduced then nil else { spring = T.reorderSpring() },
					-- The reorder spring already moves the rows. Do not pull new rows in a second direction.
					enter = if M.reduced then nil else { opacity = { 0, 1 }, duration = M.base, ease = M.ease.out },
					exit = if M.reduced then nil else { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
				}),
			},
		},
		Working.view(),
		-- The foot: downloads, the space's name (its menu: spaces, the space's actions, the archive).
		ui.row {
			h = 36,
			shrink = 0,
			mx = PAD,
			mb = 8,
			items = "center",
			on_navigate = function(e: any)
				H.act("space_step", if e.direction == "forward" then 1 else -1)
			end,
			-- The space's name is centred in the sidebar; compact, in the room beside the downloads.
			ui.row { shrink = 0, Pages.downloads() },
			ui.row { grow = 1, min_w = 0, justify = "center", Tabtools.spacePicker(appMenuItems) },
			ui.div {
				w = function()
					return if Sidebar.narrow() then 0 else S.icon_button
				end,
				shrink = 0,
			},
		},
	}
	return if short then ui.scroll { grow = 1, min_h = 0, body } else body
end

function Sidebar.view(): any
	-- Reserve a tab row for the upper section, even with Tidy, New Tab, two tabs,
	-- the running pill and the footer. Switch layouts on resize, not on every agent event.
	local minimum = S.gap + 3 * GAP + 40 + 44 + 24 + 4 * (S.tab_row + rowGap())
	return ui.column {
		w = Sidebar.width,
		shrink = 0,
		h_full = true,
		on_resize = function(size: any)
			height:set(size.h)
		end,
		ui.show(function()
			return height:get() < minimum
		end, function()
			return sections(true)
		end, function()
			return sections(false)
		end),
	}
end

-- A drag let go: the width eases to `to` on the release spring, then `done` runs.
local function settle(to: number, done: () -> ())
	if M.reduced or dragWidth:peek() == to then
		dragWidth:set(to)
		done()
		return
	end
	ui.spring_to(dragWidth, to, { stiffness = M.spring.stiffness, damping = M.spring.damping, most = M.sidebar * 2, done = done })
end

-- Let go under the threshold: off the edge, then folded away as ⌘S does (the kept width stays for its return); let go
-- over it: at least the minimum, kept, and docked if it was peeking.
local function dropped(w: number)
	if w < S.sidebar_collapse then
		settle(0, function()
			if H.sidebar:peek() then
				H.act("toggle_sidebar")
			end
			Sidebar.peek:set(false)
			-- Held off the edge until the fold's slide has taken over.
			if M.reduced then
				dragging:set(false)
			else
				ui.after(M.sidebar, function()
					dragging:set(false)
				end)
			end
		end)
		return
	end
	-- A press on an already constrained edge isn't a request to replace the saved width.
	if w == Sidebar.limit() and w < H.sidebar_width:peek() then
		dragging:set(false)
		return
	end
	local keep = math.max(w, S.sidebar_min)
	settle(keep, function()
		H.sidebar_width:set(keep)
		H.act("set_sidebar_width", keep)
		if not H.sidebar:peek() then
			Sidebar.toggle()
		end
		dragging:set(false)
	end)
end

-- One short ease-in-out for the slide, spacer and page margin. A reversal retargets from
-- the current position in zgx; no Luau frame loop. Reduced motion bypasses the tween.
function Sidebar.fold(target: () -> number): any
	if M.reduced then
		return target
	end
	return ui.tween(ui.computed(target), { duration = M.sidebar, ease = "cubicBezier(.42,0,.58,1)" })
end

-- The sidebar in the window: a spacer whose width folds between the sidebar's and nothing (the page reflows with
-- it, the web view included), and the sidebar itself over it, sliding out as it hides. Hidden, a thin zone on the
-- left edge peeks it in over the page, lifted on the raised shadow. Returns the spacer, the edge and the sidebar:
-- put the spacer first in the window's row and the other two last.
function Sidebar.dock(): (any, any, any)
	local floating = Sidebar.floating()
	ui.effect(function()
		local nextFloating = Sidebar.floating()
		if nextFloating ~= floating then
			floating = nextFloating
			edgeHot, sidebarHot = false, false
			Sidebar.peek:set(false)
			dragging:set(false)
			hoverChanged()
		end
	end)
	local hidden = ui.computed(function()
		return not Sidebar.docked()
	end)
	local shown = ui.computed(function()
		return Sidebar.docked() or Sidebar.peek:get()
	end)
	-- While a drag resizes it the spacer follows the pointer at once (under the minimum too: the sidebar slides off
	-- over it); otherwise width changes (folding) ease.
	local spacer = ui.show(dragging, function()
		return ui.div {
			w = function()
				return if Sidebar.docked() then math.clamp(dragWidth:get(), 0, Sidebar.limit()) else 0
			end,
			shrink = 0,
			h_full = true,
		}
	end, function()
		return ui.div {
			w = Sidebar.fold(function()
				return if Sidebar.docked() then Sidebar.width() else 0
			end),
			-- Enforce the budget even while an older (wider) tween is in flight.
			max_w = function() return if Sidebar.floating() then 0 else Sidebar.limit() end,
			shrink = 0,
			h_full = true,
		}
	end)
	local edge = ui.show(hidden, function()
		return ui.div {
			absolute = true,
			left = 0,
			top = 0,
			bottom = 0,
			w = S.edge,
			z = 4,
			on_hover = function(inside: boolean)
				edgeHot = inside
				hoverChanged()
			end,
		}
	end)
	-- Dragged under the minimum, it keeps that layout and slides off with the pointer; under the threshold it fades,
	-- the hint that letting go folds it away.
	local sidebar = ui.div {
		absolute = true,
		left = 0,
		top = 0,
		bottom = 0,
		z = 5,
		x = function()
			return if dragging:get() then math.min(dragWidth:get() - S.sidebar_min, 0) else 0
		end,
		opacity = if M.reduced then function()
			return if collapsing:get() then 0.4 else 1
		end else ui.tween(collapsing, { from = 1, to = 0.4, duration = M.base, ease = M.ease.out }),
		ui.column {
			h_full = true,
			w = Sidebar.width,
			hit = "target",
			-- Slide exactly the width that was reserved, even after a resize. Travelling the maximum
			-- width left compact sidebars off screen for part of the fold.
			x = Sidebar.fold(function()
				return if shown:get() then 0 else -Sidebar.width()
			end),
			-- Docked it sits on the window's ground with no fill of its own (the focused split pane's glow reaches
			-- its edge); peeking, a raised card over the page, hairlined.
			relative = true,
			bg = function()
				return if Sidebar.docked() then C.clear else C.elevated
			end,
			rounded = function()
				return if Sidebar.docked() then 0 else T.radius.lg
			end,
			shadow = function()
				return if not Sidebar.docked() and Sidebar.peek:get() then T.shadow.raised else false
			end,
			on_hover = function(inside: boolean)
				sidebarHot = inside
				hoverChanged()
			end,
			Sidebar.view(),
			ui.show(hidden, function()
				return ui.div {
					absolute = true,
					left = 0,
					top = 0,
					right = 0,
					bottom = 0,
					rounded = T.radius.lg,
					border = 1,
					border_color = C.line,
					pointer_events = false,
				}
			end),
			-- Peeking too: dragged out from there, it docks.
			ui.show(function()
				return shown:get() and not Sidebar.floating()
			end, function()
				return Resize {
					value = dragWidth,
					min = 0,
					max = S.sidebar_max,
					limit = Sidebar.limit,
					default = S.sidebar,
					side = "right",
					label = "Sidebar width",
					on_start = function()
						dragWidth:set(Sidebar.width())
						dragging:set(true)
					end,
					on_end = dropped,
				}
			end),
		},
	}
	return spacer, edge, sidebar
end

return Sidebar
