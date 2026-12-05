--!strict
-- The full-screen chat (⌘⇧F, `agent_fullscreen`): the content area becomes the conversation. Left, the projects and
-- chats; in the middle the transcript and composer at a reading width under a "project › chat" bar; right, the page
-- the agent uses (the window's one web view, placed here) with a tab per agent tab of the chat and its subagents and
-- a Subagents tab listing them live. The right pane resizes from its left edge and folds away. Esc goes back.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Orb = require("../kit/orb")
local Resize = require("../kit/resize")
local H = require("../host")
local Sidebar = require("./sidebar")
local Header = require("./agent/header")
local Messages = require("./agent/messages")
local Approval = require("./agent/approval")
local Composer = require("./agent/composer")
local Tree = require("./agent/subagents")
local Subagents = require("./subagents")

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
-- What the right pane shows: "page" (the web view) or "subagents" (the live list).
Full.paneMode = ui.state("full_pane_mode", "page")

function Full.commands()
	ui.command { id = "agent_fullscreen", title = "Full-Screen Chat", menu = "View", key = "cmd+shift+f", run = function()
		H.act("agent_fullscreen")
	end }
end

local function exit()
	H.act("agent_fullscreen", false)
end

-- ── Left: projects and chats ────────────────────────────────────────────────────────────────────────────────────

local function caps(text: string): any
	return ui.text { text, px = 10, pt = 14, pb = 4, color = C.text_faint, text_size = T.type.caps.size, weight = T.type.caps.weight }
end

local function listRow(props: { [any]: any }): any
	local node: { [any]: any } = {
		press_scale = 1,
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

local function projectRows(): any
	return ui.each(ui.computed(function(): { any }
		local list = {}
		for i, p in H.projects:get() do
			if i <= 8 then
				table.insert(list, { id = p.id, name = p.name, open = p.open })
			end
		end
		return list
	end), function(p: any)
		return listRow {
			label = "Project " .. p.name,
			bg = if p.open then C.selected else C.clear,
			color = if p.open then C.text else C.text_secondary,
			on_click = function()
				H.act("open_project", if p.open then nil else p.id)
			end,
			ui.div { color = C.text_muted, Icons.icon("folder", 14) },
			ui.text { p.name, grow = 1, truncate = true, min_w = 0, text_size = T.type.label.size },
		}
	end, { gap = 1 })
end

-- Top-level chats (not subagents), newest first; the open project's only while one is open.
local chatList = ui.computed(function(): { any }
	local project = nil
	for _, p in H.projects:get() do
		if p.open then
			project = p
		end
	end
	local list = {}
	for _, c in H.chats:get() do
		local any = c :: any
		if any.parent == nil and (project == nil or table.find(project.chats, c.id) ~= nil) and #list < 40 then
			table.insert(list, { id = c.id, title = c.title })
		end
	end
	return list
end)

local function chatRow(c: any): any
	return listRow {
		label = c.title,
		bg = function()
			local open = H.chat:get()
			return if open and open.id == c.id then C.selected else C.clear
		end,
		color = function()
			local open = H.chat:get()
			return if open and open.id == c.id then C.text else C.text_secondary
		end,
		on_click = function()
			H.act("open_chat", c.id)
		end,
		ui.text { c.title, grow = 1, truncate = true, min_w = 0, text_size = T.type.label.size },
		ui.show(function()
			return running(c.id) ~= nil
		end, function()
			return Orb { status = function()
				return running(c.id) or "idle"
			end, size = 12 }
		end),
	}
end

local function left(): any
	return ui.column {
		w = 200,
		shrink = 0,
		h_full = true,
		px = 6,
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
		ui.scroll {
			grow = 1,
			ui.column {
				pb = 12,
				ui.show(function()
					return #H.projects:get() > 0
				end, function()
					return ui.column { caps("PROJECTS"), projectRows() }
				end),
				caps("CHATS"),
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
				ui.each(chatList, chatRow, {
					key = function(c: any)
						return c.id
					end,
					gap = 1,
				}),
			},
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
			Tree.view(),
			Messages.view(),
			Approval.view(),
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

local function paneTab(props: { label: string, lit: () -> boolean, on_click: () -> (), [number]: any }): any
	local node: { [any]: any } = {
		press_scale = 1,
		h = 28,
		px = 10,
		gap = 6,
		max_w = 190,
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
	}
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
			label = "Subagents",
			lit = function()
				return Full.paneMode:get() == "subagents"
			end,
			on_click = function()
				Full.paneMode:set("subagents")
			end,
			Icons.icon("branch", 13),
			ui.text { "Subagents", text_size = T.type.small.size, weight = 500 },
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
			return paneTab {
				label = "Show " .. (if t then t.title else "tab"),
				lit = function()
					local t = H.tab(id)
					return Full.paneMode:get() == "page" and t ~= nil and t.active
				end,
				on_click = function()
					H.act("select_tab", id)
					Full.paneMode:set("page")
				end,
				ui.div { shrink = 0, Icons.icon("globe", 12) },
				ui.text { function()
					local t = H.tab(id)
					return if t then t.title else ""
				end, truncate = true, min_w = 0, text_size = T.type.small.size },
			}
		end, {
			key = function(id: number)
				return id
			end,
			direction = "row",
			gap = 2,
			min_w = 0,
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
			subagents = function()
				return ui.column {
					grow = 1,
					min_h = 0,
					rounded = T.radius.card,
					overflow = "hidden",
					bg = C.card,
					border = 1,
					border_color = C.line_subtle,
					Subagents.list(function()
						Full.paneMode:set("page")
					end),
				}
			end,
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
