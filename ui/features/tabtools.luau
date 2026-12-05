--!strict
-- Spaces, pinned tabs, folders and tab groups, the archive, split view, peek and the ⌃Tab switcher: plain working
-- UI over the host contract (contract.luau, "feat/tabs"), built from kit components. Meant to be restyled.
--   Tabtools.commands()        ⌃Tab, ⌃⇧Tab, ⌃1–9, Tidy Tabs, Pin Tab, Split View (menu bar + shortcuts)
--   Tabtools.spaces()          the space switcher row (buttons; a swipe over it steps spaces) and its ⋯ menu
--   Tabtools.row(tabRow)       a sidebar row builder for `H.rows`: folder headers and tab rows
--   Tabtools.tabMenu(id)       a tab row's context menu (pin, split, move to a space or folder)
--   Tabtools.overlay()         over the page card: the peek's bar, the switcher list, split dividers
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Menu = require("../kit/menu")
local H = require("../host")

local C, S, M = T.color, T.size, T.motion
local Tabtools = {}

-- Space and group colours are names; these are the tokens they show as.
local TINTS: { [string]: any } = {
	blue = C.question,
	green = C.done,
	orange = C.waiting,
	yellow = C.waiting,
	red = C.error,
	pink = C.error,
	purple = C.accent,
	gray = C.text_muted,
}
local function tint(name: string?): any
	return TINTS[name or "gray"] or C.text_muted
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
	ui.command { id = "tidy_tabs", title = "Tidy Tabs", menu = "Tab", run = function()
		H.act("tidy_tabs")
	end }
end

-- ── Spaces ──────────────────────────────────────────────────────────────────────────────────────────────────────

local function spaceMenu(): any
	local open = ui.state("space_menu_open", false)
	return Menu.menu {
		open = open,
		label = "Space",
		anchor = B.icon { icon = "chevron_down", tooltip = "Space, archive, tidy", on_click = function()
			open:set(not open:peek())
		end },
		build = function()
			local items = {
				Menu.item { label = "New Space", icon = "plus", on_click = function()
					H.act("new_space", {})
				end },
				Menu.item { label = "New Tab Group", icon = "folder", on_click = function()
					H.act("new_folder", { name = "Group", color = "blue" })
				end },
				Menu.item { label = "New Pinned Folder", icon = "folder", on_click = function()
					H.act("new_folder", { name = "Folder", pinned = true })
				end },
				Menu.item { label = if H.tidying:peek() then "Tidying…" else "Tidy Tabs", icon = "sparkle",
					disabled = H.tidying:peek(), on_click = function()
						H.act("tidy_tabs")
					end },
				Menu.item { label = "Split View", icon = "panel", on_click = function()
					H.act("split_tabs")
				end },
				Menu.item { label = "Close Split View", disabled = #H.split:peek().tabs == 0, on_click = function()
					H.act("close_split")
				end },
				Menu.item { label = "Delete This Space", icon = "trash", danger = true, disabled = #H.spaces:peek() < 2,
					on_click = function()
						H.act("delete_space", H.space:peek())
					end },
				Menu.separator(),
				Menu.header("ARCHIVE"),
			}
			for i, a in H.archive:peek() do
				if i > 12 then
					break
				end
				table.insert(items, Menu.item { label = a.title ~= "" and a.title or a.url, icon = "history", on_click = function()
					H.act("restore_archived", i - 1)
				end })
			end
			if #H.archive:peek() > 0 then
				table.insert(items, Menu.item { label = "Clear Archive", on_click = function()
					H.act("clear_archive")
				end })
			end
			return ui.column(items)
		end,
	}
end

