--!strict
-- Spaces, pinned tabs, folders and tab groups, the archive, split view, peek and the ⌃Tab switcher, over the host
-- contract (contract.luau, "feat/tabs").
--   Tabtools.commands()        ⌃Tab, ⌃⇧Tab, ⌃1–9, Tidy Tabs, Pin Tab, Split View (menu bar + shortcuts)
--   Tabtools.header()          a slim row over the tabs: Tidy (and a tab dropped on it leaves its folder)
--   Tabtools.spacePicker(app)  the sidebar's foot: the space's name; its menu lists the spaces, the space's actions,
--                              then `app()`'s items (new tab, Settings, Quit…)
--   Tabtools.rows / pinned     the sidebar's rows below the pinned grid, and the grid's tabs (tracked)
--   Tabtools.folderRow(id)     a folder or tab group header, folding its rows
--   Tabtools.tabMenu(id)       a tab row's context menu (pin, split, Move to…)
--   Tabtools.overlay()         over the page card: the peek's frame, the switcher, split dividers
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Menu = require("../kit/menu")
local Popover = require("../kit/popover")
local Tip = require("../kit/tooltip")
local Sh = require("../kit/shaders")
local H = require("../host")
local AgentGroups = require("./agentgroups")

local C, S, M = T.color, T.size, T.motion
local Tabtools = {}
-- Set by the new-tab page (newtab.luau, which needs this module): give its field the keyboard.
Tabtools.focusNewTab = function() end
-- Set by sidebar.luau: all entry points must use the same peek reset and native resize hold.
Tabtools.toggleSidebar = function(_preference: boolean?) end
Tabtools.sidebarWidth = function(): number return H.sidebar_width:get() end

-- Space and group colours are names (tokens.luau `group_colors`, `group_tint`).
Tabtools.COLORS = T.group_colors
Tabtools.tint = T.group_tint

Tabtools.ICONS = { "circle", "home", "briefcase", "book", "code", "heart", "plane", "cart", "star", "bolt", "globe", "sparkle" }
local function spaceIcon(name: string?): string
	return if name and table.find(Tabtools.ICONS, name) then name else "circle"
end

local function host(url: string): string
	local h = string.match(url, "^%a+://([^/?#]+)") or url
	return (string.gsub(string.lower(h), "^www%.", ""))
end
Tabtools.host = host

