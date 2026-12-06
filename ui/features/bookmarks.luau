--!strict
-- The sidebar's Bookmarks (contract "Sidebar"): a section that folds, with the top level's bookmarks and then a row
-- per folder (closed until opened). A bookmark selects the tab already on its page, else opens one. Dragging a
-- bookmark reorders it or puts it in a folder; a tab dragged onto the section is bookmarked there. ⌘D (and the
-- omnibox's star) bookmarks the page or removes it.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Toast = require("../kit/toast")
local H = require("../host")
local Tabtools = require("./tabtools")
local contract = require("../host/contract")
type Bookmark = contract.Bookmark

local C, S, M = T.color, T.size, T.motion
local Bookmarks = {}

Bookmarks.TOP = "Bookmarks Bar"
Bookmarks.shown = ui.persist("bookmarks_shown", true)
-- Folders open (folder path → true).
Bookmarks.folders = ui.state("bookmark_folders_open", {} :: { [string]: boolean })
local renaming = ui.state("bookmark_folder_renaming", "")

local function isTop(folder: string): boolean
	return folder == Bookmarks.TOP or folder == ""
end

-- How a folder shows: without the "Bookmarks Bar/" every import puts in front.
function Bookmarks.label(folder: string): string
	return (string.gsub(folder, "^" .. Bookmarks.TOP .. "/", ""))
end

-- The active page is bookmarked (tracked).
function Bookmarks.marked(): boolean
	local t = H.active()
	if not t then
		return false
	end
	for _, b in H.bookmarks:get() do
		if b.url == t.url then
			return true
		end
	end
	return false
end

function Bookmarks.commands()
	ui.command { id = "bookmark_page", title = "Bookmark This Page", menu = "Bookmarks", key = "cmd+d", run = function()
		local was = Bookmarks.marked()
		H.act("toggle_bookmark")
		Toast.show(if was then "Removed the bookmark" else "Bookmarked", { kind = if was then "info" else "success" })
	end }
end

local function find(id: number): Bookmark?
	for _, b in H.bookmarks:get() do
		if b.id == id then
			return b
		end
	end
	return nil
end

-- Folders in the order their first bookmark comes (tracked).
local function folderList(): { string }
	local list, seen = {}, {}
	for _, b in H.bookmarks:get() do
		if not isTop(b.folder) and not seen[b.folder] then
			seen[b.folder] = true
			table.insert(list, b.folder)
		end
	end
	return list
end

-- The section's rows (tracked): "b<id>" a bookmark, "f<folder>" a folder's header.
local rows = ui.computed(function(): { string }
	local list = {}
	local all = H.bookmarks:get()
	for _, b in all do
		if isTop(b.folder) then
			table.insert(list, "b" .. b.id)
		end
	end
	local open = Bookmarks.folders:get()
	for _, f in folderList() do
		table.insert(list, "f" .. f)
		if open[f] then
			for _, b in all do
				if b.folder == f then
					table.insert(list, "b" .. b.id)
				end
			end
		end
	end
	return list
end)

-- A bookmark's place in its folder (0-based), not counting `moving` (the one dragged there).
local function indexIn(b: Bookmark, moving: number?): number
	local i = 0
	for _, o in H.bookmarks:peek() do
		if o.folder == b.folder and o.id ~= moving then
			if o.id == b.id then
				return i
			end
			i += 1
		end
	end
	return i
end

-- Open a bookmark: the tab already on its page, else a new one.
function Bookmarks.go(url: string)
	for _, t in H.tabs:peek() do
		if t.url == url then
			H.act("select_tab", t.id)
			return
		end
	end
	H.act("new_tab", url)
end

-- What a drop on a bookmark row or folder does: a bookmark moves there, a tab is bookmarked there.
local function dropInto(p: any, folder: string, index: number?)
	if p.bookmark then
		H.act("move_bookmark", { id = p.bookmark, folder = folder, index = index })
	elseif p.tab then
		local t = H.tab(p.tab)
		if t then
			H.act("add_bookmark", { url = t.url, title = t.title, folder = folder, index = index })
		end
	end
end

local function droppable(p: any): boolean
	return type(p) == "table" and (p.bookmark ~= nil or p.tab ~= nil)
end

local function moveMenu(b: Bookmark): { any }
	local items = {}
	if not isTop(b.folder) then
		table.insert(items, ui.menu_item { "Top Level", on_click = function()
			H.act("move_bookmark", { id = b.id, folder = Bookmarks.TOP })
		end })
	end
	for _, f in folderList() do
		if f ~= b.folder then
			table.insert(items, ui.menu_item { Bookmarks.label(f), on_click = function()
				H.act("move_bookmark", { id = b.id, folder = f })
			end })
		end
	end
	table.insert(items, ui.menu_item { "New Folder", on_click = function()
		local taken, name, n = {}, "New Folder", 2
		for _, f in folderList() do
			taken[f] = true
		end
		while taken[Bookmarks.TOP .. "/" .. name] do
			name = "New Folder " .. n
			n += 1
		end
		local path = Bookmarks.TOP .. "/" .. name
		H.act("move_bookmark", { id = b.id, folder = path })
		Bookmarks.folders:set_key(path, true)
		renaming:set(path)
	end })
	return items
end

-- The sidebar's width (Bookmarks.section's): a row's tooltip wrapper keeps it from stretching, so it is set.
local sidebarWidth: () -> number = function()
	return S.sidebar