local function spaceButton(space: any): any
	local current = ui.computed(function()
		return H.space:get() == space.id
	end)
	return B.pressable {
		h = 26,
		px = 8,
		gap = 6,
		rounded = T.radius.md,
		bg = ui.tween(current, { from = C.clear, to = C.selected, duration = M.fast }),
		hover = { bg = C.raised },
		on_click = function()
			H.act("switch_space", space.id)
		end,
		ui.div { w = 7, h = 7, rounded = T.radius.pill, bg = tint(space.color) },
		ui.text {
			function()
				for _, s in H.spaces:get() do
					if s.id == space.id then
						return s.name
					end
				end
				return ""
			end,
			text_size = T.type.small.size,
			truncate = true,
		},
	}
end

function Tabtools.spaces(): any
	return ui.row {
		mx = 8,
		gap = 2,
		items = "center",
		-- A two-finger swipe over the row steps to the next or previous space.
		on_navigate = function(e: any)
			H.act("space_step", if e.direction == "forward" then 1 else -1)
		end,
		ui.row {
			grow = 1,
			gap = 2,
			overflow = "hidden",
			ui.each(H.spaces, spaceButton, { key = function(s: any)
				return s.id
			end }),
		},
		spaceMenu(),
	}
end

-- ── Sidebar rows ────────────────────────────────────────────────────────────────────────────────────────────────

local function folderRow(id: number): any
	local function folder()
		return H.folder(id)
	end
	return B.pressable {
		press_scale = 1,
		h = 26,
		mx = 8,
		pl = 10,
		pr = 4,
		gap = 7,
		rounded = T.radius.md,
		color = C.text_secondary,
		hover = { bg = C.raised },
		on_click = function()
			local f = folder()
			if f then
				H.act("edit_folder", { id = id, open = not f.open })
			end
		end,
		context_menu = function()
			return {
				ui.menu_item { "Ungroup", on_click = function()
					H.act("delete_folder", id)
				end },
				ui.menu_item { "New Folder Inside", on_click = function()
					local f = folder()
					H.act("new_folder", { name = "Folder", pinned = f ~= nil and f.space == nil, parent = id })
				end },
			}
		end,
		ui.div {
			color = function()
				local f = folder()
				return if f and f.color then tint(f.color) else C.text_muted
			end,
			ui.switch(function()
				local f = folder()
				return if f and f.open then "open" else "closed"
			end, { open = Icons.icon("chevron_down", 13), closed = Icons.icon("chevron_right", 13) }),
		},
		ui.text {
			function()
				local f = folder()
				return if f then f.name else ""
			end,
			grow = 1,
			truncate = true,
			text_size = T.type.label.size,
			weight = T.type.label.weight,
		},
	}
end

-- A tab row's context menu (sidebar.luau `context_menu`).
function Tabtools.tabMenu(id: number): { any }
	local tab = H.tab(id) :: any
	if not tab then
		return {}
	end
	local items = {
		ui.menu_item { if tab.pinned then "Unpin" else "Pin", on_click = function()
			H.act("pin_tab", { id = id, pinned = not tab.pinned })
		end },
		ui.menu_item { "Split With Active Tab", on_click = function()
			local active = H.active()
			if active and active.id ~= id then
				H.act("split_tabs", { active.id, id })
			end
		end },
	}
	for _, s in H.spaces:peek() do
		if s.id ~= tab.space or tab.pinned then
			table.insert(items, ui.menu_item { "Move to " .. s.name, on_click = function()
				H.act("move_to_space", { tab = id, space = s.id })
			end })
		end
	end
	for _, f in H.folders:peek() do
		if f.id ~= tab.folder and (f.space == nil or f.space == H.space:peek()) then
			table.insert(items, ui.menu_item { "Add to " .. f.name, on_click = function()
				H.act("move_to_folder", { tab = id, folder = f.id })
			end })
		end
	end
	if tab.folder then
		table.insert(items, ui.menu_item { "Remove From Folder", on_click = function()
			H.act("move_to_folder", { tab = id })
		end })
	end
	return items
end

-- `tabRow(id)` is the sidebar's row for a tab id; folder headers ("f<id>") get their own.
function Tabtools.row(tabRow: (number) -> any): (any) -> any
	return function(key: any): any
		if type(key) == "string" then
			return folderRow(tonumber(string.sub(key, 2)) :: number)
		end
		return tabRow(key)
	end
