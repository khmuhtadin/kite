--!strict
-- The search palette (⇧⌘A, ⌘K, or the `open_palette` action): one field over the dimmed window, searching open tabs
-- (switch), recently closed tabs (reopen), chats, bookmarks, history (Rust ranks them: `palette_search` →
-- `kite.palette`) and Kite's own commands. Grouped sections, ↑↓ to move, ↵ to go, esc closes.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Tabtools = require("./tabtools")
local Settings = require("./settings")
local ImportWizard = require("./import_wizard")
local H = require("../host")

local C, S, M = T.color, T.size, T.motion
local Palette = {}

Palette.open = ui.state("palette_open", false)
Palette.query = ui.state("palette_query", "")
local sel = ui.state("palette_sel", "") -- the picked row's key

function Palette.show()
	Palette.query:set("")
	Palette.open:set(true)
end

local function newChat()
	local chat = H.chat:peek()
	local first = H.agents:peek()[1]
	H.act("new_chat", { agent = if chat then chat.agent elseif first then first.id else "claude-code" })
end

-- Kite's commands, matched by name.
local COMMANDS = {
	{ "New tab", "⌘T", "plus", function() H.act("new_tab") end },
	{ "New private tab", "⇧⌘N", "lock", function() H.act("new_private_tab") end },
	{ "Reopen closed tab", "⇧⌘T", "history", function() H.act("reopen_closed") end },
	{ "New chat", "⇧⌘E", "compose", newChat },
	{ "Toggle agent panel", "⌘E", "panel", function() H.act("toggle_panel") end },
	{ "Toggle sidebar", "⌘S", "sidebar", function() Tabtools.toggleSidebar() end },
	{ "Agent activity", "", "activity", function() H.act("toggle_activity") end },
	{ "Summarize page", "", "sparkle", function() H.act("summarize_page") end },
	{ "Split view", "", "columns", function() H.act("split_tabs") end },
	{ "Split with new tab", "⇧⌘\\", "columns", function()
		H.act("split_new_tab")
		Tabtools.focusNewTab()
	end },
	{ "Tidy tabs", "", "layers", function() H.act("tidy_tabs") end },
	{ "Settings", "⌘,", "gear", function() Settings.show() end },
	{ "Import from another browser…", "", "download", function()
		ImportWizard.reset()
		Settings.show("import")
	end },
}

function Palette.commands()
	-- ⇧⌘A, unless the shortcut preset (Arc, Chrome, Safari) gives it to the agent panel.
	ui.command { id = "open_palette", title = "Search…", menu = "File", reserved = true, run = Palette.show, key = function()
		return if H.shortcuts:get().keys.toggle_panel == "cmd+shift+a" then nil else "cmd+shift+a"
	end }
	ui.command { id = "quick_search", title = "Quick Search", menu = "File", key = "cmd+k", reserved = true, run = Palette.show }
	ui.command { id = "reopen_closed", title = "Reopen Closed Tab", menu = "File", key = "cmd+shift+t", reserved = true, run = function()
		H.act("reopen_closed")
	end }
end

local function host(url: string): string
	local h = string.match(url, "^%a+://([^/?#]+)") or ""
	return (string.gsub(h, "^www%.", ""))
end

