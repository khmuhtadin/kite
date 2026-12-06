--!strict
-- The vertical tab sidebar: the strip the traffic lights sit in (hide, back, forward, reload), the omnibox, a New Tab
-- row and the tabs. Rows animate in and out, and slide on a spring when the list moves. The active tab carries Kite's
-- dithered orange glow; a loading one, the kite tail sweeping across it.
--
-- ⌘S hides it (`kite.sidebar`): the page takes the full width as the sidebar folds away, and resting the pointer on
-- the window's left edge peeks it back in, over the page. Its right edge drags to resize it (`kite.sidebar_width`,
-- 160–480 points, kept; a double click puts the default back), and the page follows. Dragged under 120 it slides
-- off and fades, and let go there it folds away as ⌘S does (⌘S, or dragging the peeked sidebar's edge out, brings
-- it back at its width); let go between 120 and 160, it springs back to 160. Under 200 it goes compact: rows keep
-- their × for the pointer, Tidy waits in the space's menu; back, forward and reload go into ⋯ when they don't fit.
--
-- Top to bottom: the strip, the omnibox (the page's icon, the bookmark star and the site controls), pinned tabs as a
-- row of small tiles (with a page's unread count), Bookmarks, recent agent chats, Tidy, New Tab and the space's tabs,
-- and the foot (downloads, the space's name with its menu, the profile).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Orb = require("../kit/orb")
local Sh = require("../kit/shaders")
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
local Sidebar = {}

-- Peeking: shown over the page while hidden, as the pointer rests on the left edge (or ⌘L asks for the omnibox).
Sidebar.peek = ui.state("sidebar_peek", false)

-- The width: the drag's while one goes on (never under the minimum: narrower, the sidebar slides off instead),
-- else `kite.sidebar_width` (tracked).
local dragging = ui.state("sidebar_dragging", false)
local dragWidth = ui.state("sidebar_drag_width", S.sidebar)
function Sidebar.width(): number
	return if dragging:get() then math.max(dragWidth:get(), S.sidebar_min) else H.sidebar_width:get()
end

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

function Sidebar.toggle()
	Sidebar.peek:set(false)
	H.act("toggle_sidebar")
end

-- ⌘D: bookmark the page.
function Sidebar.commands()
	Bookmarks.commands()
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

-- The strip's room after the traffic lights and the hide button.
local function stripRoom(): number
	return Sidebar.width() - Sidebar.lightsInset() - 8 - S.icon_button
end

-- Room for back, forward and reload; narrower, they go into ⋯.
local function navShown(): boolean
	return stripRoom() >= 3 * S.icon_button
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

-- The strip's ⋯ when it's too narrow for back, forward and reload.
local moreOpen = ui.state("sidebar_more_open", false)
Sidebar.moreOpen = moreOpen
local function moreMenu(): any
	return Menu.menu {
		open = moreOpen,
		label = "More",
		w = 200,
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

local function toolbar()
	return ui.row {
		h = S.titlebar,
		window_drag = true,
		items = "center",
		pr = 8,
		pl = Sidebar.lightsInset,
		Sidebar.toggleButton(),
		ui.div { grow = 1 },
		ui.show(navShown, function()
			return ui.row { items = "center", Sidebar.navButtons() }
		end, moreMenu),
	}
end

-- The active tab's URL, untracked ("" on a new tab: the field shows its placeholder).
local function activeUrl(): string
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
		local id, url = if t then t.id else nil, if t and t.url ~= "about:blank" then t.url else ""
		if id ~= shownTab or not focused:peek() then
			shownTab = id
			text:set(if focused:peek() then url else display(url))
		end
	end)
	return ui.row {
		mx = 10,
		h = S.field,
		pl = 9,
		pr = 4,
		gap = 7,
		items = "center",
		rounded = T.radius.md,
		bg = ui.tween(focused, { from = C.raised, to = C.inset, duration = M.fast, ease = M.ease.out }),
		border = 1,
		border_color = ui.tween(focused, { from = C.clear, to = C.accent, duration = M.base, ease = M.ease.out }),
		color = ui.tween(focused, { from = C.text_muted, to = C.accent_text, duration = M.base, ease = M.ease.out }),
		-- The page's icon (the glass on a new tab, the lock chip on a private one).
		ui.show(Pages.activePrivate, Pages.privateChip, function()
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
			h = S.field - 2,
			px = 0,
			py = 0,
			bg = C.clear,
			border = 0,
			color = C.text,
			text_size = T.type.label.size,
			caret_color = C.accent,
			focus = { border = 0 },
			on_focus = function()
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
		-- Wide, the page's chips; otherwise they live in the site controls.
		ui.show(function()
			return Sidebar.width() >= 300
		end, Pages.chips),
		-- The star: bookmark the page (⌘D), or remove its bookmark.
		ui.show(function()
			local t = H.active()
			return t ~= nil and string.match(t.url, "^https?://") ~= nil
		end, function()
			return B.pressable(Tip.add({
				w = 22,
				h = 22,
				shrink = 0,
				justify = "center",
				rounded = T.radius.sm,
				color = function()
					return if Bookmarks.marked() then C.accent_text else C.text_muted
				end,
				hover = { bg = C.raised },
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
			rounded = T.radius.sm,
			color = C.text_muted,
			hover = { bg = C.selected, color = C.text },
			on_click = Extensions.toggle,
			Icons.icon("sliders", 13),
		}, "Site controls"))),
	}, suggestions(shown, sel, go)
end

local function favicon(tab: () -> Tab?, id: number)
	-- Faded while loading, and while the tab sleeps.
	local faded = ui.computed(function()
		local t = tab()
		return t ~= nil and (t.loading or t.sleeping)
	end)
	return ui.div {
		w = S.icon,
		h = S.icon,
		shrink = 0,
		relative = true,
		items = "center",
		justify = "center",
		color = C.text_muted,
		ui.div {
			opacity = ui.tween(faded, { from = 1, to = 0.4, duration = M.base }),
			Tabtools.favicon(id, S.icon),
		},
		-- An agent's tab: its orb sits on the icon's corner (green once the agent is done).
		ui.show(function()
			local t = tab() :: any
			return t ~= nil and t.agent_chat ~= nil
		end, function()
			return ui.div {
				absolute = true,
				right = -4,
				bottom = -4,
				p = 1.5,
				rounded = T.radius.pill,
				bg = C.window,
				Orb {
					status = function()
						local t = tab() :: any
						return if t and t.agent_done then "done" else "working"
					end,
					size = 9,
				},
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
	return ui.row {
		ref = ref,
		w = w,
		h = S.tab_row,
		pl = 10,
		pr = 10,
		gap = 10,
		items = "center",
		rounded = T.radius.md,
		bg = C.elevated,
		border = 1,
		border_color = C.line,
		shadow = T.shadow.raised,
		opacity = function()
			return Tabtools.chipOpacity() * 0.92
		end,
		on_mount = function()
			if not M.reduced then
				anime.animate(ref, { scale = { 1, 1.02 }, duration = M.base, ease = M.ease.out })
			end
		end,
		Tabtools.favicon(id, S.icon),
		ui.text { (H.tab(id) or { title = "" } :: any).title, grow = 1, min_w = 0, truncate = true, text_size = T.type.tab.size, weight = 500 },
	}
end

-- A pinned tile lifted the same way.
local function liftedTile(id: number, w: number, h: number): any
	local ref = ui.ref()
	return ui.row {
		ref = ref,
		w = w,
		h = h,
		items = "center",
		justify = "center",
		rounded = T.radius.md,
		bg = C.elevated,
		border = 1,
		border_color = C.line,
		shadow = T.shadow.raised,
		opacity = function()
			return Tabtools.chipOpacity() * 0.92
		end,
		on_mount = function()
			if not M.reduced then
				anime.animate(ref, { scale = { 1, 1.04 }, duration = M.base, ease = M.ease.out })
			end
		end,
		Tabtools.favicon(id, S.icon),
	}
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
	-- Dragged: its place stays open in the list (the lifted copy follows the pointer); let go, it settles back in.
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
	local loading = ui.computed(function()
		local t = tab()
		return t ~= nil and t.loading
	end)
	local sleeping = ui.computed(function()
		local t = tab()
		return t ~= nil and t.sleeping
	end)
	local private = ui.computed(function()
		return Pages.private(id)
	end)
	local agentChat = ui.computed(function()
		local t = tab() :: any
		return if t then t.agent_chat else nil
	end)
	-- The moon shows on a sleeping row until the pointer brings the close button.
	local moonShown = ui.computed(function()
		return sleeping:get() and not closeShown:get()
	end)
	local function folder(): number?
		local t = tab() :: any
		return t and t.folder
	end
	local function rowWidth(): number
		return Sidebar.width() - 20 - Tabtools.indent(id) * 14
	end
	return ui.row(hoverCard(id, {
		pl = function()
			return 10 + Tabtools.indent(id) * 14
		end,
		pr = 10,
		B.pressable(dragProps(id, {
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
		-- A set width: the hover card on the wrapper keeps its children from stretching.
		w = rowWidth,
		pl = 10,
		pr = 3,
		gap = 10,
		relative = true,
		rounded = T.radius.md,
		bg = function()
			return if private:get() then C.private_wash else C.clear
		end,
		hover = { bg = C.raised },
		label = function()
			local t = tab() :: any
			if not t then
				return ""
			end
			local p = if t.profile and t.profile ~= "default" then H.profile(t.profile) else nil
			return if p then t.title .. " (" .. p.name .. ")" else t.title
		end,
		-- A tab group's rail along its rows.
		ui.show(function()
			return Tabtools.group(folder()) ~= nil
		end, function()
			return ui.div {
				absolute = true,
				left = 2,
				top = 7,
				bottom = 7,
				w = 2,
				rounded = 1,
				bg = function()
					return Tabtools.tint(Tabtools.group(folder()), 0.7)
				end,
			}
		end),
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
				ui.div(Sh.fill({ absolute = true, left = 0, top = 0, bottom = 0, w = "70%" }, Sh.recipe.glow, C.accent, if T.dark then 0.34 else 0.22)),
				ui.div { absolute = true, left = 0, top = 8, bottom = 8, w = 2, rounded = 1, bg = C.accent },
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
		favicon(tab, id),
		ui.text {
			function()
				local t = tab()
				return if t then t.title else ""
			end,
			grow = 1,
			min_w = 0,
			truncate = true,
			text_size = T.type.tab.size,
			weight = function()
				return if active:get() then 500 else 400
			end,
			color = function()
				if private:get() then
					return C.private
				end
				return if active:get() then C.text else C.text_secondary
			end,
			opacity = ui.tween(sleeping, { from = 1, to = 0.5, duration = M.base }),
		},
		-- A tab in a profile other than "default": the profile's initial.
		ui.show(function()
			local t = tab() :: any
			return t ~= nil and t.profile ~= nil and t.profile ~= "default"
		end, function()
			return Profiles.mark(function()
				local t = tab() :: any
				return t and t.profile
			end, 15)
		end),
		-- An agent's tab: the agent's name (compact, or in its group: only its orb on the icon), and on hover "Keep" (the
		-- tab becomes the user's: out of the group, the agent stops using it, never closed for it).
		ui.show(function()
			return agentChat:get() ~= nil and (hovered:get() or not (Sidebar.narrow() or grouped:get()))
		end, function()
			return ui.show(hovered, function()
				return B.button { "Keep", size = "sm", h = 22, px = 8, tone = "secondary", on_click = function()
					H.act("take_tab", { tab = id })
				end }
			end, function()
				return ui.text {
					function()
						local t = tab() :: any
						if not t or not t.agent_chat then
							return ""
						end
						return if t.agent_done then "Done" else agentName(t.agent_chat)
					end,
					shrink = 0,
					max_w = 70,
					truncate = true,
					color = function()
						local t = tab() :: any
						return if t and t.agent_done then C.done else C.text_faint
					end,
					text_size = T.type.small.size,
				}
			end)
		end),
		ui.show(function()
			return private:get() and not hovered:get()
		end, function()
			return ui.div { color = C.private, opacity = 0.8, Icons.icon("lock", 12) }
		end),
		ui.show(function()
			return not Sidebar.narrow() or closeShown:get() or sleeping:get()
		end, function()
			return ui.div {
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
			}
		end),
	})),
	}))
end

-- One pane of the split's row: its icon and short title (the title goes when the cell is narrow), lit while it
-- is the focused pane; a pin on a pinned tab. Its × closes the tab (a pinned one only leaves the split); dragged out,
-- the tab leaves the split and lands where it is dropped.
local SPLIT_PAD, SPLIT_GAP, SPLIT_HANDLE = 3, 3, 16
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
		h_full = true,
		shrink = 0,
		pl = function()
			return if wide:get() then 8 else 0
		end,
		pr = function()
			return if wide:get() then 6 else 0
		end,
		gap = 6,
		justify = function()
			return if wide:get() then "start" else "center"
		end,
		relative = true,
		rounded = T.radius.sm,
		hover = { bg = C.raised },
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
			return ui.row {
				h = 30,
				px = 10,
				gap = 8,
				items = "center",
				rounded = T.radius.md,
				bg = C.elevated,
				border = 1,
				border_color = C.accent_line,
				shadow = T.shadow.raised,
				max_w = 220,
				opacity = Tabtools.chipOpacity,
				Tabtools.favicon(id, 14),
				ui.text { (tab() or { title = "" } :: any).title, truncate = true, text_size = T.type.label.size },
			}
		end,
		-- The selection, handed over between rows and cells (tabRow's layout_id).
		ui.show(active, function()
			return ui.div {
				absolute = true,
				left = 0,
				top = 0,
				right = 0,
				bottom = 0,
				rounded = T.radius.sm,
				bg = C.selected,
				border = 1,
				border_color = C.line_subtle,
				overflow = "hidden",
				layout_id = "tab_selection",
				ui.div(Sh.fill({ absolute = true, left = 0, top = 0, bottom = 0, w = "80%" }, Sh.recipe.glow, C.accent, if T.dark then 0.34 else 0.22)),
			}
		end),
		ui.show(function()
			local t = tab()
			return t ~= nil and t.loading
		end, function()
			return ui.div(Sh.fill({ absolute = true, left = 0, top = 0, right = 0, bottom = 0, rounded = T.radius.sm,
				pointer_events = false }, Sh.recipe.loading, C.accent, 0.2))
		end),
		favicon(tab, id),
		-- A pinned tab: a pin after its icon (it stays in the grid too).
		ui.show(pinned, function()
			return ui.div { shrink = 0, ml = -2, color = C.accent, Icons.icon("pin", 11) }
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
				text_size = T.type.tab.size,
				weight = function()
					return if active:get() then 500 else 400
				end,
				color = function()
					return if active:get() then C.text else C.text_secondary
				end,
			}
		end),
		ui.div {
			absolute = true,
			right = 3,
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
				bg = C.raised,
				color = C.text_muted,
				hover = { bg = C.selected, color = C.text },
				label = "Close",
				on_click = close,
				Icons.icon("close", 12),
			}, if pinned:peek() then "Remove From Split" else "Close Tab")),
		},
	}))
end

-- The split as one row: its tabs side by side, a cell each. A click on a cell focuses that pane; dragged, the row
-- moves all its tabs; its menu separates them. Tabs join and leave it by morphing between rows and cells.
local function splitRow(): any
	local panes = Tabtools.splitTabs
	-- Indented as its first tab outside the grid (none: the top of the space).
	local function depth(): number
		for _, id in panes:get() do
			local t = H.tab(id) :: any
			if t and not (t.pinned and t.folder == nil) then
				return Tabtools.depth(t.folder)
			end
		end
		return 0
	end
	local function width(): number
		return Sidebar.width() - 20 - depth() * 14
	end
	local function cellWidth(): number
		local n = math.max(#panes:get(), 1)
		return (width() - 2 - SPLIT_PAD * 2 - SPLIT_HANDLE - SPLIT_GAP * n) / n
	end
	return ui.row {
		pl = function()
			return 10 + depth() * 14
		end,
		pr = 10,
		B.pressable {
			press_scale = 1,
			h = S.tab_row,
			w = width,
			p = SPLIT_PAD,
			rounded = T.radius.md,
			bg = C.card,
			border = 1,
			border_color = C.line_subtle,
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
					table.insert(icons, Tabtools.favicon(id, 14))
				end
				return ui.row {
					h = 30,
					px = 10,
					gap = 6,
					items = "center",
					rounded = T.radius.md,
					bg = C.elevated,
					border = 1,
					border_color = C.accent_line,
					shadow = T.shadow.raised,
					ui.div { color = C.text_muted, Icons.icon("columns", 14) },
					table.unpack(icons),
				}
			end,
			-- The split's mark, and where the row is held to move the whole split (a cell dragged leaves it).
			ui.div(Tip.add({
				w = SPLIT_HANDLE,
				h_full = true,
				mr = SPLIT_GAP,
				shrink = 0,
				items = "center",
				justify = "center",
				color = C.text_faint,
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
				h_full = true,
				gap = SPLIT_GAP,
				animate = { spring = T.spring() },
				enter = { opacity = { 0, 1 }, duration = M.medium, ease = M.ease.enter },
				exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
			}),
		},
	}
end

-- The pinned tiles: one row of small tiles while they fit (at least 34 points each), wrapping after; three across
-- at most when there are few.
local GRID_GAP, TILE_H = 4, 30
local function gridColumns(): number
	local fit = math.max(math.floor((Sidebar.width() - 20 + GRID_GAP) / (34 + GRID_GAP)), 1)
	return math.min(math.max(#Tabtools.pinned:get(), 3), fit)
end
local function tileWidth(): number
	local n = gridColumns()
	return (Sidebar.width() - 20 - GRID_GAP * (n - 1)) / n
end

-- A pinned tab in the grid: just its icon, lit while active.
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
	return B.pressable(hoverCard(id, dragProps(id, {
		press_scale = 1,
		drag_preview = function()
			return liftedTile(id, tileWidth(), TILE_H)
		end,
		opacity = ui.tween(away, { from = 1, to = 0.3, duration = M.fast, ease = M.ease.out }),
		h = TILE_H,
		w = tileWidth,
		justify = "center",
		relative = true,
		overflow = "hidden",
		rounded = T.radius.md,
		-- Closed (⌘W) or asleep: no page, the tile goes flat.
		bg = function()
			if moving:get() then
				return C.accent_wash
			end
			local t = tab()
			return if active:get() then C.selected elseif t and t.sleeping then C.clear else C.raised
		end,
		border = 1,
		border_color = function()
			if moving:get() then
				return C.accent
			end
			return if active:get() then C.accent_line else C.clear
		end,
		hover = { bg = C.raised },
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
		ui.show(active, function()
			return ui.div(Sh.fill({ absolute = true, left = 0, top = 0, right = 0, bottom = 0, pointer_events = false },
				Sh.recipe.glow, C.accent, if T.dark then 0.28 else 0.18))
		end),
		ui.show(function()
			local t = tab()
			return t ~= nil and t.loading
		end, function()
			return ui.div(Sh.fill({ absolute = true, left = 0, top = 0, right = 0, bottom = 0, pointer_events = false },
				Sh.recipe.loading, C.accent, 0.25))
		end),
		ui.div {
			relative = true,
			w = 20,
			h = 20,
			items = "center",
			justify = "center",
			opacity = function()
				return if moving:get() then 0 else 1
			end,
			favicon(tab, id),
			-- In the split: its mark on the icon's corner (the split's row shows it in the list).
			ui.show(function()
				return Tabtools.inSplit(id)
			end, function()
				return ui.div {
					absolute = true,
					left = 12,
					top = 9,
					w = 13,
					h = 13,
					rounded = T.radius.xs,
					items = "center",
					justify = "center",
					bg = C.window,
					color = C.accent,
					pointer_events = false,
					Icons.icon("columns", 10),
				}
			end),
			-- The page's unread count ("(12) Inbox"), on the icon's corner.
			ui.show(function()
				local t = tab() :: any
				return t ~= nil and t.badge ~= nil
			end, function()
				return ui.div {
					absolute = true,
					left = 10,
					top = -5,
					h = 15,
					min_w = 15,
					px = 4,
					rounded = T.radius.pill,
					items = "center",
					justify = "center",
					bg = C.danger,
					border = 1.5,
					border_color = C.raised,
					pointer_events = false,
					ui.text {
						function()
							local t = tab() :: any
							return if t then t.badge or "" else ""
						end,
						color = "#FFFFFF",
						text_size = 9.5,
						weight = 700,
						tabular = true,
					},
				}
			end),
		},
	})))
end

-- Pinned tabs (in every space) as a grid of icons, three a row (two when narrow). A tab dragged over it (a tile, or a row of the list)
-- takes the cell under the pointer, the other tiles making room as it moves; let go, it is pinned there. Dragged off
-- the grid, the tiles go back. With none pinned it is empty.
local function pinnedGrid(): any
	local function cells(): number
		return #Tabtools.pinned:get()
	end
	-- The cell at a point of the grid (0-based), as an index among the other tiles.
	local function slot(x: number, y: number, tab: number): { tab: number, before: number }
		local n = gridColumns()
		local cellW = (Sidebar.width() - 20 + GRID_GAP) / n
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
		mx = 10,
		-- With none pinned it takes no room, during a drag too: a slot opening above the list would push every row
		-- down under the pointer as the drag starts (pin from the tab's menu).
		mt = function()
			return if cells() > 0 then 2 else 0
		end,
		mb = function()
			return if cells() > 0 then 4 else 0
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
			local cellW = (Sidebar.width() - 20 + GRID_GAP) / n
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
			enter = { opacity = { 0, 1 }, scale = { 0.9, 1 }, duration = M.medium, ease = M.ease.enter },
			exit = { opacity = { 1, 0 }, scale = { 1, 0.9 }, duration = M.exit, ease = M.ease.exit },
		}),
	}
end

local function newTabRow()
	return B.pressable {
		h = S.tab_row,
		mx = 10,
		pl = 10,
		pr = 10,
		gap = 10,
		rounded = T.radius.md,
		color = C.text_muted,
		hover = { bg = C.raised, color = C.text },
		-- A real new tab: it shows Kite's new tab page (Search | Agent).
		on_click = function()
			H.act("new_tab")
		end,
		context_menu = function()
			local items = {
				ui.menu_item { "New Private Tab", on_click = function()
					H.act("new_private_tab")
				end },
			}
			if #H.profiles:peek() > 1 then
				table.insert(items, ui.submenu {
					label = "New Tab in Profile",
					open = ui.state("new_tab_profiles", false),
					table.unpack(Profiles.menuItems(function(id: string)
						H.act("new_tab_in_profile", id)
					end)),
				})
			end
			return items
		end,
		ui.div { w = S.icon, items = "center", Icons.icon("plus", 14) },
		ui.text { "New Tab", grow = 1, truncate = true, text_size = T.type.tab.size },
		ui.show(function()
			return not Sidebar.narrow()
		end, function()
			return ui.text { "⌘T", color = C.text_faint, text_size = T.type.small.size }
		end),
	}
end

-- Recent agent chats, a line each: a chat glyph (its orb while it runs), the title and when it was last touched. The
-- header folds them, and holds Activity and New Chat.
local chatsOpen = ui.persist("sidebar_chats_open", true)
local recentChats = ui.computed(function(): { any }
	local list = {}
	for _, c in H.chats:get() do
		if (c :: any).parent == nil and #list < 4 then
			table.insert(list, c)
		end
	end
	return list
end)

-- "22:22" today, "4 Dec" before.
local function when(t: number): string
	if os.date("%Y%j", t) == os.date("%Y%j") then
		return os.date("%H:%M", t) :: string
	end
	return (string.gsub(os.date("%d %b", t) :: string, "^0", ""))
end

local function chatRow(c: any): any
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
		h = S.tab_row - 2,
		w = function()
			return Sidebar.width() - 20
		end,
		mx = 10,
		pl = 10,
		pr = 8,
		gap = 10,
		rounded = T.radius.md,
		color = C.text_secondary,
		hover = { bg = C.raised, color = C.text },
		label = c.title,
		on_click = function()
			H.act("open_chat", c.id)
		end,
		ui.div {
			w = S.icon,
			shrink = 0,
			items = "center",
			color = C.text_faint,
			ui.show(function()
				return running:get() ~= nil
			end, function()
				return Orb {
					status = function()
						return running:get() or "working"
					end,
					size = 12,
				}
			end, function()
				return Icons.icon("chat", 13)
			end),
		},
		ui.text { c.title, grow = 1, min_w = 0, truncate = true, text_size = T.type.tab.size },
		ui.text { when(c.updated), shrink = 0, color = C.text_faint, text_size = T.type.small.size - 0.5, tabular = true },
	}
end

local function chats(): any
	return ui.show(H.ai_enabled, function()
		return ui.column {
			ui.row {
				h = S.icon_button,
				mx = 10,
				pl = 4,
				items = "center",
				B.pressable {
					press_scale = 1,
					h = 22,
					px = 5,
					gap = 4,
					rounded = T.radius.sm,
					color = C.text_muted,
					hover = { bg = C.raised, color = C.text_secondary },
					role = "button",
					label = "Chats",
					on_click = function()
						chatsOpen:set(not chatsOpen:peek())
					end,
					ui.text { "Chats", text_size = T.type.small.size, weight = 500 },
					ui.div {
						rotate = ui.tween(chatsOpen, { from = -90, to = 0, duration = M.base, ease = M.ease.out }),
						Icons.icon("chevron_down", 10),
					},
				},
				ui.div { grow = 1 },
				Activity.button(),
				B.icon { icon = "compose", tooltip = "New chat", keys = "⌘⇧E", size = 13, on_click = Header.newChat },
			},
			ui.show(chatsOpen, function()
				return ui.each(recentChats, chatRow, {
					key = function(c: any)
						return c.id .. c.title .. c.updated
					end,
					enter = { opacity = { 0, 1 }, duration = M.fast, ease = M.ease.out },
					exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
				})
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

-- The tabs an agent opened, as one row per chat (subagents' tabs under their parent's): its orb (working, or done),
-- the chat and how many tabs; folded, so they don't fill the list. A click opens it (its tabs follow, indented); ×
-- closes them all. Once the chat is done they sleep (Rust releases them), and stay here until opened or closed.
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
		pl = 10,
		pr = 10,
		B.pressable {
			press_scale = 1,
			h = S.tab_row,
			w = function()
				return Sidebar.width() - 20
			end,
			pl = 10,
			pr = 3,
			gap = 10,
			rounded = T.radius.md,
			color = C.text_secondary,
			hover = { bg = C.raised, color = C.text },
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
				w = S.icon,
				h = S.icon,
				shrink = 0,
				items = "center",
				justify = "center",
				Orb {
					status = function()
						return if working:get() then "working" else "done"
					end,
					size = 14,
				},
			},
			ui.text {
				function()
					local title = chatTitle(g)
					return if title ~= "" then title else "Agent"
				end,
				grow = 1,
				min_w = 0,
				truncate = true,
				text_size = T.type.tab.size,
			},
			-- A set width, so the title doesn't move as the count and × swap.
			ui.row { w = 46, shrink = 0, justify = "end", ui.show(hovered, function()
				return B.icon { icon = "close", tooltip = "Close all", on_click = closeAll }
			end, function()
				return ui.text {
					function()
						local n = count()
						return n .. (if n == 1 then " tab" else " tabs")
					end,
					shrink = 0,
					pr = 2,
					color = C.text_faint,
					text_size = T.type.small.size,
					tabular = true,
				}
			end) },
			ui.div {
				w = 14,
				shrink = 0,
				items = "center",
				color = C.text_faint,
				rotate = ui.tween(open, { from = 0, to = 90, duration = M.base, ease = M.ease.out }),
				Icons.icon("chevron_right", 11),
			},
		},
	}
end

-- The profile new tabs of the current space open in (tracked).
local function spaceProfile(): string
	local p = H.space_profiles:get()[tostring(H.space:get())]
	return if p and H.profile(p) then p else "default"
end

-- The foot's profile switcher: the space's profile (its mark and name); its menu picks the profile new tabs of this
-- space open in.
local profileOpen = ui.state("sidebar_profile_open", false)
Sidebar.profileOpen = profileOpen
local function profileSwitcher(): any
	local function name(): string
		local p = H.profile(spaceProfile())
		return if p then p.name else "Default"
	end
	return Menu.menu {
		open = profileOpen,
		label = "Profile for new tabs",
		w = 240,
		placement = { side = "top", align = "end", offset = 6 },
		anchor = B.pressable(Tip.add({
			h = 26,
			pl = 3,
			pr = 3,
			gap = 6,
			shrink = 0,
			rounded = T.radius.pill,
			color = C.text_secondary,
			hover = { bg = C.raised, color = C.text },
			role = "button",
			label = function()
				return "Profile: " .. name()
			end,
			on_click = function()
				profileOpen:set(not profileOpen:peek())
			end,
			Profiles.mark(spaceProfile, 20),
			ui.show(function()
				return Sidebar.width() >= 300
			end, function()
				return ui.text { name, max_w = 72, truncate = true, text_size = T.type.label.size, weight = 500 }
			end),

		}, "Profile for new tabs")),
		build = function()
			local items = { Menu.header("NEW TABS OPEN IN") }
			for _, item in Profiles.menuItems(function(id: string)
				H.act("set_space_profile", id)
			end, spaceProfile()) do
				table.insert(items, item)
			end
			table.insert(items, Menu.separator())
			table.insert(items, Menu.item { label = "New profile…", icon = "plus", on_click = function()
				Settings.show("profiles")
			end })
			table.insert(items, Menu.item { label = "Manage profiles…", icon = "gear", on_click = function()
				Settings.show("profiles")
			end })
			return ui.column(items)
		end,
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

-- The sidebar's content, as tall as its column.
local height = ui.state("sidebar_height", 800)
function Sidebar.view(): any
	return ui.column {
		w = Sidebar.width,
		shrink = 0,
		h_full = true,
		gap = 4,
		on_resize = function(size: any)
			height:set(size.h)
		end,
		toolbar(),
		ui.column { gap = 4, omnibox() },
		pinnedGrid(),
		Bookmarks.section(Sidebar.width, function()
			return height:get()
		end),
		chats(),
		Tabtools.header(Sidebar.narrow),
		newTabRow(),
		ui.scroll {
			grow = 1,
			on_navigate = function(e: any)
				H.act("space_step", if e.direction == "forward" then 1 else -1)
			end,
			ui.each(Tabtools.rows, function(key: any): any
				if key == "split" then
					return splitRow()
				elseif type(key) == "string" and string.sub(key, 1, 1) == "a" then
					return agentGroupRow(tonumber(string.sub(key, 2)) :: number)
				elseif type(key) == "string" then
					return Tabtools.folderRow(tonumber(string.sub(key, 2)) :: number)
				end
				return tabRow(key)
			end, {
				key = function(id: any)
					return id
				end,
				gap = 1,
				pb = 8,
				-- Rows slide on a spring as the list moves, live while a tab is dragged over it (reduce motion: they jump).
				animate = if M.reduced then nil else { spring = T.reorderSpring() },
				enter = { opacity = { 0, 1 }, y = { -6, 0 }, duration = M.medium, ease = M.ease.enter },
				exit = { opacity = { 1, 0 }, y = { 0, -4 }, duration = M.exit, ease = M.ease.exit },
			}),
		},
		Working.view(),
		-- The foot: downloads, the space's name (its menu: spaces, the space's actions, the archive), the profile.
		ui.row {
			h = 36,
			mx = 8,
			mb = 4,
			items = "center",
			on_navigate = function(e: any)
				H.act("space_step", if e.direction == "forward" then 1 else -1)
			end,
			ui.row { w = 40, shrink = 0, Pages.downloads() },
			ui.row { grow = 1, min_w = 0, justify = "center", Tabtools.spacePicker(appMenuItems) },
			ui.row { w = 40, shrink = 0, justify = "end", profileSwitcher() },
		},
	}
end

-- The pointer on the left edge or over the peeking sidebar; it goes a moment after the pointer leaves both.
local edgeHot, sidebarHot = false, false
local function hoverChanged()
	if edgeHot then
		Sidebar.peek:set(true)
	elseif not sidebarHot then
		ui.after(220, function()
			if not edgeHot and not sidebarHot and not dragging:peek() then
				Sidebar.peek:set(false)
			end
		end)
	end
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
			ui.after(M.sidebar, function()
				dragging:set(false)
			end)
		end)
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
	-- While a drag resizes it the spacer follows the pointer at once (under the minimum too: the sidebar slides off
	-- over it); otherwise width changes (folding) ease.
	local spacer = ui.show(dragging, function()
		return ui.div {
			w = function()
				return if H.sidebar:get() then math.max(dragWidth:get(), 0) else 0
			end,
			shrink = 0,
			h_full = true,
		}
	end, function()
		return ui.div {
			w = function()
				return if H.sidebar:get() then Sidebar.width() else 0
			end,
			layout = "width",
			layout_duration = M.sidebar,
			layout_ease = M.ease.move,
			shrink = 0,
			h_full = true,
		}
	end)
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
		opacity = ui.tween(collapsing, { from = 1, to = 0.4, duration = M.base, ease = M.ease.out }),
		ui.column {
			h_full = true,
			w = Sidebar.width,
			hit = "target",
			x = ui.tween(shown, { from = -S.sidebar_max - 32, to = 0, duration = M.sidebar, ease = M.ease.enter }),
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
			-- Peeking too: dragged out from there, it docks.
			ui.show(shown, function()
				return Resize {
					value = dragWidth,
					min = 0,
					max = S.sidebar_max,
					default = S.sidebar,
					side = "right",
					label = "Sidebar width",
					on_start = function()
						dragWidth:set(H.sidebar_width:peek())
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