local function ago(t: number): string
	local s = os.time() - t
	if s < 3600 then
		return math.max(1, s // 60) .. " min ago"
	elseif s < 86400 then
		return s // 3600 .. " h ago"
	end
	return s // 86400 .. " d ago"
end

-- An eyebrow: caps, tracked 8%, muted.
function Tabtools.caps(text: string, props: { [string]: any }?): any
	local p: { [any]: any } = props or {}
	p[1] = text
	p.color = p.color or C.text_muted
	p.text_size = T.type.caps.size
	p.weight = T.type.caps.weight
	p.letter_spacing = T.type.caps.size * 0.08
	return ui.text(p)
end
local caps = Tabtools.caps

-- A status mark: a small sharp square in the status colour (a string, or a function of one).
function Tabtools.mark(color: any): any
	return ui.div { w = 8, h = 8, shrink = 0, bg = color }
end

-- The sidebar's padding, and what a lifted row or tile and the slot it left look like (tabs, folders, bookmarks).
Tabtools.PAD = 12
function Tabtools.lifted(props: { [any]: any }): { [any]: any }
	props.items = "center"
	props.rounded = T.radius.md
	props.bg = C.selected
	props.border = 1
	props.border_color = C.line
	props.shadow = T.shadow.raised
	props.color = C.text
	return props
end
function Tabtools.slot(props: { [any]: any }): any
	props.absolute = true
	props.rounded = T.radius.md
	props.bg = C.line_subtle
	props.border = 1
	props.border_color = C.idle
	props.border_dash = { 4, 4 }
	props.pointer_events = false
	return ui.div(props)
end

function Tabtools.commands()
	ui.command { id = "switch_tab", title = "Next Recent Tab", menu = "Tab", key = "ctrl+tab", run = function()
		H.act("switch_tab")
	end }
	ui.command { id = "switch_tab_back", title = "Previous Recent Tab", menu = "Tab", key = "ctrl+shift+tab", run = function()
		H.act("switch_tab_back")
	end }
	for n = 1, 9 do
		ui.command { id = "space_" .. n, title = "Space " .. n, menu = "Tab", key = "ctrl+" .. n, run = function()
			H.act("space_index", n)
		end }
	end
	ui.command { id = "pin_tab", title = "Pin or Unpin Tab", menu = "Tab", run = function()
		H.act("pin_tab", {})
	end }
	ui.command { id = "split_tabs", title = "Split View", menu = "Tab", run = function()
		H.act("split_tabs")
	end }
	-- ⇧⌘\ (Rust runs it too while a page has the keyboard): the new pane's field takes the keys.
	ui.command { id = "split_new_tab", title = "Split with New Tab", menu = "View", key = "cmd+shift+\\", reserved = true,
		run = function()
			H.act("split_new_tab")
			Tabtools.focusNewTab()
		end }
	ui.command { id = "tidy_tabs", title = "Tidy Tabs", menu = "Tab", run = function()
		H.act("tidy_tabs")
	end }
end

-- ── Spaces ──────────────────────────────────────────────────────────────────────────────────────────────────────

local function currentSpace(): any
	local id = H.space:get()
	for _, s in H.spaces:get() do
		if s.id == id then
			return s
		end
	end
	return nil
end

-- The space editor: its name, mark and colour, each applied as it changes.
Tabtools.editOpen = ui.state("space_edit_open", false)
local editOpen = Tabtools.editOpen
local function spaceEditor(anchor: any): any
	return Popover {
		items = "stretch",
		open = editOpen,
		label = "Edit Space",
		w = 288,
		p = 16,
		gap = 12,
		placement = { side = "top", align = "start", offset = 6 },
		anchor = anchor,
		build = function()
			local s = currentSpace() or { id = 0, name = "", icon = "circle", color = "gray" }
			local name = ui.state("space_edit_name", s.name)
			name:set(s.name)
			local function save()
				local n = name:peek()
				if n ~= "" then
					H.act("edit_space", { id = s.id, name = n })
				end
			end
			local icons = {}
			for _, icon in Tabtools.ICONS do
				local on = ui.computed(function()
					local c = currentSpace()
					return c ~= nil and spaceIcon(c.icon) == icon
				end)
				table.insert(icons, B.pressable {
					w = 36,
					h = 36,
					justify = "center",
					rounded = T.radius.sm,
					label = icon,
					bg = ui.tween(on, { from = C.clear, to = C.selected, duration = M.fast }),
					color = function()
						return if on:get() then C.text else C.text_muted
					end,
					hover = { bg = C.raised },
					on_click = function()
						H.act("edit_space", { id = s.id, icon = icon })
					end,
					Icons.icon(icon, 16),
				})
			end
			local swatches = {}
			for _, color in Tabtools.COLORS do
				local on = ui.computed(function()
					local c = currentSpace()
					return c ~= nil and (c.color or "gray") == color
				end)
				table.insert(swatches, B.pressable {
					w = 24,
					h = 24,
					rounded = T.radius.xs,
					label = color,
					bg = Tabtools.tint(color),
					border = 2,
					border_color = ui.tween(on, { from = C.clear, to = C.text, duration = M.fast }),
					on_click = function()
						H.act("edit_space", { id = s.id, color = color })
					end,
				})
			end
			return ui.column {
				gap = 12,
				ui.text { "Space", text_size = T.type.title.size + 2, weight = T.type.title.weight },
				ui.input {
					label = "Space name",
					value = name,
					h = S.field + 4,
					px = 12,
					rounded = T.radius.md,
					bg = C.inset,
					border = 1.5,
					border_color = C.line,
					color = C.text,
					text_size = T.type.body.size,
					focus = { border_color = C.accent },
					caret_color = C.accent,
					on_blur = save,
					on_key = function(e)
						if e.key == "Enter" then
							save()
							editOpen:set(false)
							return true
						end
						return false
					end,
				},
				caps("MARK"),
				ui.grid { cols = 6, gap = 6, table.unpack(icons) },
				caps("COLOUR"),
				ui.row { gap = 8, table.unpack(swatches) },
			}
		end,
	}
end

-- Tidy Tabs: the agent sorts the space's loose tabs into groups. While it works it is an accent pill, its mark
-- pulsing.
local function tidyButton(): any
	return ui.switch(function()
		return if H.tidying:get() then "busy" else "idle"
	end, {
		idle = function()
			return B.pressable(Tip.add({
				h = 20,
				px = 6,
				gap = 6,
				rounded = T.radius.xs,
				color = C.text_muted,
				hover = { bg = C.field, color = C.text },
				role = "button",
				label = "Tidy",
				on_click = function()
					H.act("tidy_tabs")
				end,
				Tabtools.mark(C.idle),
				ui.text { "Tidy", text_size = T.type.small.size },
			}, "Tidy tabs into groups"))
		end,
		busy = function()
			local mark = ui.ref()
			return ui.row {
				h = 20,
				mr = 6,
				px = 8,
				gap = 6,
				items = "center",
				rounded = T.radius.pill,
				bg = C.accent_wash,
				border = 1,
				border_color = C.accent,
				color = C.text,
				text_size = T.type.small.size,
				weight = 600,
				label = "Tidying tabs",
				ui.div {
					ref = mark,
					w = 8,
					h = 8,
					shrink = 0,
					bg = C.accent,
					on_mount = function()
						if not M.reduced then
							anime.animate(mark, { opacity = { 1, 0.3 }, duration = 600, loop = true, alternate = true, ease = M.ease.move })
						end
					end,
				},
				ui.text { "Tidying" },
			}
		end,
	})
end

-- A slim row over the space's tabs: Tidy on the right (`narrow`: only while it works). A tab dropped on it leaves its
-- folder (or the pinned grid) and goes first in the space.
function Tabtools.header(narrow: () -> boolean): any
	local over = ui.use_state(false)
	return ui.row {
		h = 24,
		shrink = 0,
		mx = Tabtools.PAD,
		pl = 10,
		pr = 4,
		items = "center",
		rounded = T.radius.xs,
		bg = function()
			return if over:get() then C.accent_wash else C.clear
		end,
		on_navigate = function(e: any)
			H.act("space_step", if e.direction == "forward" then 1 else -1)
		end,
		drop_when = function(p: any)
			return type(p) == "table" and p.tab ~= nil
		end,
		on_drag_over = function()
			Tabtools.leaveList()
			over:set(true)
		end,
		on_drag_leave = function()
			over:set(false)
		end,
		on_drop = function(p: any)
			over:set(false)
			H.act("move_to_space", { tab = p.tab, space = H.space:peek() })
		end,
		-- Named like Bookmarks and Chats above it, so the tabs read as a section and Tidy as its action.
		caps("TABS"),
		ui.div { grow = 1 },
		ui.show(function()
			return not narrow() or H.tidying:get()
		end, tidyButton),
	}
end

-- ── The archive ─────────────────────────────────────────────────────────────────────────────────────────────────

local HOURS = { { 0, "Never" }, { 6, "6 h" }, { 12, "12 h" }, { 24, "1 day" }, { 168, "1 week" } }

Tabtools.archiveOpen = ui.state("archive_open", false)
local archiveOpen = Tabtools.archiveOpen
-- The archive button and its popover; `anchor` in the button's place (the sidebar foot's ⋯ when it's narrow).
function Tabtools.archive(anchor: any?): any
	return Popover {
		items = "stretch",
		open = archiveOpen,
		label = "Archive",
		w = 340,
		p = 16,
		gap = 0,
		placement = { side = "top", align = "start", offset = 6 },
		anchor = anchor or B.icon { icon = "archive", tooltip = "Archive", on_click = function()
			archiveOpen:set(not archiveOpen:peek())
		end },
		build = function()
			local hours = {}
			for _, h in HOURS do
				local on = ui.computed(function()
					return H.archive_hours:get() == h[1]
				end)
				table.insert(hours, B.pressable {
					press_scale = 1,
					h = 32,
					grow = 1,
					justify = "center",
					rounded = 6,
					text_size = T.type.note.size,
					weight = function()
						return if on:get() then 600 else 400
					end,
					bg = ui.tween(on, { from = C.clear, to = C.selected, duration = M.fast }),
					color = ui.tween(on, { from = C.text_muted, to = C.text, duration = M.fast }),
					hover = { color = C.text },
					on_click = function()
						H.act("set_archive_hours", h[1])
					end,
					ui.text { h[2] },
				})
			end
			return ui.column {
				gap = 12,
				ui.row {
					h = 28,
					items = "center",
					ui.text { "Archive", grow = 1, text_size = T.type.title.size + 2, weight = T.type.title.weight },
					ui.show(function()
						return #H.archive:get() > 0
					end, function()
						return B.button { "Clear", tone = "ghost", size = "sm", color = C.text_muted, text_size = T.type.note.size, on_click = function()
							H.act("clear_archive")
						end }
					end),
				},
				ui.text {
					function()
						local h = H.archive_hours:get()
						return if h == 0 then "Tabs stay open until you close them." else "Tabs unused this long close into the archive. Pinned tabs stay."
					end,
					color = C.text_muted,
					text_size = T.type.note.size,
					wrap = true,
				},
				ui.row { h = 40, p = 4, rounded = T.radius.md, bg = C.inset, table.unpack(hours) },
				ui.div { h = 1, bg = C.line },
				ui.show(function()
					return #H.archive:get() == 0
				end, function()
					return ui.column {
						py = 12,
						items = "center",
						gap = 8,
						color = C.text_faint,
						Icons.icon("archive", 20),
						ui.text { "Nothing archived", color = C.text_muted, text_size = T.type.small.size },
					}
				end, function()
					return ui.column {
						ui.each(ui.computed(function()
							local list = {}
							for i, a in H.archive:get() do
								if i <= 12 then
									table.insert(list, { i = i, url = a.url, title = a.title, closed = a.closed })
								end
							end
							return list
						end), function(a: any): any
							-- The hover fill reaches 8 past the row's content, so the content stays on the panel's margin.
							return B.pressable {
								press_scale = 1,
								mx = -8,
								h = 48,
								px = 8,
								gap = 12,
								rounded = T.radius.sm,
								hover = { bg = C.raised },
								label = "Restore " .. a.title,
								on_click = function()
									H.act("restore_archived", a.i - 1)
								end,
								ui.div { color = C.text_muted, Icons.icon("globe", 16) },
								ui.column {
									grow = 1,
									min_w = 0,
									gap = 2,
									ui.text { if a.title ~= "" then a.title else a.url, truncate = true, weight = 600 },
									ui.text { host(a.url) .. " · " .. ago(a.closed), truncate = true, color = C.text_muted, text_size = T.type.small.size },
								},
								ui.div { color = C.text_muted, Icons.icon("reload", 14) },
							}
						end, { key = function(a: any)
							return a.url .. a.closed
						end, gap = 12 }),
					}
				end),
			}
		end,
	}
end

-- The sidebar's foot: a mark per space (⌃1–9), a new space, the archive and `extra`
-- (search and downloads).
local function newSpace()
	H.act("new_space", {})
	ui.after(60, function()
		editOpen:set(true)
	end)
end

-- The foot's space name ▴: its menu lists every space (⌃1–9), then the space's own actions. The space editor and
-- the archive open from it too.
local pickerOpen = ui.state("space_picker_open", false)
Tabtools.pickerOpen = pickerOpen
function Tabtools.spacePicker(appItems: () -> { any }): any
	local function later(f: () -> ()): () -> ()
		return function()
			ui.after(M.overlay_exit + 20, f)
		end
	end
	return spaceEditor(Tabtools.archive(Menu.menu {
		open = pickerOpen,
		label = "Spaces",
		-- Centred over the sidebar's centred space name: 8 in from the window's edge, as drawn.
		w = 248,
		placement = { side = "top", align = "center", offset = 6 },
		anchor = B.pressable(Tip.add({
			h = 28,
			px = 6,
			gap = 8,
			min_w = 0,
			shrink = 1,
			items = "center",
			rounded = T.radius.sm,
			color = C.text,
			hover = { bg = C.field },
			role = "button",
			label = "Spaces",
			on_click = function()
				pickerOpen:set(not pickerOpen:peek())
			end,
			on_double_click = function()
				editOpen:set(true)
			end,
			Tabtools.mark(function()
				local s = currentSpace()
				return Tabtools.tint(s and s.color)
			end),
			ui.text {
				function()
					local s = currentSpace()
					return if s then s.name else "Space"
				end,
				min_w = 0,
				truncate = true,
				weight = T.type.label.weight,
				text_size = T.type.label.size,
			},
			ui.div { shrink = 0, color = C.text_muted, Icons.icon("chevron_up", 12) },
		}, "Spaces")),
		build = function()
			local items = { Menu.header("SPACES") }
			local current = H.space:peek()
			for i, s in H.spaces:peek() do
				table.insert(items, Menu.item {
					label = s.name,
					icon = spaceIcon(s.icon),
					shortcut = if i <= 9 then "⌃" .. i else nil,
					checked = s.id == current,
					on_click = function()
						H.act("switch_space", s.id)
					end,
				})
			end
			local split = #H.split:peek().tabs > 0
			table.insert(items, Menu.item { label = "New Space", icon = "plus", on_click = newSpace })
			table.insert(items, Menu.item { label = "Edit Space…", icon = "pencil", on_click = later(function()
				editOpen:set(true)
			end) })
			table.insert(items, Menu.separator())
			table.insert(items, Menu.item { label = "Tidy Tabs", icon = "sparkle", on_click = function()
				H.act("tidy_tabs")
			end })
			table.insert(items, Menu.item { label = "New Tab Group", icon = "folder", on_click = function()
				H.act("new_folder", { name = "Group", color = "blue" })
			end })
			table.insert(items, Menu.item { label = "New Pinned Folder", icon = "pin", on_click = function()
				H.act("new_folder", { name = "Folder", pinned = true })
			end })
			table.insert(items, Menu.item { label = if split then "Close Split View" else "Split View", icon = "columns", on_click = function()
				H.act(if split then "close_split" else "split_tabs")
			end })
			table.insert(items, Menu.item { label = "Archive", icon = "archive", on_click = later(function()
				archiveOpen:set(true)
			end) })
			table.insert(items, Menu.separator())
			table.insert(items, Menu.item { label = "Delete Space", icon = "trash", danger = true, disabled = #H.spaces:peek() < 2,
				on_click = function()
					H.act("delete_space", H.space:peek())
				end })
			for _, item in appItems() do
				table.insert(items, item)
			end
			return ui.column(items)
		end,
	}))
end

-- ── Sidebar rows ────────────────────────────────────────────────────────────────────────────────────────────────

-- The split's tabs (tracked) while any of them shows in the current space, else none.
Tabtools.splitTabs = ui.computed(function(): { number }
	local tabs = H.split:get().tabs
	for _, id in tabs do
		local t = H.tab(id) :: any
		if t and t.visible ~= false then
			return tabs
		end
	end
	return {}
end)
function Tabtools.inSplit(id: number): boolean
	return table.find(H.split:get().tabs, id) ~= nil
end
-- A tab opened from a bookmark that is still there: the bookmark's row stands for it (features/bookmarks).
local function inBookmark(id: number): boolean
	local t = H.tab(id) :: any
	if t == nil or t.bookmark == nil then
		return false
	end
	for _, b in H.bookmarks:get() do
		if b.id == t.bookmark then
			return true
		end
	end
	return false
end
local function inGrid(id: number): boolean
	local t = H.tab(id) :: any
	return t ~= nil and t.pinned and t.folder == nil
end

-- An agent's tab that goes in its chat's group row (tracked): the group (the top chat of the agent's tree), else nil.
-- Tabs the user moved into a folder or pinned are left where they are.
function Tabtools.agentGroup(id: number): number?
	local t = H.tab(id) :: any
	if t and t.agent_group and t.folder == nil and not t.pinned then
		return t.agent_group
	end
	return nil
end

-- Agent groups opened (group id as text → true); folded by default, so an agent's tabs don't fill the list.
Tabtools.agentOpen = ui.state("agent_groups_open", {} :: { [string]: boolean })

-- How far the rows inside `folder` sit in, in points (tracked): 12 under a tab group's header (their bar follows),
-- 18 under a folder's (in line with its icon).
local GROUP_IN, FOLDER_IN = 12, 18
function Tabtools.folderInset(folder: number?): number
	local x = 0
	local f = if folder then H.folder(folder) else nil
	while f do
		x += if f.color then GROUP_IN else FOLDER_IN
		f = if f.parent then H.folder(f.parent) else nil
	end
	return x
end

-- How far a tab row sits in: its folders, and in an agent group one step (a subagent's tab two).
function Tabtools.inset(id: number): number
	local t = H.tab(id) :: any
	if not t then
		return 0
	end
	local g = Tabtools.agentGroup(id)
	if g then
		return if t.agent_chat ~= g then 2 * GROUP_IN else GROUP_IN
	end
	return Tabtools.folderInset(t.folder)
end

-- The tabs of agent group `g` in the list (tracked): the chat's own first, then its subagents'.
function Tabtools.agentTabs(g: number): { number }
	local own, sub = {}, {}
	for _, key in H.rows:get() do
		if type(key) == "number" and Tabtools.agentGroup(key) == g then
			table.insert(if (H.tab(key) :: any).agent_chat == g then own else sub, key)
		end
	end
	for _, id in sub do
		table.insert(own, id)
	end
	return own
end

-- The folder or tab group being dragged (its id), 0 when none.
Tabtools.draggingFolder = ui.state("folder_dragging", 0)

-- How deep a row of the list sits: a folder header at its parent's depth, a tab at its folder's.
local function rowDepth(key: any): number
	if type(key) == "number" then
		local t = H.tab(key) :: any
		return if t then Tabtools.depth(t.folder) else 0
	elseif type(key) == "string" and string.sub(key, 1, 1) == "f" then
		local f = H.folder(tonumber(string.sub(key, 2)) :: number)
		return if f then Tabtools.depth(f.parent) else 0
	end
	return 0
end

-- Where a tab dragged over the list would land: just before `key`'s row, or after it. The rows make room for it as
-- it moves (Tabtools.rows puts it there); nil: where it is.
-- A dragged folder moves as its header's key ("f<id>").
Tabtools.listPreview = ui.state("list_preview", nil :: { tab: any, key: any, after: boolean }?)

-- The rows under the pinned grid (tracked): the split first, then the pinned area's folders (with their tabs), then
-- the current space. A number is a tab id; "f<id>" is a folder's header; "a<chat>" an agent group's row (its tabs
-- follow while it is open, else only the active one); "split" is the split's one row. Pinned tabs outside folders
-- are the grid's.
Tabtools.rows = ui.computed(function(): { any }
	local split = Tabtools.splitTabs:get()
	local base = {}
	for _, key in H.rows:get() do
		if not (type(key) == "number" and (table.find(split, key) or inGrid(key) or inBookmark(key))) then
			table.insert(base, key)
		end
	end
	local open = Tabtools.agentOpen:get()
	local list = AgentGroups(base, H.tab :: any, open)
	if #split > 0 then
		table.insert(list, 1, "split")
	end
	-- A folder or group dragged: folded while it moves (its rows under it go), so it moves as one row.
	local dragged = Tabtools.draggingFolder:get()
	if dragged ~= 0 then
		local at = table.find(list, "f" .. dragged)
		if at then
			local d = rowDepth(list[at])
			while list[at + 1] ~= nil and rowDepth(list[at + 1]) > d do
				table.remove(list, at + 1)
			end
		end
	end
	local preview = Tabtools.listPreview:get()
	if preview then
		local from = table.find(list, preview.tab)
		if from then
			table.remove(list, from)
		end
		local at = table.find(list, preview.key)
		if at and preview.after then
			-- After a folder: after its rows too.
			local d = rowDepth(list[at])
			at += 1
			while type(preview.key) == "string" and list[at] ~= nil and rowDepth(list[at]) > d do
				at += 1
			end
			table.insert(list, at, preview.tab)
		elseif at then
			table.insert(list, at, preview.tab)
		elseif from then
			table.insert(list, from, preview.tab)
		end
	end
	return list
end)

-- A tab dragged over tab row `key` (`y` the pointer's height in it, 0 to 1): past the row's middle it takes that
-- row's place, the rows between sliding over (after it when it comes from above, before it from below, so the row
-- under the pointer is the dragged one's). Turning back, it takes half a row again to swap back.
function Tabtools.dragOverRow(src: any, key: any, y: number)
	if src == key then
		return
	end
	local list = Tabtools.rows:peek()
	local from, to = table.find(list, src), table.find(list, key)
	local after = from ~= nil and to ~= nil and from < to
	if from ~= nil and to ~= nil and (if after then y < 0.5 else y > 0.5) then
		return
	end
	local cur = Tabtools.listPreview:peek()
	if not cur or cur.tab ~= src or cur.key ~= key or cur.after ~= after then
		Tabtools.listPreview:set({ tab = src, key = key, after = after })
	end
end

-- A folder or tab group dropped on the list: it goes where the rows showed it, among its sibling folders.
function Tabtools.dropFolderInList(folder: number)
	local at = Tabtools.listPreview:peek()
	Tabtools.listPreview:set(nil)
	if at and at.tab == "f" .. folder and type(at.key) == "string" then
		local dst = tonumber(string.sub(at.key, 2))
		H.act("move_folder", if at.after then { folder = folder, after = dst } else { folder = folder, before = dst })
	end
end

-- The drag left the list for another target (a folder, the grid, Bookmarks, the page): the rows go back.
function Tabtools.leaveList()
	if Tabtools.listPreview:peek() ~= nil then
		Tabtools.listPreview:set(nil)
	end
end

-- Let go over the list: the tab goes where the rows showed it.
function Tabtools.dropInList(src: number)
	local at = Tabtools.listPreview:peek()
	Tabtools.listPreview:set(nil)
	if at and at.tab == src then
		H.act("move_tab", if at.after then { tab = src, after = at.key } else { tab = src, before = at.key })
	end
end

-- The split row's context menu; `id` the cell's tab, nil for the row itself.
function Tabtools.splitMenu(id: number?): { any }
	local items = {
		ui.menu_item { "Separate Tabs", on_click = function()
			H.act("close_split")
		end },
	}
	if id then
		table.insert(items, ui.menu_item { "Remove From Split", on_click = function()
			H.act("unsplit_tab", id)
		end })
		local t = H.tab(id) :: any
		if t and not t.pinned then
			table.insert(items, ui.menu_item { "Close Tab", on_click = function()
				H.act("close_tab", id)
			end })
		end
	end
	return items
end

-- The tab being dragged (its id), nil when none: drop zones that only show during a drag (the page's split zones)
-- read it.
Tabtools.dragging = ui.state("tab_dragging", nil :: number?)
-- The folder a dragged tab is over (0: none), lit; and the half of the page it is over ("left", "right", "").
Tabtools.dropFolder = ui.state("drop_folder", 0)
Tabtools.splitSide = ui.state("split_side", "")
-- Tabs dropped beside the page so far: the split preview is built again at each, so it doesn't ease away.
Tabtools.splitDrops = ui.state("split_drops", 0)
-- A dragged tab's chip tilts a little over the page, where letting go splits it (degrees, for `rotate`). A plain
-- value, not a tween: the drag preview is drawn outside the window's tree and has no frame clock to ease on.
function Tabtools.chipTilt(): number
	return if Tabtools.splitSide:get() ~= "" then 4 else 0
end
-- Where a tab dragged over the pinned grid would land: `before` that tile (0: last). The grid shows it there.
Tabtools.pinPreview = ui.state("pin_preview", nil :: { tab: number, before: number }?)

-- The pinned grid's tabs (tracked): the space's profile's pinned tabs outside folders, with a tab dragged over it where it would land.
Tabtools.pinned = ui.computed(function(): { number }
	local preview = Tabtools.pinPreview:get()
	local ids = {}
	for _, t in H.tabs:get() do
		local p = t :: any
		if p.pinned and p.folder == nil and p.visible ~= false and not (preview and preview.tab == t.id) then
			table.insert(ids, t.id)
		end
	end
	if preview then
		local at = table.find(ids, preview.before) or #ids + 1
		table.insert(ids, at, preview.tab)
	end
	return ids
end)

-- How deep a folder sits (0 at the top), and the tab group a folder is in (its own colour first), tracked.
function Tabtools.depth(folder: number?): number
	local d = 0
	local f = if folder then H.folder(folder) else nil
	while f do
		d += 1
		f = if f.parent then H.folder(f.parent) else nil
	end
	return d
end
function Tabtools.group(folder: number?): string?
	local f = if folder then H.folder(folder) else nil
	while f do
		if f.color then
			return f.color
		end
		f = if f.parent then H.folder(f.parent) else nil
	end
	return nil
end

-- What a drop of tab `src` on tab `dst` does: `src` goes just before it, in its folder, space or the pinned grid.
function Tabtools.dropOnTab(src: number, dst: number)
	if src ~= dst then
		H.act("move_tab", { tab = src, before = dst })
	end
end

local renaming = ui.state("folder_renaming", 0)

function Tabtools.folderRow(id: number): any
	local function folder()
		return H.folder(id)
	end
	local open = ui.computed(function()
		local f = folder()
		return f ~= nil and f.open
	end)
	local over = ui.computed(function()
		return Tabtools.dropFolder:get() == id
	end)
	local name = ui.use_state("")
	local function color(alpha: number?): string?
		local f = folder()
		return if f and f.color then Tabtools.tint(f.color, alpha) else nil
	end
	local function commit()
		local n = name:peek()
		if n ~= "" then
			H.act("edit_folder", { id = id, name = n })
		end
		renaming:set(0)
	end
	-- Another folder of the same space (or pinned area) and parent: a dragged one moves among them.
	local function sibling(other: number): boolean
		local a, b = folder(), H.folder(other)
		return other ~= id and a ~= nil and b ~= nil and a.space == b.space and a.pinned == b.pinned and a.parent == b.parent
	end
	-- Dragged: its place stays open in the list (the lifted copy follows the pointer), its rows folded meanwhile.
	local lifted = ui.computed(function()
		return Tabtools.draggingFolder:get() == id
	end)
	local function inset(): number
		local f = folder()
		return Tabtools.PAD + Tabtools.folderInset(f and f.parent)
	end
	return ui.row {
		relative = true,
		pl = inset,
		pr = Tabtools.PAD,
		ui.show(lifted, function()
			return Tabtools.slot { left = inset, right = Tabtools.PAD, top = 0, bottom = 0 }
		end),
		B.pressable {
		press_scale = 1,
		opacity = ui.tween(lifted, { from = 1, to = 0, duration = M.fast, ease = M.ease.out }),
		on_drag = function()
			Tabtools.draggingFolder:set(id)
			return { folder = id }
		end,
		-- Let go anywhere: it goes where the rows show it.
		on_drag_end = function()
			Tabtools.dropFolderInList(id)
			Tabtools.draggingFolder:set(0)
		end,
		drag_preview = function()
			local f = folder()
			return ui.row(Tabtools.lifted {
				w = Tabtools.sidebarWidth() - Tabtools.PAD - inset(),
				h = S.tab_row,
				px = 10,
				gap = 10,
				opacity = 0.92,
				ui.div { w = 8 },
				if f and f.color then ui.div { w = 10, h = 10, shrink = 0, bg = color() } else Icons.icon("folder", 16),
				ui.text { if f then f.name else "", grow = 1, truncate = true, text_size = T.type.tab.size,
					weight = T.type.label.weight },
			})
		end,
		h = S.tab_row,
		grow = 1,
		min_w = 0,
		px = 8.5,
		gap = 10,
		rounded = T.radius.md,
		-- A tab group wears a wash of its colour; a tab dragged over the row lights it in the accent (the tab goes
		-- inside; a folded one opens as the drag rests on it).
		bg = function()
			if over:get() then
				return C.accent_wash
			end
			return color(0.12) or C.clear
		end,
		border = 1.5,
		border_color = function()
			return if over:get() then C.accent else C.clear
		end,
		hover = { bg = C.field },
		label = function()
			local f = folder()
			return if f then f.name else ""
		end,
		expanded = open,
		on_click = function()
			local f = folder()
			if f then
				H.act("edit_folder", { id = id, open = not f.open })
			end
		end,
		on_double_click = function()
			local f = folder()
			name:set(if f then f.name else "")
			renaming:set(id)
		end,
		-- A tab (it goes inside), or a sibling folder (it moves past this one at its middle, as tab rows do).
		drop_when = function(p: any)
			return type(p) == "table" and (p.tab ~= nil or (p.folder ~= nil and (p.folder == id or sibling(p.folder))))
		end,
		on_drag_over = function(p: any, e: any)
			if p.folder then
				Tabtools.dragOverRow("f" .. p.folder, "f" .. id, e.local_y / e.h)
				return
			end
			Tabtools.leaveList()
			Tabtools.dropFolder:set(id)
		end,
		on_drag_leave = function()
			if Tabtools.dropFolder:peek() == id then
				Tabtools.dropFolder:set(0)
			end
		end,
		on_drop = function(p: any)
			-- A folder: its on_drag_end moves it.
			if p.tab then
				Tabtools.dropFolder:set(0)
				H.act("move_to_folder", { tab = p.tab, folder = id })
			end
		end,
		on_drag_spring = function(p: any)
			if not p.tab then
				return false
			end
			H.act("edit_folder", { id = id, open = true })
			return true
		end,
		context_menu = function()
			local f = folder()
			local colors = {}
			for _, c in Tabtools.COLORS do
				table.insert(colors, ui.menu_item { string.upper(string.sub(c, 1, 1)) .. string.sub(c, 2), on_click = function()
					H.act("edit_folder", { id = id, color = c })
				end })
			end
			table.insert(colors, ui.menu_item { "None (a Folder)", on_click = function()
				H.act("edit_folder", { id = id, color = false })
			end })
			return {
				ui.menu_item { "Rename", on_click = function()
					name:set(if f then f.name else "")
					renaming:set(id)
				end },
				Menu.submenu { label = "Colour", open = ui.state("folder_color_sub", false), table.unpack(colors) },
				ui.menu_item { "New Folder Inside", on_click = function()
					H.act("new_folder", { name = "Folder", pinned = f ~= nil and f.pinned, parent = id })
				end },
				ui.menu_item { if f and f.color then "Ungroup" else "Delete Folder", on_click = function()
					H.act("delete_folder", id)
				end },
			}
		end,
		-- The chevron turns as the folder folds; its rows come and go with the list's motion.
		ui.div {
			w = 8,
			shrink = 0,
			items = "center",
			justify = "center",
			color = C.text_muted,
			rotate = ui.tween(open, { from = 0, to = 90, duration = M.base, ease = M.ease.out }),
			Icons.icon("chevron_right", 12),
		},
		-- A tab group's mark: a square in its colour; a folder's: the folder.
		ui.show(function()
			local f = folder()
			return f ~= nil and f.color ~= nil
		end, function()
			return ui.div { w = 10, h = 10, shrink = 0, bg = color }
		end, function()
			return ui.div { shrink = 0, color = C.text_muted, Icons.icon("folder", 16) }
		end),
		ui.show(function()
			return renaming:get() == id
		end, function()
			return ui.input {
				label = "Folder name",
				value = name,
				grow = 1,
				h = 24,
				px = 4,
				rounded = T.radius.xs,
				bg = C.inset,
				border = 1.5,
				border_color = C.accent,
				color = C.text,
				caret_color = C.accent,
				text_size = T.type.tab.size,
				autofocus = true,
				on_blur = commit,
				on_key = function(e)
					if e.key == "Enter" then
						commit()
						return true
					elseif e.key == "Escape" then
						renaming:set(0)
						return true
					end
					return false
				end,
			}
		end, function()
			-- A group's name in its colour, semibold (white while a tab is over it); a folder's muted.
			return ui.text {
				function()
					local f = folder()
					return if f then f.name else ""
				end,
				grow = 1,
				truncate = true,
				text_size = T.type.tab.size,
				weight = function()
					return if color() then T.type.label.weight else T.type.tab.weight
				end,
				color = function()
					if over:get() then
						return C.text
					end
					return color() or C.text_muted
				end,
			}
		end),
		ui.text {
			function()
				local n = 0
				for _, t in H.tabs:get() do
					if (t :: any).folder == id then
						n += 1
					end
				end
				return if n > 0 then tostring(n) else ""
			end,
			color = C.text_muted,
			text_size = T.type.small.size,
			tabular = true,
		},
	},
	}
end

-- A tab row's context menu (sidebar.luau `context_menu`).
function Tabtools.tabMenu(id: number): { any }
	local tab = H.tab(id) :: any
	if not tab then
		return {}
	end
	local moves = {}
	for _, s in H.spaces:peek() do
		if s.id ~= tab.space or tab.pinned then
			table.insert(moves, ui.menu_item { s.name, on_click = function()
				H.act("move_to_space", { tab = id, space = s.id })
			end })
		end
	end
	local folders = {}
	for _, f in H.folders:peek() do
		if f.id ~= tab.folder and f.space == H.space:peek() then
			table.insert(folders, ui.menu_item { f.name, on_click = function()
				H.act("move_to_folder", { tab = id, folder = f.id })
			end })
		end
	end
	local items = {
		ui.menu_item { if tab.pinned then "Unpin Tab" else "Pin Tab", on_click = function()
			H.act("pin_tab", { id = id, pinned = not tab.pinned })
		end },
		ui.menu_item { "Split With Current Tab", on_click = function()
			local active = H.active()
			if active and active.id ~= id then
				H.act("split_tabs", { active.id, id })
			end
		end },
		ui.menu_item { "New Group With Tab", on_click = function()
			H.act("new_folder", { name = "Group", color = "blue", tabs = { id } })
		end },
	}
	if #moves > 0 then
		table.insert(items, Menu.submenu { label = "Move to Space", open = ui.state("tab_menu_spaces", false), table.unpack(moves) })
	end
	if #folders > 0 then
		table.insert(items, Menu.submenu { label = "Move to Folder", open = ui.state("tab_menu_folders", false), table.unpack(folders) })
	end
	if tab.folder then
		table.insert(items, ui.menu_item { "Remove From Folder", on_click = function()
			H.act("move_to_folder", { tab = id })
		end })
	end
	-- A pinned tab's close only unloads its page; this one closes it for good.
	table.insert(items, ui.menu_item { if tab.pinned then "Close and Unpin" else "Close Tab", on_click = function()
		if tab.pinned then
			H.act("pin_tab", { id = id, pinned = false })
		end
		H.act("close_tab", id)
	end })
	return items
end

-- ── Over the page card ──────────────────────────────────────────────────────────────────────────────────────────

-- The peek: Rust shows its page 20 points in from the card's sides and bottom and 74 from its top (tabs.rs
-- PEEK_INSET); this dims the rest of the card around it, frames it, and puts its header (the title, the address,
-- Open as Tab) in the top margin, a raised card of its own.
local function peekFrame(): any
	local P, TOP = 20, 74
	local function band(props: { [string]: any }): any
		props.absolute = true
		props.bg = C.scrim
		props.pointer_events = true
		props.on_click = function()
			H.act("close_peek")
		end
		return ui.div(props)
	end
	return ui.show(function()
		local p = H.peek:get() :: any
		return p ~= nil and p.popup == nil
	end, function()
		local ref = ui.ref()
		return ui.div {
			ref = ref,
			absolute = true,
			left = 0,
			right = 0,
			top = 0,
			bottom = 0,
			on_mount = function()
				if not M.reduced then
					anime.animate(ref, { opacity = { 0, 1 }, duration = M.medium, ease = M.ease.out })
				end
			end,
			band { left = 0, right = 0, top = 0, h = TOP },
			band { left = 0, w = P, top = TOP, bottom = P },
			band { right = 0, w = P, top = TOP, bottom = P },
			band { left = 0, right = 0, bottom = 0, h = P },
			-- A hairline just outside the page.
			ui.div {
				absolute = true,
				left = P - 1,
				right = P - 1,
				top = TOP - 1,
				bottom = P - 1,
				border = 1,
				border_color = C.line,
				pointer_events = false,
			},
			ui.row {
				absolute = true,
				left = P,
				right = P,
				top = 14,
				h = 48,
				pl = 16,
				pr = 10,
				gap = 10,
				items = "center",
				rounded = T.radius.lg,
				bg = C.elevated,
				border = 1,
				border_color = C.line,
				shadow = T.shadow.raised,
				pointer_events = true,
				ui.div { color = C.accent_text, Icons.icon("eye", 14) },
				ui.text {
					function()
						local p = H.peek:get()
						return if p then p.title else ""
					end,
					shrink = 1,
					truncate = true,
					weight = T.type.label.weight,
					text_size = T.type.label.size,
				},
				ui.text {
					function()
						local p = H.peek:get()
						return if p then host(p.url) else ""
					end,
					grow = 1,
					truncate = true,
					color = C.text_muted,
					text_size = T.type.note.size,
				},
				ui.show(function()
					local p = H.peek:get()
					return p ~= nil and p.loading
				end, function()
					return ui.div(Sh.fill({ w = 40, h = 4, rounded = 2, bg = C.field }, Sh.recipe.loading, C.accent, 0.8))
				end),
				B.button { "Open as Tab", size = "sm", icon = "external", on_click = function()
					H.act("peek_to_tab")
				end },
				B.icon { icon = "close", tooltip = "Close", keys = "esc", on_click = function()
					H.act("close_peek")
				end },
			},
		}
	end)
end

-- An extension's popup: a small card by the top left, sized to its page as Chrome sizes popups. Rust shows the page
-- 12 points in from the left and 60 from the top (tabs.rs POPUP_INSET), over everything Kite draws there; so this
-- draws only around it: the page under the popup (hidden: its picture, dimmed) in four bands, where a click closes
-- the popup as in Chrome, a slim header above it (the extension's name, Open as Tab, close), and a hairline frame.
local function popupFrame(): any
	local X, TOP, HEAD = 12, 60, 40
	local function popup(): any
		local p = H.peek:get() :: any
		return p and p.popup
	end
	-- A band of the backdrop at (left, top): the picture is laid at the content's size and shifted, so the four bands
	-- line up as one picture.
	local function band(rect: () -> (number, number, number, number)): any
		local function get(i: number): number
			local a, b, c, d = rect()
			return ({ a, b, c, d })[i]
		end
		return ui.div {
			absolute = true,
			left = function()
				return get(1)
			end,
			top = function()
				return get(2)
			end,
			w = function()
				return math.max(get(3), 0)
			end,
			h = function()
				return math.max(get(4), 0)
			end,
			overflow = "hidden",
			pointer_events = true,
			on_click = function()
				H.act("close_peek")
			end,
			ui.show(function()
				local pp = popup()
				return pp ~= nil and pp.backdrop ~= nil
			end, function()
				return ui.image {
					src = function()
						local pp = popup()
						return pp and pp.backdrop or ""
					end,
					absolute = true,
					left = function()
						return -get(1)
					end,
					top = function()
						return -get(2)
					end,
					w = function()
						local pp = popup()
						return if pp then pp.content_w else 0
					end,
					h = function()
						local pp = popup()
						return if pp then pp.content_h else 0
					end,
					fit = "cover",
					object_position = { 0.5, 0 },
				}
			end),
			ui.div { absolute = true, left = 0, right = 0, top = 0, bottom = 0, bg = C.scrim },
		}
	end
	local function geometry(): (number, number, number, number)
		local pp = popup()
		if not pp then
			return 0, 0, 0, 0
		end
		return pp.w, pp.h, pp.content_w, pp.content_h
	end
	return ui.show(function()
		return popup() ~= nil
	end, function()
		local ref = ui.ref()
		return ui.div {
			ref = ref,
			absolute = true,
			left = 0,
			right = 0,
			top = 0,
			bottom = 0,
			on_mount = function()
				if not M.reduced then
					anime.animate(ref, { opacity = { 0, 1 }, duration = M.fast, ease = M.ease.out })
				end
			end,
			-- Above, below, left of and right of the popup's page.
			band(function()
				local _, _, cw, _ = geometry()
				return 0, 0, cw, TOP
			end),
			band(function()
				local _, h, cw, ch = geometry()
				return 0, TOP + h, cw, ch - TOP - h
			end),
			band(function()
				local _, h = geometry()
				return 0, TOP, X, h
			end),
			band(function()
				local w, h, cw = geometry()
				return X + w, TOP, cw - X - w, h
			end),
			-- A hairline just outside the page.
			ui.div {
				absolute = true,
				left = X - 1,
				top = TOP - 1,
				w = function()
					local w = geometry()
					return w + 2
				end,
				h = function()
					local _, h = geometry()
					return h + 2
				end,
				border = 1,
				border_color = C.line,
				pointer_events = false,
			},
			ui.row {
				absolute = true,
				left = X,
				top = TOP - HEAD - 6,
				h = HEAD,
				w = function()
					local w = geometry()
					return math.max(w, 300)
				end,
				pl = 12,
				pr = 6,
				gap = 8,
				items = "center",
				rounded = T.radius.lg,
				bg = C.elevated,
				border = 1,
				border_color = C.line,
				shadow = T.shadow.raised,
				pointer_events = true,
				ui.text {
					function()
						local p = H.peek:get() :: any
						return if p then p.title else ""
					end,
					grow = 1,
					truncate = true,
					weight = T.type.label.weight,
					text_size = T.type.label.size,
				},
				B.button { "Open as Tab", size = "sm", icon = "external", on_click = function()
					H.act("peek_to_tab")
				end },
				B.icon { icon = "close", tooltip = "Close", keys = "esc", on_click = function()
					H.act("close_peek")
				end },
			},
		}
	end)
end

-- A tab's picture for the switcher and the hover card: its last screenshot, else a stand-in with its title.
function Tabtools.picture(id: number, props: { [string]: any }): any
	local function src(): string?
		local t = H.tab(id) :: any
		return t and (t.preview or t.screenshot)
	end
	props.relative = true
	props.overflow = "hidden"
	props.bg = props.bg or C.page
	table.insert(props, ui.show(function()
		return src() ~= nil
	end, function()
		return ui.image { src = function()
			return src() or ""
		end, w_full = true, h_full = true, fit = "cover", object_position = { 0.5, 0 } }
	end, function()
		return ui.column {
			absolute = true,
			left = 0,
			right = 0,
			top = 0,
			bottom = 0,
			p = 12,
			gap = 7,
			ui.text {
				function()
					local t = H.tab(id)
					return if t then t.title else ""
				end,
				text_size = T.type.title.size,
				weight = T.type.title.weight,
				color = C.text_secondary,
				truncate = true,
			},
			ui.div { h = 6, w = "86%", rounded = 2, bg = C.field },
			ui.div { h = 6, w = "70%", rounded = 2, bg = C.field },
			ui.div { h = 6, w = "78%", rounded = 2, bg = C.field },
		}
	end))
	return ui.div(props)
end

-- A tab's icon: its favicon, else a monogram of its site in a colour of its own.
function Tabtools.favicon(id: number, size: number): any
	return ui.show(function()
		local t = H.tab(id)
		return t ~= nil and t.favicon ~= nil
	end, function()
		return ui.image { src = function()
			local t = H.tab(id)
			return if t then t.favicon or "" else ""
		end, w = size, h = size, rounded = 3 }
	end, function()
		-- The row may stay mounted with no icon across a private lock. Rebuild
		-- its static letter and colour when the host is redacted or restored.
		local function name(): string
			local t = H.tab(id)
			return if t then host(t.url) else ""
		end
		return ui.switch(name, {}, function()
			return Tabtools.monogram(name(), size)
		end)
	end)
end

-- A site's monogram: the first letter of its name on a colour of its own (a globe for no site, a plus for a new tab).
function Tabtools.monogram(url: string, size: number): any
	if url == "about:blank" then
		return ui.div { color = C.text_muted, Icons.icon("plus", size - 1) }
	end
	local name = string.gsub(host(url), "^[%w-]+%.(%w+%.%w+)$", "%1")
	if name == "" or not string.match(name, "^%w") then
		return ui.div { color = C.text_muted, Icons.icon("globe", size - 1) }
	end
	local hue = 0
	for i = 1, #name do
		hue = (hue * 31 + string.byte(name, i)) % 360
	end
	local fill, ink = T.monogram(hue)
	return ui.div {
		w = size,
		h = size,
		shrink = 0,
		rounded = math.floor(size / 4),
		items = "center",
		justify = "center",
		bg = fill,
		color = ink,
		ui.text { string.upper(string.sub(name, 1, 1)), text_size = math.floor(size * 0.62), weight = 700 },
	}
end

-- The ⌃Tab switcher: recent tabs as cards (Rust hides the pages while it is up); releasing ⌃ picks.
local function switcher(): any
	local ids = ui.computed(function(): { number }
		local s = H.switcher:get()
		local list = {}
		if s then
			for i, id in s.tabs do
				if i <= 8 then
					table.insert(list, id)
				end
			end
		end
		return list
	end)
	local function card(id: number): any
		local panes = if Tabtools.inSplit(id) then H.split:peek().tabs else { id }
		local pictures: { any } = { gap = 4 }
		local icons = {}
		for _, t in panes do
			table.insert(pictures, Tabtools.picture(t, { h = 100, grow = 1, min_w = 0, rounded = T.radius.md, bg = C.window,
				border = 1, border_color = C.line }))
			table.insert(icons, Tabtools.favicon(t, 12))
		end
		local picked = ui.computed(function()
			local s = H.switcher:get()
			return s ~= nil and s.tabs[s.index + 1] == id
		end)
		return B.pressable {
			press_scale = 1,
			direction = "column",
			items = "stretch",
			w = if #panes > 1 then 300 else 220,
			p = 6,
			gap = 8,
			relative = true,
			rounded = 12,
			hover = { bg = C.raised },
			label = function()
				local t = H.tab(id)
				return if t then t.title else ""
			end,
			on_click = function()
				H.act("switcher_pick", id)
			end,
			-- The picked card: lit, with the accent stroke and its glow. The layer fades in and out; its shadow is
			-- never animated.
			ui.div {
				absolute = true,
				left = 0,
				top = 0,
				right = 0,
				bottom = 0,
				rounded = 12,
				bg = C.selected,
				border = 1.5,
				border_color = C.accent,
				shadow = T.shadow.glow,
				pointer_events = false,
				opacity = ui.tween(picked, { from = 0, to = 1, duration = M.fast, ease = M.ease.out }),
			},
			-- A split is one card: its panes' pictures side by side, its tabs' icons and titles.
			ui.row(pictures),
			ui.row {
				gap = 8,
				items = "center",
				table.unpack(icons),
				ui.text {
					function()
						local titles = {}
						for _, t in panes do
							local tab = H.tab(t)
							table.insert(titles, if tab then tab.title else "")
						end
						return table.concat(titles, " · ")
					end,
					grow = 1,
					truncate = true,
					text_size = T.type.note.size,
					weight = function()
						return if picked:get() then 600 else 400
					end,
				},
			},
		}
	end
	return ui.show(function()
		return H.switcher:get() ~= nil
	end, function()
		return ui.column {
			absolute = true,
			left = 0,
			right = 0,
			top = 0,
			bottom = 0,
			px = 20,
			items = "center",
			justify = "center",
			bg = C.scrim,
			pointer_events = true,
			ui.column(Menu.panel {
				p = 20,
				gap = 14,
				rounded = T.radius.xl,
				shadow = T.shadow.raised,
				max_w = 968,
				caps("RECENT TABS"),
				ui.each(ids, card, { key = function(id: number)
					return id
				end, direction = "row", flex_wrap = true, gap = 14 }),
				ui.text { "Release ⌃ to switch  ·  ⇧ goes back  ·  esc cancels", color = C.text_muted,
					text_size = T.type.small.size },
			}),
		}
	end)
end

-- A handle in each gap between split panes: a grip that lights as the pointer takes it; dragging moves it
-- (`set_divider`), a double click closes the split.
local function dividers(): any
	local width = ui.use_state(0)
	-- The native panes hold their wider frames until the fold settles. Don't
	-- offer a draggable divider at the intermediate (and incorrect) location.
	local folding = ui.use_state(false)
	local docked = H.sidebar:peek()
	local cancel: (() -> ())? = nil
	ui.effect(function()
		local nextDocked = H.sidebar:get()
		if not M.reduced and nextDocked ~= docked then
			docked = nextDocked
			if cancel then cancel() end
			folding:set(true)
			cancel = ui.after(M.sidebar + 50, function()
				cancel = nil
				folding:set(false)
			end)
		end
	end)
	local function room(): number
		local split = H.split:get()
		return width:get() - split.gap * math.max(#split.ratios - 1, 0)
	end
	-- Divider i (0-based) sits after pane i: at this share of the room.
	local function share(i: number): number
		local at = 0
		for k = 1, i + 1 do
			at += H.split:get().ratios[k] or 0
		end
		return at
	end
	local function handle(i: number): any
		local from: { x: number, at: number }? = nil
		local hot = ui.use_state(false)
		local dragging = ui.use_state(false)
		local lit = ui.computed(function()
			return hot:get() or dragging:get()
		end)
		return ui.div {
			absolute = true,
			left = function()
				return room() * share(i) + H.split:get().gap * i - 4
			end,
			top = 0,
			bottom = 0,
			w = function()
				return H.split:get().gap + 8
			end,
			items = "center",
			justify = "center",
			cursor = "ew_resize",
			pointer_events = true,
			label = "Split divider",
			on_hover = function(inside: boolean)
				hot:set(inside)
			end,
			on_press = function(e: any)
				from = { x = e.x, at = share(i) }
				dragging:set(true)
			end,
			on_pointer_move = function(e: any)
				if from and room() > 0 then
					H.act("set_divider", { index = i, at = math.clamp(from.at + (e.x - from.x) / room(), 0.1, 0.9) })
				end
			end,
			on_release = function()
				from = nil
				dragging:set(false)
			end,
			on_double_click = function()
				H.act("close_split")
			end,
			ui.div {
				w = 4,
				h = 48,
				rounded = T.radius.pill,
				bg = ui.tween(lit, { from = C.idle, to = C.accent, duration = M.fast, ease = M.ease.out }),
			},
		}
	end
	-- A tab dragged over the page moves the panes (the split preview): the handles fade until it's done.
	local previewing = ui.computed(function()
		return Tabtools.splitSide:get() ~= ""
	end)
	return ui.div {
		absolute = true,
		left = 0,
		right = 0,
		top = 0,
		bottom = 0,
		pointer_events = false,
		opacity = ui.tween(previewing, { from = 1, to = 0, duration = M.fast, ease = M.ease.out }),
		on_resize = function(size: any)
			width:set(size.w)
		end,
		ui.each(ui.computed(function(): { number }
			local split = H.split:get()
			local list = {}
			if split.shown and not folding:get() then
				for i = 0, #split.ratios - 2 do
					table.insert(list, i)
				end
			end
			return list
		end), handle, { key = function(i: number)
			return i
		end, absolute = true, left = 0, top = 0, right = 0, bottom = 0 }),
	}
end

-- The glow of a split's focused pane: a filled card with the accent glow, one per pane, laid UNDER the page card
-- (shell.luau), so the pane covers its fill and only the glow shows around it. It fades with the pane's accent
-- stroke; the shadow itself never animates.
function Tabtools.splitGlow(): any
	local width = ui.use_state(0)
	local panes = ui.computed(function(): { number }
		local split = H.split:get()
		return if split.shown then split.tabs else {}
	end)
	-- A tab dragged over the page moves the panes (the split preview): this fades until it's done.
	local previewing = ui.computed(function()
		return Tabtools.splitSide:get() ~= ""
	end)
	return ui.div {
		absolute = true,
		left = 0,
		right = 0,
		top = 0,
		bottom = 0,
		pointer_events = false,
		opacity = ui.tween(previewing, { from = 1, to = 0, duration = M.fast, ease = M.ease.out }),
		on_resize = function(size: any)
			width:set(size.w)
		end,
		ui.each(panes, function(id: number): any
			local function at(): number
				return table.find(H.split:get().tabs, id) or 1
			end
			return ui.div {
				absolute = true,
				top = 0,
				bottom = 0,
				left = function()
					return (Tabtools.pane(width:get(), at()))
				end,
				w = function()
					local _, w = Tabtools.pane(width:get(), at())
					return w
				end,
				rounded = T.radius.card,
				bg = C.page,
				shadow = T.shadow.glow,
				opacity = ui.tween(ui.computed(function()
					local t = H.tab(id)
					return t ~= nil and t.active
				end), { from = 0, to = 1, duration = M.base, ease = M.ease.out }),
			}
		end, {
			key = function(id: number)
				return id
			end,
			absolute = true,
			left = 0,
			top = 0,
			right = 0,
			bottom = 0,
		}),
	}
end

-- A split's panes as separate cards: a hairline around each, and on the focused pane the accent stroke. (Its glow
-- is `Tabtools.splitGlow`, under the page card: a shadow on a frame with no fill paints over the page inside it.)
local function frames(): any
	local width = ui.use_state(0)
	local panes = ui.computed(function(): { number }
		local split = H.split:get()
		return if split.shown then split.tabs else {}
	end)
	-- A tab dragged over the page moves the panes (the split preview): this fades until it's done.
	local previewing = ui.computed(function()
		return Tabtools.splitSide:get() ~= ""
	end)
	return ui.div {
		absolute = true,
		left = 0,
		right = 0,
		top = 0,
		bottom = 0,
		pointer_events = false,
		opacity = ui.tween(previewing, { from = 1, to = 0, duration = M.fast, ease = M.ease.out }),
		on_resize = function(size: any)
			width:set(size.w)
		end,
		ui.each(panes, function(id: number): any
			local function at(): number
				return table.find(H.split:get().tabs, id) or 1
			end
			return ui.div {
				absolute = true,
				top = 0,
				bottom = 0,
				left = function()
					return (Tabtools.pane(width:get(), at()))
				end,
				w = function()
					local _, w = Tabtools.pane(width:get(), at())
					return w
				end,
				rounded = T.radius.card,
				border = 1,
				border_color = C.line,
				-- The focused pane's frame: it fades over as a click in another pane makes that one active.
				ui.div {
					absolute = true,
					left = -1,
					top = -1,
					right = -1,
					bottom = -1,
					rounded = T.radius.card,
					border = 1.5,
					border_color = C.accent,
					opacity = ui.tween(ui.computed(function()
						local t = H.tab(id)
						return t ~= nil and t.active
					end), { from = 0, to = 1, duration = M.base, ease = M.ease.out }),
				},
			}
		end, {
			key = function(id: number)
				return id
			end,
			absolute = true,
			left = 0,
			top = 0,
			right = 0,
			bottom = 0,
		}),
	}
end

-- Split pane `i` (1-based) across `width` points: its left edge and width, as Rust lays the pages out.
function Tabtools.pane(width: number, i: number): (number, number)
	local split = H.split:get()
	local room = width - split.gap * math.max(#split.ratios - 1, 0)
	local left = 0
	for k = 1, i - 1 do
		left += room * (split.ratios[k] or 0) + split.gap
	end
	return left, room * (split.ratios[i] or 1)
end

-- While a tab is dragged over the page: the half under the pointer is `splitSide`, and the shell previews the split
-- there (shell.luau: the page slides to the other half, a dark pane where the tab lands). Let go, the tab opens on
-- that side of the page (`split_beside`). Not the active tab: it is the page.
local function splitDrop(): any
	local side = Tabtools.splitSide
	-- The pages hold their size while the preview eases (tabs.rs split_preview).
	local previewing = ui.computed(function()
		return side:get() ~= ""
	end)
	ui.effect(function()
		H.act("split_preview", previewing:get())
	end)
	-- The half under the pointer, switching only well past the middle (45% / 55%), so a pointer resting near it
	-- doesn't send the page back and forth.
	local function sideAt(e: any): string
		local f = e.local_x / e.w
		local cur = side:peek()
		if cur == "left" and f < 0.55 or cur == "right" and f > 0.45 then
			return cur
		end
		return if f < 0.5 then "left" else "right"
	end
	return ui.show(function()
		local id = Tabtools.dragging:get()
		local active = H.active()
		return id ~= nil and active ~= nil and id ~= active.id
	end, function()
		return ui.row {
			absolute = true,
			left = 0,
			right = 0,
			top = 0,
			bottom = 0,
			pointer_events = true,
			drop_when = function(p: any)
				return type(p) == "table" and p.tab ~= nil
			end,
			on_drag_over = function(_p: any, e: any)
				Tabtools.leaveList()
				local s = sideAt(e)
				if side:peek() ~= s then
					side:set(s)
				end
			end,
			on_drag_leave = function()
				side:set("")
			end,
			on_drop = function(p: any, e: any)
				H.act("split_beside", { tab = p.tab, side = sideAt(e) })
				-- The split is what the preview showed: the preview goes at once, not easing back.
				side:set("")
				Tabtools.splitDrops:set(Tabtools.splitDrops:peek() + 1)
			end,
		}
	end)
end

function Tabtools.overlay(): any
	return ui.div {
		absolute = true,
		left = 0,
		right = 0,
		top = 0,
		bottom = 0,
		pointer_events = false,
		frames(),
		dividers(),
		peekFrame(),
		popupFrame(),
		switcher(),
		splitDrop(),
	}
end

return Tabtools