end

local function bookmarkRow(id: number): any
	local dropping = ui.use_state(false)
	local function b(): Bookmark?
		return find(id)
	end
	local first = b()
	if not first then
		return ui.div {}
	end
	return B.pressable {
		press_scale = 1,
		h = S.tab_row - 2, -- a little under a tab row
		w = function()
			return sidebarWidth() - 20
		end,
		mx = 10,
		pl = function()
			local cur = b()
			return if cur and not isTop(cur.folder) then 34 else 10
		end,
		pr = 10,
		gap = 10,
		relative = true,
		rounded = T.radius.md,
		color = C.text_secondary,
		hover = { bg = C.raised, color = C.text },
		label = first.title,
		tooltip = first.url,
		tooltip_delay = 900,
		on_click = function()
			local cur = b()
			if cur then
				Bookmarks.go(cur.url)
			end
		end,
		on_aux_click = function()
			local cur = b()
			if cur then
				H.act("new_tab", cur.url)
			end
		end,
		on_drag = function()
			return { bookmark = id }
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
				Icons.icon("bookmark", 13),
				ui.text { first.title, truncate = true, text_size = T.type.label.size },
			}
		end,
		drop_when = function(p: any)
			return droppable(p) and p.bookmark ~= id
		end,
		on_drag_over = function()
			Tabtools.leaveList()
			dropping:set(true)
		end,
		on_drag_leave = function()
			dropping:set(false)
		end,
		on_drop = function(p: any)
			dropping:set(false)
			local cur = b()
			if cur then
				dropInto(p, cur.folder, indexIn(cur, p.bookmark))
			end
		end,
		context_menu = function()
			local cur = b()
			if not cur then
				return {}
			end
			return {
				ui.menu_item { "Open in New Tab", on_click = function()
					H.act("new_tab", cur.url)
				end },
				ui.menu_item { "Copy Link", on_click = function()
					ui.clipboard.write(cur.url)
					Toast.show("Link copied", { kind = "success" })
				end },
				ui.submenu { label = "Move to Folder", open = ui.state("bookmark_move_menu", false), table.unpack(moveMenu(cur)) },
				ui.menu_item { "Remove Bookmark", on_click = function()
					H.act("remove_bookmark", cur.id)
				end },
			}
		end,
		ui.show(dropping, function()
			return ui.div { absolute = true, left = 6, right = 6, top = -2, h = 2, rounded = 1, bg = C.accent, pointer_events = false }
		end),
		ui.div {
			w = S.icon,
			h = S.icon,
			shrink = 0,
			items = "center",
			justify = "center",
			ui.show(function()
				local cur = b()
				return cur ~= nil and cur.icon ~= nil
			end, function()
				return ui.image { src = function()
					local cur = b()
					return if cur then cur.icon or "" else ""
				end, w = S.icon, h = S.icon, rounded = 3 }
			end, function()
				local cur = b()
				return Tabtools.monogram(if cur then cur.url else "", S.icon)
			end),
		},
		ui.text {
			function()
				local cur = b()
				return if cur then cur.title else ""
			end,
			grow = 1,
			min_w = 0,
			truncate = true,
			text_size = T.type.tab.size,
		},
	}
end