local function ago(t: number): string
	local s = os.time() - t
	if s < 3600 then
		return string.format("%d min ago", math.max(1, s // 60))
	elseif s < 86400 then
		local h = s // 3600
		return if h == 1 then "1 hour ago" else h .. " hours ago"
	end
	local d = s // 86400
	return if d == 1 then "Yesterday" else d .. " days ago"
end

local function matches(q: string, text: string): boolean
	for word in string.gmatch(string.lower(q), "%S+") do
		if not string.find(string.lower(text), word, 1, true) then
			return false
		end
	end
	return true
end

-- An open tab on the same site, for its favicon.
local function tabOn(url: string): number?
	local h = host(url)
	for _, t in H.tabs:peek() do
		if h ~= "" and host(t.url) == h then
			return t.id
		end
	end
	return nil
end

local function goTo(url: string)
	local t = H.active()
	if t and t.url == "about:blank" then
		H.act("navigate", url)
	else
		H.act("new_tab", url)
	end
end

-- kind: "tab" (id) | "closed" (id: its index) | "chat" (id) | "url" (url) | "command" (id: COMMANDS index)
type Row = { key: string, header: string?, kind: string?, id: number?, url: string?, title: string?, detail: string?, hint: string?,
	tab: number?, icon: string? }

-- The rows shown (tracked): a header row before each section.
local rows = ui.computed(function(): { Row }
	local r = H.palette:get()
	local q = Palette.query:get()
	local list: { Row } = {}
	local function section(name: string, items: { Row })
		if #items > 0 then
			table.insert(list, { key = "h:" .. name, header = name })
			for _, item in items do
				table.insert(list, item)
			end
		end
	end
	local open, closed, chats, marks, visits, commands = {}, {}, {}, {}, {}, {}
	-- A split is one entry, where its first match is: its tabs' titles, switching to it.
	local split = H.split:get().tabs
	local splitShown = false
	for _, t in r.tabs do
		if table.find(split, t.id) then
			if not splitShown then
				splitShown = true
				local titles = {}
				for _, id in split do
					local tab = H.tab(id)
					table.insert(titles, if tab then tab.title else "")
				end
				table.insert(open, { key = "t:split", title = table.concat(titles, " · "), hint = "Switch to split", tab = t.id,
					kind = "tab", id = t.id })
			end
			continue
		end
		table.insert(open, { key = "t:" .. t.id, title = t.title, hint = "Switch to tab", tab = t.id, kind = "tab", id = t.id })
	end
	for _, c in r.closed do
		table.insert(closed, { key = "c:" .. c.url, title = c.title, hint = "Reopen", tab = tabOn(c.url), icon = "history", kind = "closed", id = c.index })
	end
	for _, c in r.chats do
		table.insert(chats, { key = "a:" .. c.id, title = c.title, hint = ago(c.updated), icon = "compose", kind = "chat", id = c.id })
	end
	for _, b in r.bookmarks do
		table.insert(marks, { key = "b:" .. b.url, title = b.title, detail = host(b.url), hint = "Open", tab = tabOn(b.url), icon = "star", kind = "url", url = b.url })
	end
	for _, v in r.history do
		table.insert(visits, { key = "v:" .. v.url, title = v.title, detail = host(v.url), hint = "Open", tab = tabOn(v.url), icon = "clock", kind = "url", url = v.url })
	end
	if string.match(q, "%S") then
		for n, c in COMMANDS do
			if matches(q, c[1]) and #commands < 5 then
				table.insert(commands, { key = "k:" .. c[1], title = c[1], hint = c[2], icon = c[3], kind = "command", id = n })
			end
		end
	end
	section("Open tabs", open)
	section("Recently closed", closed)
	section("Bookmarks", marks)
	section("History", visits)
	section("Chats", chats)
	section("Commands", commands)
	return list
end)

local function indexOf(key: string): number
	for i, r in rows:peek() do
		if r.key == key then
			return i
		end
	end
	return 0
end

-- Each shown item's element, by key, so moving with the keys can scroll it into view.
local refs: { [string]: any } = {}

local function move(step: number)
	local list = rows:peek()
	local i = indexOf(sel:peek())
	repeat
		i += step
	until i < 1 or i > #list or list[i].header == nil
	if i >= 1 and i <= #list then
		sel:set(list[i].key)
		local el = refs[list[i].key] and refs[list[i].key]:get()
		if el then
			el:scroll_into_view({ block = "nearest" })
		end
	end
end

local function run(key: string)
	local r = rows:peek()[indexOf(key)]
	if r == nil or r.header then
		return
	end
	Palette.open:set(false)
	if r.kind == "tab" then
		H.act("select_tab", r.id)
	elseif r.kind == "closed" then
		H.act("reopen_closed", r.id)
	elseif r.kind == "chat" then
		H.act("open_chat", r.id)
	elseif r.kind == "url" then
		goTo(r.url :: string)
	elseif r.kind == "command" then
		COMMANDS[r.id :: number][4]()
	end
end

local function row(r: Row, i: number): any
	if r.header then
		return ui.text {
			string.upper(r.header),
			h = 32,
			pt = 10,
			color = C.text_muted,
			text_size = T.type.caps.size,
			weight = T.type.caps.weight,
			letter_spacing = 0.08 * T.type.caps.size,
		}
	end
	local ref = ui.ref()
	local selected = ui.computed(function()
		return sel:get() == r.key
	end)
	refs[r.key] = ref
	local lead = if r.tab then Tabtools.favicon(r.tab, 16) else ui.div { color = C.text_muted, Icons.icon(r.icon or "globe", 16) }
	return B.pressable {
		ref = ref,
		press_scale = 1,
		h = S.row,
		px = 10,
		gap = 10,
		rounded = T.radius.md,
		role = "option",
		label = r.title,
		checked = selected,
		-- Instant, so the highlight keeps up with held arrow keys.
		bg = function()
			return if selected:get() then C.selected else C.clear
		end,
		shadow = function()
			return if selected:get() then T.shadow.row else false
		end,
		on_hover = function(inside: boolean)
			if inside then
				sel:set(r.key)
			end
		end,
		on_click = function()
			run(r.key)
		end,
		ui.div { w = 16, h = 16, shrink = 0, items = "center", justify = "center", lead },
		ui.text { r.title or "", truncate = true, min_w = 0, shrink = 1, color = C.text, weight = function()
			return if selected:get() then T.type.label.weight else T.type.body.weight
		end },
		-- Where it goes, so two entries with one title can be told apart.
		ui.text { r.detail or "", truncate = true, min_w = 0, grow = 1, color = C.text_faint, text_size = T.type.small.size },
		ui.text {
			r.hint or "",
			shrink = 0,
			text_size = T.type.small.size,
			color = function()
				return if selected:get() then C.text else C.text_muted
			end,
		},
	}
end

function Palette.view(): any
	-- `open_palette` from Rust (the sidebar's search button): a new number each time.
	local seen = H.open_palette:peek()
	ui.effect(function()
		local n = H.open_palette:get()
		if n ~= seen then
			seen = n
			Palette.show()
		end
	end)
	ui.effect(function()
		if Palette.open:get() then
			H.act("palette_search", { q = Palette.query:get() })
		end
	end)
	-- New results: the first item is the pick.
	ui.effect(function()
		local list = rows:get()
		sel:set("")
		for _, r in list do
			if r.header == nil then
				sel:set(r.key)
				break
			end
		end
	end)
	return ui.modal {
		open = Palette.open,
		label = "Search",
		placement = { y = "start", inset = { 96, 24 } },
		autofocus = true,
		w = 720,
		p = 12,
		gap = 0,
		bg = C.elevated,
		rounded = T.radius.xl,
		border = 1,
		border_color = C.line,
		shadow = T.shadow.raised,
		color = C.text,
		text_size = T.type.body.size,
		build = function()
			local ref = ui.ref()
			return ui.column {
				ref = ref,
				w_full = true,
				on_mount = function()
					if not M.reduced then
						anime.animate(ref, { opacity = { 0, 1 }, duration = M.overlay_enter, ease = M.ease.out })
					end
				end,
				-- The field: the view's one focused thing, with the accent stroke and glow.
				ui.row {
					h = 52,
					pl = 16,
					pr = 12,
					gap = 12,
					items = "center",
					rounded = T.radius.md,
					bg = C.window,
					border = 1.5,
					border_color = C.accent,
					shadow = T.shadow.glow,
					color = C.text_muted,
					Icons.icon("search", 14),
					ui.input {
						label = "Search",
						value = Palette.query,
						placeholder = "Search tabs, chats, history, bookmarks or commands",
						placeholder_color = C.text_faint,
						grow = 1,
						h = 40,
						px = 0,
						py = 0,
						bg = C.clear,
						border = 0,
						color = C.text,
						text_size = T.type.title.size,
						caret_color = C.accent,
						focus = { border = 0 },
						on_key = function(e)
							if e.key == "ArrowDown" then
								move(1)
								return true
							elseif e.key == "ArrowUp" then
								move(-1)
								return true
							elseif e.key == "Enter" then
								run(sel:peek())
								return true
							end
							return false
						end,
					},
					ui.text { "⇧⌘A", px = 8, py = 4, rounded = T.radius.xs, bg = C.field, color = C.text_muted, text_size = T.type.small.size },
				},
				ui.show(function()
					return #rows:get() > 0
				end, function()
					return ui.scroll {
						-- As tall as its rows (a header 32, an item 36, 2 apart), at most 420.
						h = function()
							local h = 2
							for _, r in rows:get() do
								h += if r.header then 34 else S.row + 2
							end
							return math.min(h, 420)
						end,
						w_full = true,
						ui.column {
							pt = 2,
							gap = 2,
							role = "listbox",
							ui.each(rows, row, { key = function(r: Row)
								return r.key
							end }),
						},
					}
				end, function()
					return ui.text {
						function()
							return if Palette.query:get() == "" then "Nothing open or closed yet" else "No matches"
						end,
						px = 10,
						pt = 16,
						pb = 4,
						color = C.text_muted,
					}
				end),
			}
		end,
	}
end

return Palette