end

-- ── Over the page card ──────────────────────────────────────────────────────────────────────────────────────────

-- The peek's bar, in the room Rust leaves above it (44 points).
local function peekBar(): any
	return ui.show(function()
		return H.peek:get() ~= nil
	end, function()
		return ui.row {
			absolute = true,
			left = 0,
			right = 0,
			top = 0,
			bottom = 0,
			bg = C.scrim,
			ui.row {
				absolute = true,
				left = 32,
				right = 32,
				top = 8,
				h = 28,
				gap = 6,
				items = "center",
				ui.text {
					function()
						local p = H.peek:get()
						return if p then p.title else ""
					end,
					grow = 1,
					truncate = true,
					color = C.text_secondary,
				},
				B.icon { icon = "arrow_up", tooltip = "Open as Tab", on_click = function()
					H.act("peek_to_tab")
				end },
				B.icon { icon = "close", tooltip = "Close", keys = "esc", on_click = function()
					H.act("close_peek")
				end },
			},
		}
	end)
end

-- The ⌃Tab list (Rust hides the pages while it is up).
local function switcher(): any
	return ui.show(function()
		return H.switcher:get() ~= nil
	end, function()
		return ui.column {
			absolute = true,
			left = 0,
			right = 0,
			top = 0,
			bottom = 0,
			items = "center",
			justify = "center",
			bg = C.scrim,
			ui.column(Menu.panel {
				w = 360,
				p = 4,
				ui.each(ui.computed(function(): { number }
					local s = H.switcher:get()
					return if s then s.tabs else {}
				end), function(id: number): any
					local picked = ui.computed(function()
						local s = H.switcher:get()
						return s ~= nil and s.tabs[s.index + 1] == id
					end)
					return B.pressable {
						h = S.row,
						px = 10,
						rounded = T.radius.md,
						bg = ui.tween(picked, { from = C.clear, to = C.selected, duration = M.fast }),
						hover = { bg = C.raised },
						on_click = function()
							H.act("switcher_pick", id)
						end,
						ui.text {
							function()
								local t = H.tab(id)
								return if t then t.title else ""
							end,
							truncate = true,
							grow = 1,
						},
					}
				end, { key = function(id: number)
					return id
				end }),
			}),
		}
	end)
end

-- A handle in each gap between split panes; dragging moves it (`set_divider`), a double click closes the split.
local function dividers(): any
	local width = ui.use_state(0)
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
		return ui.div {
			absolute = true,
			left = function()
				return room() * share(i) + H.split:get().gap * i
			end,
			top = 0,
			bottom = 0,
			w = function()
				return H.split:get().gap
			end,
			cursor = "ew_resize",
			pointer_events = true,
			on_press = function(e: any)
				from = { x = e.x, at = share(i) }
			end,
			on_pointer_move = function(e: any)
				if from and room() > 0 then
					H.act("set_divider", { index = i, at = math.clamp(from.at + (e.x - from.x) / room(), 0, 1) })
				end
			end,
			on_release = function()
				from = nil
			end,
			on_double_click = function()
				H.act("close_split")
			end,
		}
	end
	return ui.div {
		absolute = true,
		left = 0,
		right = 0,
		top = 0,
		bottom = 0,
		pointer_events = false,
		on_resize = function(size: any)
			width:set(size.w)
		end,
		ui.each(ui.computed(function(): { number }
			local split = H.split:get()
			local list = {}
			if split.shown then
				for i = 0, #split.ratios - 2 do
					table.insert(list, i)
				end
			end
			return list
		end), handle, { key = function(i: number)
			return i
		end }),
	}
end

function Tabtools.overlay(): any
	return ui.div {
		absolute = true,
		left = 0,
		right = 0,
		top = 0,
		bottom = 0,
		pointer_events = false,
		dividers(),
		ui.div { absolute = true, left = 0, right = 0, top = 0, bottom = 0, peekBar(), switcher() },
	}
end

return Tabtools