local function folderRow(folder: string): any
	local over = ui.use_state(false)
	local name = ui.use_state("")
	local open = ui.computed(function()
		return Bookmarks.folders:get()[folder] == true
	end)
	local function toggle()
		Bookmarks.folders:set_key(folder, if Bookmarks.folders:peek()[folder] then nil else true)
	end
	local function commit()
		local n = name:peek()
		if n ~= "" and n ~= Bookmarks.label(folder) then
			H.act("rename_bookmark_folder", { from = folder, to = n })
		end
		renaming:set("")
	end
	return B.pressable {
		press_scale = 1,
		h = S.tab_row - 2, -- a little under a tab row
		mx = 10,
		pl = 9,
		pr = 10,
		gap = 8,
		rounded = T.radius.md,
		color = C.text_secondary,
		bg = function()
			return if over:get() then C.accent_wash else C.clear
		end,
		border = 1,
		border_color = function()
			return if over:get() then C.accent else C.clear
		end,
		hover = { bg = C.raised, color = C.text },
		label = Bookmarks.label(folder),
		expanded = open,
		on_click = toggle,
		on_double_click = function()
			name:set(Bookmarks.label(folder))
			renaming:set(folder)
		end,
		drop_when = droppable,
		on_drag_over = function()
			Tabtools.leaveList()
			over:set(true)
		end,
		on_drag_leave = function()
			over:set(false)
		end,
		on_drop = function(p: any)
			over:set(false)
			dropInto(p, folder, nil)
		end,
		on_drag_spring = function()
			Bookmarks.folders:set_key(folder, true)
			return true
		end,
		context_menu = function()
			return {
				ui.menu_item { "Rename", on_click = function()
					name:set(Bookmarks.label(folder))
					renaming:set(folder)
				end },
				ui.menu_item { "Open All in New Tabs", on_click = function()
					for _, b in H.bookmarks:peek() do
						if b.folder == folder then
							H.act("new_tab", b.url)
						end
					end
				end },
			}
		end,
		ui.div {
			w = 12,
			items = "center",
			color = C.text_faint,
			rotate = ui.tween(open, { from = 0, to = 90, duration = M.base, ease = M.ease.out }),
			Icons.icon("chevron_right", 12),
		},
		ui.div { color = C.text_muted, Icons.icon("folder", 15) },
		ui.show(function()
			return renaming:get() == folder
		end, function()
			return ui.input {
				label = "Folder name",
				value = name,
				grow = 1,
				h = 22,
				px = 4,
				rounded = T.radius.xs,
				bg = C.inset,
				border = 1,
				border_color = C.accent,
				color = C.text,
				caret_color = C.accent,
				text_size = T.type.label.size,
				autofocus = true,
				on_blur = commit,
				on_key = function(e)
					if e.key == "Enter" then
						commit()
						return true
					elseif e.key == "Escape" then
						renaming:set("")
						return true
					end
					return false
				end,
			}
		end, function()
			return ui.text { Bookmarks.label(folder), grow = 1, min_w = 0, truncate = true, text_size = T.type.tab.size }
		end),
		ui.text {
			function()
				local n = 0
				for _, b in H.bookmarks:get() do
					if b.folder == folder then
						n += 1
					end
				end
				return tostring(n)
			end,
			color = C.text_faint,
			text_size = T.type.small.size,
			tabular = true,
		},
	}
end

