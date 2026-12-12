--!strict
-- The full-screen chat (⌘⇧F, `agent_fullscreen`): the content area becomes the conversation, over the Light grid.
-- Left, the projects and chats; in the middle the transcript and composer at a reading width under a "project › chat" bar; right, the page
-- the agent uses (the window's one web view, placed here) with a tab per agent tab of the chat and its subagents
-- (each closes with its ×) and a Live tab showing them all live. The right pane resizes from its left edge and folds away. Esc goes back.
local T = require("../kit/tokens")
local Focus = require("../kit/focus")
local B = require("../kit/button")
local Tip = require("../kit/tooltip")
local Icons = require("../kit/icons")
local Logos = require("../kit/logos")
local Resize = require("../kit/resize")
local LightGrid = require("../kit/lightgrid")
local H = require("../host")
local Pages = require("./pages")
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
local LIST, CHAT, PANE = 248, 400, 260
Full.chatMin = CHAT

-- The open chat is full-screen (and AI is on).
Full.on = ui.computed(function(): boolean
	local chat = H.chat:get()
	return chat ~= nil and H.ai_enabled:get() and table.find(H.fullscreen:get(), chat.id) ~= nil
end)
Full.paneWidth = ui.persist("full_pane_width", 340)
Full.paneOpen = ui.persist("full_pane_open", true)
-- What the right pane shows: "live" (a live picture of each agent tab) or "page" (the web view).
Full.paneMode = ui.state("full_pane_mode", "live")

local focusOnEntry = Focus.guard(Composer.focus)

function Full.commands()
	-- Capture intent when entering, not when the previous view finishes leaving.
	ui.effect(function()
		if Full.on:get() then
			focusOnEntry = Focus.guard(Composer.focus)
		end
	end)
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
		h = 40,
		px = 10,
		gap = 10,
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

-- A section's head: its name as an eyebrow, a + and a chevron that folds it.
local function sectionHead(name: string, open: any, add: () -> ()): any
	return ui.row {
		h = 28,
		mt = 8,
		items = "center",
		ui.text {
			string.upper(name),
			grow = 1,
			color = C.text_muted,
			text_size = T.type.caps.size,
			weight = T.type.caps.weight,
			letter_spacing = T.type.caps.size * 0.08,
		},
		B.icon { icon = "plus", size = 12, tooltip = "New " .. string.lower(name), on_click = add },
		B.icon { icon = "chevron_down", size = 12, tooltip = "Fold " .. string.lower(name), on_click = function()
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
			bg = if p.open then C.selected else C.clear,
			shadow = if p.open then T.shadow.row else nil,
			color = if p.open then C.text else C.text_muted,
			on_click = function()
				H.act("open_project", if p.open then nil else p.id)
			end,
			Icons.icon("folder", 12),
			ui.text { p.name, grow = 1, truncate = true, min_w = 0, text_size = T.type.body.size },
			ui.text { tostring(p.count), tabular = true, color = C.text_muted, text_size = 12 },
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

local function agentOf(id: number): string?
	for _, c in H.chats:get() do
		if c.id == id then
			return c.agent
		end
	end
	return nil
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
		return ui.text {
			string.upper(string.sub(key, 3)),
			h = 28,
			pt = 9,
			color = C.text_muted,
			text_size = T.type.caps.size,
			weight = T.type.caps.weight,
			letter_spacing = T.type.caps.size * 0.08,
		}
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
		shadow = function()
			return if isOpen() then T.shadow.row else nil
		end,
		color = function()
			return if isOpen() then C.text else C.text_muted
		end,
		on_click = function()
			H.act("open_chat", id)
		end,
		-- Its agent's provider logo (the chat's model pill can change the agent).
		ui.switch(function()
			return agentOf(id) or ""
		end, {}, function()
			return Logos.mark(agentOf(id), 16)
		end),
		ui.text { function()
			return title(id)
		end, grow = 1, truncate = true, min_w = 0, text_size = T.type.body.size, weight = function()
			return if isOpen() then T.type.label.weight else T.type.body.weight
		end },
		-- Its status square, while it runs.
		ui.show(function()
			return running(id) ~= nil
		end, function()
			return ui.div { w = 8, h = 8, shrink = 0, bg = function()
				return if running(id) == "waiting" then C.waiting else C.working
			end }
		end),
		ui.show(isOpen, function()
			return B.icon {
				icon = "archive",
				size = 12,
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
		w = LIST,
		shrink = 0,
		h_full = true,
		px = 12,
		bg = C.window .. "99", -- the window's ink at 60% over the grid
		border_sides = { 0, 1, 0, 0 },
		border_color = C.line,
		-- The window toolbar always owns the traffic lights and sidebar toggle.
		ui.div { h = 12, shrink = 0 },
		B.button {
			"New chat",
			icon = "plus",
			shrink = 0,
			w_full = true,
			h = T.size.field,
			label = "New chat",
			tooltip = Tip.card("New chat", "⌘⇧E"),
			tooltip_delay = M.tooltip_delay,
			on_click = function()
				Header.newChat()
				ui.after(50, Focus.guard(Composer.focus))
			end,
		},
		listRow {
			label = "Automations",
			mt = 4,
			shrink = 0,
			color = C.text_muted,
			on_click = function()
				Header.openSettings("automations")
			end,
			Icons.icon("bolt", 12),
			ui.text { "Automations", grow = 1, text_size = T.type.body.size },
		},
		ui.scroll {
			grow = 1,
			ui.column {
				pb = 12,
				ui.show(function()
					return #H.projects:get() > 0
				end, function()
					return ui.column {
						sectionHead("Projects", Full.projectsOpen, function()
							Projects.creating:set(true)
						end),
						ui.show(Full.projectsOpen, projectRows),
					}
				end),
				sectionHead("Chats", Full.chatsOpen, function()
					Header.newChat()
					ui.after(50, Focus.guard(Composer.focus))
				end),
				ui.show(Full.chatsOpen, function()
					return ui.each(chatKeys, chatRow, {
						key = function(k: any)
							return k
						end,
						gap = 4,
					})
				end),
			},
		},
		listRow {
			label = "Archived",
			mb = 12,
			shrink = 0,
			color = function()
				return if Full.archivedOpen:get() then C.text else C.text_muted
			end,
			bg = function()
				return if Full.archivedOpen:get() then C.selected else C.clear
			end,
			on_click = function()
				Full.archivedOpen:set(not Full.archivedOpen:peek())
			end,
			Icons.icon("archive", 12),
			ui.text { "Archived", grow = 1, text_size = T.type.body.size },
		},
	}
end

-- ── Top bar: project › chat, the pane and the way out ───────────────────────────────────────────────────────────

-- Keep the composer mounted when the sidebar folds. If there isn't room for all
-- three columns, the same controls open temporary drawers below this bar.
local function topBar(room: any, drawer: any): any
	local function toggle(which: string)
		drawer:set(if drawer:peek() == which then "" else which)
	end
	return ui.row {
		w_full = true,
		h = S.titlebar,
		shrink = 0,
		window_drag = true,
		items = "center",
		gap = 10,
		pl = function() return if room:get() < LIST + CHAT then 12 else 40 end,
		pr = 8,
		ui.show(function()
			return room:get() < LIST + CHAT
		end, function()
			return B.icon { icon = "sidebar", tooltip = "Chats and projects", on_click = function()
				toggle("chats")
			end }
		end),
		ui.text {
			function()
				local chat = H.chat:get() :: any
				local p = if chat then H.project(chat.project) else nil
				return if p then p.name else "No project"
			end,
			max_w = "30%",
			min_w = 0,
			truncate = true,
			color = C.text_muted,
			text_size = 13,
		},
		ui.div { shrink = 0, color = C.text_muted, Icons.icon("chevron_right", 12) },
		ui.text {
			function()
				local chat = H.chat:get()
				return if chat then chat.title else ""
			end,
			grow = 1,
			truncate = true,
			min_w = 0,
			color = C.text,
			text_size = 13,
			weight = T.type.label.weight,
		},
		B.icon {
			icon = "panel",
			size = 14,
			tooltip = "Show or hide the page",
			on_click = function()
				if room:peek() < LIST + CHAT + PANE then
					toggle("page")
				else
					Full.paneOpen:set(not Full.paneOpen:peek())
				end
			end,
		},
		B.icon { icon = "close", size = 14, tooltip = "Leave full screen", keys = "Esc", on_click = exit },
	}
end

-- ── Middle: the conversation at a reading width ─────────────────────────────────────────────────────────────────

local function middle(room: any, drawer: any): any
	return ui.column {
		grow = 1,
		min_w = function() return math.min(room:get(), CHAT) end,
		h_full = true,
		items = "center",
		topBar(room, drawer),
		ui.column {
			w_full = true,
			max_w = MEASURE + 48,
			px = 24,
			pb = 12,
			grow = 1,
			min_h = 0,
			Strip.top(),
			Messages.view(),
			Question.view(),
			Approval.view(),
			Control.pill(),
			Composer.view(40),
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

-- One accent glow per view: a pending approval, a question or the subagents' tray has it first; else, while the Live
-- view shows a tab the agent works in, that preview has it, not the composer.
local function cardHasGlow(): boolean
	local chat = H.chat:get() :: any
	return chat ~= nil and (chat.pending ~= nil or chat.question ~= nil or (chat.children ~= nil and #chat.children > 0))
end

Composer.glowTaken = function(): boolean
	if cardHasGlow() or not (Full.on:get() and Full.paneOpen:get() and Full.paneMode:get() == "live") then
		return false
	end
	for _, id in paneTabs:get() do
		for _, a in H.activity:get() do
			if a.tab == id and a.status == "working" then
				return true
			end
		end
	end
	return false
end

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

-- The agent whose chat (the open one or a subagent of it) opened tab `id`.
local function tabAgent(id: number): string?
	local t = H.tab(id) :: any
	local chat = H.chat:get() :: any
	if not t or not chat then
		return nil
	end
	if chat.id == t.agent_chat then
		return chat.agent
	end
	for _, item in Subagents.flat() do
		if item.c.id == t.agent_chat then
			return item.c.agent
		end
	end
	return nil
end

local function paneTab(props: { label: string, lit: () -> boolean, on_click: () -> (), on_aux_click: (() -> ())?, pr: number?, shrink: number?, on_hover: ((boolean) -> ())?, [number]: any }): any
	local node: { [any]: any } = {
		press_scale = 1,
		h = 28,
		px = 10,
		gap = 6,
		max_w = 150,
		min_w = 56,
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
			ui.text { "Live", text_size = 12, weight = T.type.label.weight },
			ui.show(function()
				return working:get() > 0
			end, function()
				return ui.text { function()
					return tostring(working:get())
				end, tabular = true, color = C.text_muted, text_size = 12 }
			end),
		},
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
				Logos.mark(tabAgent(id), 14),
				ui.text { function()
					local t = H.tab(id)
					return if t then t.title else ""
				end, shrink = 1, truncate = true, min_w = 0, text_size = 12 },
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

-- Navigation lives in the window toolbar. Keep this line aligned with the Live pane header.
local function pageHost(): any
	return ui.text {
		function()
			if Pages.privateLocked() then return "Private tabs locked" end
			local t = H.active()
			return if t then string.match(t.url, "^%a+://([^/?#]+)") or t.url else ""
		end,
		h = 34,
		line_height = 34,
		shrink = 0,
		truncate = true,
		min_w = 0,
		color = C.text,
		text_size = 13,
		weight = T.type.label.weight,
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
	local function working(): boolean
		local a = entry()
		return a ~= nil and a.status == "working"
	end
	local function lit(): boolean
		return working() and not cardHasGlow()
	end
	return B.pressable {
		press_scale = 1,
		w_full = true,
		gap = 0,
		direction = "column",
		items = "stretch",
		rounded = T.radius.md,
		overflow = "hidden",
		bg = C.selected,
		-- The one the agent works in: the accent stroke and its glow, unless a card over the composer has the glow.
		border = 1.5,
		border_color = function()
			return if lit() then C.accent else C.clear
		end,
		shadow = function()
			return if lit() then T.shadow.glow else nil
		end,
		role = "button",
		label = function()
			local t = H.tab(id)
			return "Show " .. (if t then t.title else "tab")
		end,
		on_click = function()
			H.act("select_tab", id)
			Full.paneMode:set("page")
		end,
		ui.div {
			h = 152,
			w_full = true,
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
		ui.row {
			h = 36,
			px = 12,
			gap = 8,
			items = "center",
			Logos.mark(tabAgent(id), 14),
			ui.text { function()
				local t = H.tab(id)
				return if t then t.title else ""
			end, grow = 1, truncate = true, min_w = 0, text_size = 12, color = C.text_muted },
			ui.show(function()
				local a = entry()
				return a ~= nil and (a.status == "working" or a.status == "waiting")
			end, function()
				return ui.div { w = 8, h = 8, shrink = 0, bg = C.accent }
			end),
		},
	}
end

-- The pane's Live view: each agent tab, live (the subagents' list is the conversation's, under their step).
local function live(): any
	return ui.column {
		grow = 1,
		min_h = 0,
		ui.text {
			function()
				local n = #paneTabs:get()
				return "Live  ·  " .. n .. (if n == 1 then " tab" else " tabs")
			end,
			h = 34,
			shrink = 0,
			line_height = 34,
			text_size = 13,
			weight = T.type.label.weight,
		},
		ui.scroll {
			grow = 1,
			ui.column {
				gap = 12,
				ui.each(paneTabs, preview, {
					key = function(id: number)
						return id
					end,
					gap = 12,
					enter = { opacity = { 0, 1 }, y = { 6, 0 }, duration = M.medium, ease = M.ease.enter },
				}),
				ui.show(function()
					return #paneTabs:get() == 0
				end, function()
					return ui.column {
						items = "center",
						gap = 6,
						py = 40,
						ui.text { "Nothing live yet", weight = T.type.label.weight, color = C.text },
						ui.text { "Pages the agent opens show here as it works.", color = C.text_muted, text_size = 13, wrap = true, align = "center" },
					}
				end),
			},
		},
	}
end

local function pane(page: () -> any, compact: boolean): any
	return ui.column {
		w = if compact then "100%" else Full.paneWidth,
		shrink = 1,
		min_w = PANE,
		h_full = true,
		relative = true,
		px = 16,
		pb = 16,
		bg = C.window .. "CC", -- the window's ink at 80% over the grid
		border_sides = { 0, 0, 0, 1 },
		border_color = C.line,
		if compact then nil else Resize { value = Full.paneWidth, min = PANE, max = 960, default = 340 },
		tabStrip(),
		ui.switch(Full.paneMode, {
			live = live,
		}, function()
			return ui.column { grow = 1, min_h = 0, pageHost(), ui.row { grow = 1, min_h = 0, rounded = T.radius.md, overflow = "hidden", border = 1, border_color = C.line, page() } }
		end),
	}
end

-- The content area while full-screen. `page` is the shell's page card (the web view and what draws over it).
function Full.view(page: () -> any): any
	local room = ui.use_state(1024)
	local drawer = ui.use_state("")
	return ui.column {
		w_full = true,
		h_full = true,
		relative = true,
		overflow = "hidden",
		focusable = true,
		focus = { outline = 0 },
		on_mount = function()
			ui.after(50, focusOnEntry)
		end,
		on_key = function(e: any)
			-- Esc with a draft in the composer is the composer's.
			if e.key == "Escape" and drawer:peek() ~= "" then
				drawer:set("")
				return true
			end
			if e.key == "Escape" and Composer.draft:peek() == "" then
				exit()
				return true
			end
			return false
		end,
		on_resize = function(size: any)
			room:set(size.w)
			if size.w >= LIST + CHAT + PANE or (size.w >= LIST + CHAT and drawer:peek() == "chats") then
				drawer:set("")
			end
		end,
		LightGrid(),
		ui.row {
			grow = 1,
			min_w = 0,
			min_h = 0,
			ui.show(function() return room:get() >= LIST + CHAT end, left),
			middle(room, drawer),
			ui.show(function()
				return room:get() >= LIST + CHAT + PANE and Full.paneOpen:get()
			end, function()
				return pane(page, false)
			end),
		},
		ui.show(function() return drawer:get() ~= "" end, function()
			return ui.row {
				absolute = true, top = S.titlebar, bottom = 0,
				right = function() return if drawer:get() == "chats" then math.max(0, room:get() - LIST) else 0 end,
				w = function() return if drawer:get() == "chats" then LIST else math.min(room:get(), Full.paneWidth:get()) end,
				bg = C.window, hit = "target", shadow = T.shadow.raised,
				ui.switch(drawer, {
					chats = left,
					page = function() return pane(page, true) end,
				}),
			}
		end),
	}
end

return Full
