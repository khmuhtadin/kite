--!strict
-- The full-screen chat (⌘⇧F, `agent_fullscreen`): the content area becomes the conversation. Left, the projects and
-- chats; in the middle the transcript and composer at a reading width under a "project › chat" bar; right, the page
-- the agent uses (the window's one web view, placed here) with a tab per agent tab of the chat and its subagents
-- (each closes with its ×) and a Live tab showing them all live. The right pane resizes from its left edge and folds away. Esc goes back.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Tip = require("../kit/tooltip")
local Icons = require("../kit/icons")
local Orb = require("../kit/orb")
local Resize = require("../kit/resize")
local H = require("../host")
local Sidebar = require("./sidebar")
local Header = require("./agent/header")
local Messages = require("./agent/messages")
local Approval = require("./agent/approval")
local Composer = require("./agent/composer")
local Subagents = require("./subagents")
local Days = require("./agent/days")
local Projects = require("./agent/projects")
local Question = require("./agent/question")
local Control = require("./agent/control")
local Strip = require("./agent/strip")
local Tabtools = require("./tabtools")

local C, S, M = T.color, T.size, T.motion
local Full = {}

-- The reading measure of the conversation.
local MEASURE = 760

-- The open chat is full-screen (and AI is on).
Full.on = ui.computed(function(): boolean
	local chat = H.chat:get()
	return chat ~= nil and H.ai_enabled:get() and table.find(H.fullscreen:get(), chat.id) ~= nil
end)
Full.paneWidth = ui.persist("full_pane_width", 520)
Full.paneOpen = ui.persist("full_pane_open", true)
-- What the right pane shows: "live" (a live picture of each agent tab) or "page" (the web view).
Full.paneMode = ui.state("full_pane_mode", "live")

function Full.commands()
	ui.command { id = "agent_fullscreen", title = "Full-Screen Chat", menu = "View", key = "cmd+shift+f", run = function()
		H.act("agent_fullscreen")
	end }
end

local function exit()
	H.act("agent_fullscreen", false)
end

-- ── Left: new chat, automations, projects, chats by day, archived ───────────────────────────────────────────────

local function listRow(props: { [any]: any }): any
	local node: { [any]: any } = {
		press_scale = 1,
		w_full = true,
		h = 32,
		px = 10,
		gap = 9,
		rounded = T.radius.md,
		hover = { bg = C.raised },
		role = "button",
	}
	for k, v in props do
		node[k] = v
	end
	return B.pressable(node)
end

local function running(id: number): string?
	for _, r in H.running:get() do
		if r.chat == id then
			return r.status
		end
	end
	return nil
end

-- A section's head: its icon and name, a + and a chevron that folds it.
local function sectionHead(icon: string, name: string, open: any, add: () -> ()): any
	return ui.row {
		h = 32,
		pl = 10,
		pr = 4,
		gap = 9,
		mt = 10,
		items = "center",
		color = C.text_secondary,
		Icons.icon(icon, 14),
		ui.text { name, grow = 1, text_size = T.type.label.size },
		B.icon { icon = "plus", size = 13, tooltip = "New " .. string.lower(name), on_click = add },
		B.icon { icon = "chevron_down", size = 13, tooltip = "Fold " .. string.lower(name), on_click = function()
			open:set(not open:peek())
		end },
	}
end

Full.projectsOpen = ui.persist("full_projects_open", true)
Full.chatsOpen = ui.persist("full_chats_open", true)
Full.archivedOpen = ui.state("full_archived_open", false)

local function projectRows(): any
	return ui.each(ui.computed(function(): { any }
		local list = {}
		for i, p in H.projects:get() do
			if i <= 12 then
				table.insert(list, { id = p.id, name = p.name, open = p.open, count = #p.chats })
			end
		end
		return list
	end), function(p: any)
		return listRow {
			label = "Project " .. p.name,
			bg = if p.open then C.selected else C.card,
			border = 1,
			border_color = C.line_subtle,
			color = if p.open then C.text else C.text_secondary,
			on_click = function()
				H.act("open_project", if p.open then nil else p.id)
			end,
			ui.div { color = C.text_muted, Icons.icon("folder", 14) },
			ui.text { p.name, grow = 1, truncate = true, min_w = 0, text_size = T.type.label.size },
			ui.text { tostring(p.count), tabular = true, color = C.text_faint, text_size = T.type.small.size },
			ui.div { color = C.text_faint, Icons.icon("chevron_right", 12) },
		}
	end, { gap = 4 })
end

-- Top-level chats (not subagents), newest first; the open project's only while one is open.
local function topChats(): { any }
	local project = nil
	for _, p in H.projects:get() do
		if p.open then
			project = p
		end
	end
	local list = {}
	for _, c in H.chats:get() do
		local any = c :: any
		if any.parent == nil and (project == nil or table.find(project.chats, c.id) ~= nil) and #list < 60 then
			table.insert(list, { id = c.id, title = c.title, updated = c.updated, archived = any.archived == true })
		end
	end
	return list
end

-- The rows by day: "d:<label>" for a day's head, else a chat id; archived chats only while Archived is open.
local chatKeys = ui.computed(function(): { any }
	local groups, archived = Days(topChats(), os.time())
	local keys = {}
	for _, g in groups do
		table.insert(keys, "d:" .. g.label)
		for _, c in g.chats do
			table.insert(keys, c.id)
		end
	end
	if Full.archivedOpen:get() then
		table.insert(keys, "d:Archived")
		for _, c in archived do
			table.insert(keys, c.id)
		end
	end
	return keys
end)

local function title(id: number): string
	for _, c in H.chats:get() do
		if c.id == id then
			return c.title
		end
	end
	return ""
end

local function archived(id: number): boolean
	for _, c in H.chats:get() do
		if c.id == id then
			return (c :: any).archived == true
		end
	end
	return false
end

local function chatRow(key: any): any
	if type(key) == "string" then
		return ui.text { string.sub(key, 3), px = 10, pt = 8, pb = 3, color = C.text_faint, text_size = T.type.small.size }
	end
	local id = key :: number
	local function isOpen(): boolean
		local open = H.chat:get()
		return open ~= nil and open.id == id
	end
	return listRow {
		label = title(id),
		bg = function()
			return if isOpen() then C.selected else C.clear
		end,
		color = function()
			return if isOpen() then C.text else C.text_secondary
		end,
		on_click = function()
			H.act("open_chat", id)
		end,
		ui.switch(function()
			return running(id) or ""
		end, {
			[""] = function()
				return ui.div { color = C.text_faint, Icons.icon("chat", 13) }
			end,
		}, function()
			return Orb { status = running(id) or "idle", size = 13 }
		end),
		ui.text { function()
			return title(id)
		end, grow = 1, truncate = true, min_w = 0, text_size = T.type.label.size },
		ui.show(isOpen, function()
			return B.icon {
				icon = "archive",
				size = 13,
				tooltip = if archived(id) then "Unarchive" else "Archive",
				on_click = function()
					H.act("archive_chat", { chat = id, archived = not archived(id) })
				end,
			}
		end),
	}
end

local function left(): any
	return ui.column {
		w = 248,
		shrink = 0,
		h_full = true,
		px = 8,
		ui.row {
			h = S.titlebar,
			shrink = 0,
			window_drag = true,
			items = "center",
			pl = function()
				return if H.sidebar:get() then 4 else Sidebar.lightsInset()
			end,
			ui.show(function()
				return not H.sidebar:get()
			end, Sidebar.toggleButton),
		},
		listRow {
			label = "New chat",
			color = C.text_secondary,
			on_click = function()
				Header.newChat()
				ui.after(50, Composer.focus)
			end,
			ui.div { color = C.text_muted, Icons.icon("compose", 14) },
			ui.text { "New chat", grow = 1, text_size = T.type.label.size },
			ui.text { "⌘⇧E", color = C.text_faint, text_size = T.type.small.size },
		},
		listRow {
			label = "Automations",
			color = C.text_secondary,
			on_click = function()
				Header.openSettings("automations")
			end,
			ui.div { color = C.text_muted, Icons.icon("bolt", 14) },
			ui.text { "Automations", grow = 1, text_size = T.type.label.size },
		},
		ui.scroll {
			grow = 1,
			ui.column {
				pb = 12,
				ui.show(function()
					return #H.projects:get() > 0
				end, function()
					return ui.column {
						sectionHead("folder", "Projects", Full.projectsOpen, function()
							Projects.creating:set(true)
						end),
						ui.show(Full.projectsOpen, projectRows),
					}
				end),
				sectionHead("chat", "Chats", Full.chatsOpen, function()
					Header.newChat()
					ui.after(50, Composer.focus)
				end),
				ui.show(Full.chatsOpen, function()
					return ui.each(chatKeys, chatRow, {
						key = function(k: any)
							return k
						end,
						gap = 1,
					})
				end),
			},
		},
		listRow {
			label = "Archived",
			mb = 8,
			shrink = 0,
			color = function()
				return if Full.archivedOpen:get() then C.text else C.text_secondary
			end,
			bg = function()
				return if Full.archivedOpen:get() then C.selected else C.clear
			end,
			on_click = function()
				Full.archivedOpen:set(not Full.archivedOpen:peek())
			end,
			ui.div { color = C.text_muted, Icons.icon("archive", 14) },
			ui.text { "Archived", grow = 1, text_size = T.type.label.size },
		},
	}
end

-- ── Top bar: project › chat, the pane and the way out ───────────────────────────────────────────────────────────

local function crumb(): string
	local chat = H.chat:get() :: any
	if not chat then
		return ""
	end
	local p = H.project(chat.project)
	return if p then p.name .. "  ›  " .. chat.title else chat.title
end

local function topBar(): any
	return ui.row {
		w_full = true,
		h = S.titlebar,
		shrink = 0,
		window_drag = true,
		items = "center",
		gap = 2,
		px = 8,
		ui.text { crumb, grow = 1, truncate = true, min_w = 0, color = C.text_secondary, text_size = T.type.label.size, weight = 500 },
		B.icon {
			icon = "panel",
			tooltip = "Show or hide the page",
			on_click = function()
				Full.paneOpen:set(not Full.paneOpen:peek())
			end,
		},
		B.icon { icon = "close", tooltip = "Leave full screen", keys = "Esc", on_click = exit },
	}
end

-- ── Middle: the conversation at a reading width ─────────────────────────────────────────────────────────────────

local function middle(): any
	return ui.column {
		grow = 1,
		min_w = 400,
		h_full = true,
		items = "center",
		topBar(),
		ui.column {
			w_full = true,
			max_w = MEASURE,
			grow = 1,
			min_h = 0,
			Strip.top(),
			Messages.view(),
			Question.view(),
			Approval.view(),
			Control.pill(),
			Composer.view(),
		},
	}
end

-- ── Right: the page the agent uses, its tabs, the subagents ─────────────────────────────────────────────────────

-- The agent tabs of the open chat and its subagents, oldest first.
local paneTabs = ui.computed(function(): { number }
	local chat = H.chat:get()
	if not chat then
		return {}
	end
	local chats = { [chat.id] = true }
	for _, item in Subagents.flat() do
		chats[item.c.id] = true
	end
	local list = {}
	for _, t in H.tabs:get() do
		local owner = (t :: any).agent_chat
		if owner and chats[owner] then
			table.insert(list, t.id)
		end
	end
	return list
end)

-- Closes agent tab `id` (the agent's next call on it hears the tab is closed). The page shown goes to another agent
-- tab, or to the Live view after the last one.
local function closePaneTab(id: number)
	local t = H.tab(id)
	local shown = Full.paneMode:peek() == "page" and t ~= nil and t.active
	H.act("close_tab", id)
	local rest = {}
	for _, other in paneTabs:peek() do
		if other ~= id then
			table.insert(rest, other)
		end
	end
	if #rest == 0 then
		Full.paneMode:set("live")
	elseif shown then
		H.act("select_tab", rest[#rest])
	end
end

local function paneTab(props: { label: string, lit: () -> boolean, on_click: () -> (), on_aux_click: (() -> ())?, pr: number?, shrink: number?, on_hover: ((boolean) -> ())?, [number]: any }): any
	local node: { [any]: any } = {
		press_scale = 1,
		h = 28,
		px = 10,
		gap = 6,
		max_w = 190,
		min_w = 72,
		shrink = 0,
		rounded = T.radius.md,
		role = "tab",
		label = props.label,
		bg = function()
			return if props.lit() then C.selected else C.clear
		end,
		color = function()
			return if props.lit() then C.text else C.text_muted
		end,
		hover = { bg = C.raised },
		on_click = props.on_click,
		on_aux_click = props.on_aux_click,
	}
	node.pr = props.pr
	node.shrink = props.shrink or 0
	node.on_hover = props.on_hover
	for _, child in ipairs(props) do
		table.insert(node, child)
	end
	return B.pressable(node)
end

local function tabStrip(): any
	local working = ui.computed(function(): number
		local n = 0
		for _, item in Subagents.flat() do
			if item.c.status == "working" then
				n += 1
			end
		end
		return n
	end)
	return ui.row {
		h = S.titlebar,
		shrink = 0,
		gap = 2,
		items = "center",
		overflow = "hidden",
		window_drag = true,
		paneTab {
			label = "Live",
			lit = function()
				return Full.paneMode:get() == "live"
			end,
			on_click = function()
				Full.paneMode:set("live")
			end,
			Icons.icon("activity", 13),
			ui.text { "Live", text_size = T.type.small.size, weight = 500 },
			ui.show(function()
				return working:get() > 0
			end, function()
				return ui.text { function()
					return tostring(working:get())
				end, tabular = true, color = C.accent_text, text_size = T.type.small.size, weight = 600 }
			end),
		},
		ui.div { w = 1, h = 16, mx = 4, shrink = 0, bg = C.line_subtle },
		ui.each(paneTabs, function(id: number)
			local t = H.tab(id)
			local hovered = ui.use_state(false)
			local function lit(): boolean
				local t = H.tab(id)
				return Full.paneMode:get() == "page" and t ~= nil and t.active
			end
			return paneTab {
				label = "Show " .. (if t then t.title else "tab"),
				lit = lit,
				on_click = function()
					H.act("select_tab", id)
					Full.paneMode:set("page")
				end,
				on_aux_click = function()
					closePaneTab(id)
				end,
				pr = 4,
				shrink = 1,
				on_hover = function(inside: boolean)
					hovered:set(inside)
				end,
				ui.div { shrink = 0, Icons.icon("globe", 12) },
				ui.text { function()
					local t = H.tab(id)
					return if t then t.title else ""
				end, shrink = 1, truncate = true, min_w = 0, text_size = T.type.small.size },
				ui.div {
					shrink = 0,
					opacity = ui.tween(ui.computed(function()
						return hovered:get() or lit()
					end), { from = 0, to = 1, duration = M.fast, ease = M.ease.out }),
					B.pressable(Tip.add({
						press_scale = 1,
						w = 18,
						h = 18,
						justify = "center",
						rounded = T.radius.sm,
						color = C.text_muted,
						hover = { bg = C.raised, color = C.text },
						role = "button",
						label = "Close tab",
						on_click = function()
							closePaneTab(id)
						end,
						Icons.icon("close", 10),
					}, "Close Tab")),
				},
			}
		end, {
			key = function(id: number)
				return id
			end,
			direction = "row",
			gap = 2,
			min_w = 0,
			shrink = 1,
		}),
	}
end

-- Back, forward, reload and the page's host, over the page.
local function navBar(): any
	return ui.row {
		h = 34,
		shrink = 0,
		gap = 2,
		items = "center",
		ui.row { gap = 2, Sidebar.navButtons() },
		ui.text {
			function()
				local t = H.active()
				return if t then string.match(t.url, "^%a+://([^/?#]+)") or t.url else ""
			end,
			pl = 8,
			grow = 1,
			truncate = true,
			min_w = 0,
			color = C.text_secondary,
			text_size = T.type.small.size,
		},
	}
end

-- A live picture of agent tab `id`: its title over the screencast (`host:cast<tab>`), else its last picture. A
-- click shows the page itself.
local function preview(id: number): any
	local function entry(): any?
		for _, a in H.activity:get() do
			if a.tab == id then
				return a
			end
		end
		return nil
	end
	return B.pressable {
		press_scale = 1,
		w_full = true,
		gap = 0,
		direction = "column",
		rounded = T.radius.lg,
		overflow = "hidden",
		bg = C.card,
		border = 1,
		border_color = function()
			local a = entry()
			return if a and a.status == "working" then C.accent_line else C.line_subtle
		end,
		hover = { border_color = C.line_strong },
		role = "button",
		label = function()
			local t = H.tab(id)
			return "Show " .. (if t then t.title else "tab")
		end,
		on_click = function()
			H.act("select_tab", id)
			Full.paneMode:set("page")
		end,
		ui.row {
			h = 32,
			px = 10,
			gap = 8,
			items = "center",
			ui.div { shrink = 0, color = C.text_muted, Icons.icon("globe", 13) },
			ui.text { function()
				local t = H.tab(id)
				return if t then t.title else ""
			end, grow = 1, truncate = true, min_w = 0, text_size = T.type.small.size, weight = 500 },
			ui.show(function()
				local a = entry()
				return a ~= nil and (a.status == "working" or a.status == "waiting")
			end, function()
				return Orb { status = function()
					local a = entry()
					return if a then a.status else "idle"
				end, size = 12 }
			end),
		},
		ui.div {
			h = 190,
			w_full = true,
			bg = C.page,
			overflow = "hidden",
			ui.show(function()
				local a = entry()
				return a ~= nil and a.frame ~= nil
			end, function()
				return ui.image { src = function()
					local a = entry()
					return if a then a.frame or "" else ""
				end, w_full = true, h_full = true, fit = "cover", object_position = { 0.5, 0 } }
			end, function()
				return Tabtools.picture(id, { w_full = true, h_full = true })
			end),
		},
	}
end

-- The pane's Live view: each agent tab, live (the subagents' list is the conversation's, under their step).
local function live(): any
	return ui.scroll {
		grow = 1,
		ui.column {
			p = 6,
			gap = 10,
			ui.each(paneTabs, preview, {
				key = function(id: number)
					return id
				end,
				gap = 10,
				enter = { opacity = { 0, 1 }, y = { 6, 0 }, duration = M.medium, ease = M.ease.enter },
			}),
			ui.show(function()
				return #paneTabs:get() == 0
			end, function()
				return ui.column {
					items = "center",
					gap = 6,
					py = 40,
					color = C.text_faint,
					Icons.icon("activity", 18),
					ui.text { "Nothing live yet", weight = 500, color = C.text_secondary },
					ui.text { "Pages the agent opens show here as it works.", color = C.text_muted, text_size = T.type.small.size },
				}
			end),
		},
	}
end

local function pane(page: () -> any): any
	return ui.column {
		w = Full.paneWidth,
		shrink = 1,
		min_w = 260,
		h_full = true,
		relative = true,
		pr = S.gap,
		pb = S.gap,
		Resize { value = Full.paneWidth, min = 260, max = 960, default = 520 },
		tabStrip(),
		ui.switch(Full.paneMode, {
			live = live,
		}, function()
			return ui.column { grow = 1, min_h = 0, navBar(), ui.row { grow = 1, min_h = 0, page() } }
		end),
	}
end

-- The content area while full-screen. `page` is the shell's page card (the web view and what draws over it).
function Full.view(page: () -> any): any
	return ui.column {
		w_full = true,
		h_full = true,
		focusable = true,
		focus = { outline = 0 },
		on_mount = function()
			ui.after(50, Composer.focus)
		end,
		on_key = function(e: any)
			-- Esc with a draft in the composer is the composer's.
			if e.key == "Escape" and Composer.draft:peek() == "" then
				exit()
				return true
			end
			return false
		end,
		ui.row {
			grow = 1,
			min_h = 0,
			left(),
			middle(),
			ui.show(Full.paneOpen, function()
				return pane(page)
			end),
		},
	}
end

return Full