-- The section's header: its name folds it; a tab dropped on it is bookmarked at the top level.
local function header(): any
	local over = ui.use_state(false)
	return B.pressable {
		press_scale = 1,
		h = 26,
		mx = 10,
		pl = 9,
		pr = 8,
		gap = 4,
		rounded = T.radius.sm,
		color = C.text_muted,
		bg = function()
			return if over:get() then C.accent_wash else C.clear
		end,
		border = 1,
		border_color = function()
			return if over:get() then C.accent else C.clear
		end,
		hover = { color = C.text_secondary },
		label = "Bookmarks",
		expanded = Bookmarks.shown,
		on_click = function()
			Bookmarks.shown:set(not Bookmarks.shown:peek())
		end,
		drop_when = droppable,
		on_drag_over = function()
			Tabtools.leaveList()
			over:set(true)
		end,
		on_drag_leave = function()
			over:set(false)
		end,
		on_drop = function(p: any)
			over:set(false)
			dropInto(p, Bookmarks.TOP, nil)
			Bookmarks.shown:set(true)
		end,
		ui.text { "Bookmarks", text_size = T.type.small.size, weight = 500 },
		ui.div {
			rotate = ui.tween(Bookmarks.shown, { from = -90, to = 0, duration = M.base, ease = M.ease.out }),
			Icons.icon("chevron_down", 10),
		},
		ui.div { grow = 1 },
		ui.text {
			function()
				return tostring(#H.bookmarks:get())
			end,
			color = C.text_faint,
			text_size = T.type.small.size,
			tabular = true,
		},
	}
end

-- The divider under the section: dragged, it sets the section's height (`kite.bookmarks_height`, kept); a double
-- click gives it back its rows' height. `Bookmarks.dragH` is the height while a drag goes on (the gallery sets it).
Bookmarks.dragH = ui.state("bookmarks_drag_h", nil :: number?)
Bookmarks.dividerHot = ui.state("bookmarks_divider_hot", false)
local function divider(limits: () -> (number, number), shown: () -> number): any
	local from: { y: number, h: number }? = nil
	local lit = ui.computed(function()
		return Bookmarks.dividerHot:get() or Bookmarks.dragH:get() ~= nil
	end)
	return ui.div {
		h = 7,
		mx = 10,
		mt = -2,
		mb = -3,
		justify = "center",
		cursor = "ns_resize",
		label = "Bookmarks height",
		on_hover = function(inside: boolean)
			Bookmarks.dividerHot:set(inside)
		end,
		on_press = function(e: any)
			from = { y = e.y, h = shown() }
			Bookmarks.dragH:set(from.h)
		end,
		on_pointer_move = function(e: any)
			if from then
				local lo, hi = limits()
				Bookmarks.dragH:set(math.clamp(from.h + e.y - from.y, lo, hi))
			end
		end,
		on_release = function()
			local h = Bookmarks.dragH:peek()
			if from and h then
				local whole = math.floor(h + 0.5)
				H.bookmarks_height:set(whole)
				H.act("set_bookmarks_height", whole)
			end
			from = nil
			Bookmarks.dragH:set(nil)
		end,
		on_double_click = function()
			H.bookmarks_height:set(0)
			H.act("set_bookmarks_height", 0)
		end,
		ui.div {
			h = 2,
			rounded = 1,
			bg = C.accent,
			opacity = ui.tween(lit, { from = 0, to = 0.7, duration = M.base, ease = M.ease.out }),
		},
	}
end

-- The whole section; nothing until there is a bookmark, or while a tab is dragged (its header takes the drop).
-- Its rows scroll within it, as tall as they are up to the height its divider set (by default a few rows), at least
-- two rows and at most 60% of the sidebar (`height`, the sidebar's).
function Bookmarks.section(width: () -> number, height: () -> number): any
	sidebarWidth = width
	local pitch = S.tab_row - 1
	local function limits(): (number, number)
		local lo = 2 * pitch
		return lo, math.max(lo, math.floor(height() * 0.6))
	end
	local function content(): number
		return #rows:get() * pitch
	end
	-- The height it shows at (tracked).
	local function shown(): number
		local lo, hi = limits()
		local h = Bookmarks.dragH:get() or H.bookmarks_height:get()
		if h <= 0 then
			h = 7.5 * pitch
		end
		return math.min(content(), math.clamp(h, lo, hi))
	end
	return ui.show(function()
		-- Not opened by a drag when there are none: it would push the tab list down under the pointer.
		return #H.bookmarks:get() > 0
	end, function()
		return ui.column {
			gap = 2,
			header(),
			ui.show(Bookmarks.shown, function()
				return ui.column {
					ui.scroll {
						h = shown,
						ui.each(rows, function(key: string): any
							if string.sub(key, 1, 1) == "f" then
								return folderRow(string.sub(key, 2))
							end
							return bookmarkRow(tonumber(string.sub(key, 2)) :: number)
						end, {
							key = function(k: string)
								return k
							end,
							gap = 1,
							animate = if M.reduced then nil else { spring = T.spring() },
							enter = { opacity = { 0, 1 }, y = { -4, 0 }, duration = M.medium, ease = M.ease.enter },
							exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
						}),
					},
					divider(limits, shown),
				}
			end),
		}
	end)
end

return Bookmarks
