--!strict
-- Projects: a folder, instructions and a board that go before every prompt of its chats.
--   Projects.picker()  the header's chip: the chat's project; open one, start one, move this chat
--   Projects.view()    a project's page in the panel: instructions, the board (what agents posted), its chats
--   Projects.dialog()  "New project": a name and a folder
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Orb = require("../../kit/orb")
local Menu = require("../../kit/menu")
local Tip = require("../../kit/tooltip")
local Field = require("../../kit/field")
local Dialog = require("../../kit/dialog")
local Toast = require("../../kit/toast")
local H = require("../../host")
local Names = require("./names")

local C, M = T.color, T.motion
local Projects = {}

-- The project page shown in the panel (a project id; 0: the chat).
Projects.page = ui.state("project_page", 0)
Projects.creating = ui.state("new_project_open", false)

-- The project the open chat is in, else the open project.
local function current(): any?
	local chat = H.chat:get() :: any
	if chat and chat.project then
		return H.project(chat.project)
	end
	for _, p in H.projects:get() do
		if p.open then
			return p
		end
	end
	return nil
end

local function basename(path: string): string
	return string.match(path, "([^/]+)/*$") or path
end

local function ago(t: number): string
	local d = os.time() - t
	if d < 3600 then
		return math.max(1, math.floor(d / 60)) .. "m"
	elseif d < 86400 then
		return math.floor(d / 3600) .. "h"
	end
	return math.floor(d / 86400) .. "d"
end

function Projects.picker(): any
	local open = ui.state("project_picker_open", false)
	return Menu.menu {
		open = open,
		label = "Project",
		w = 280,
		anchor = B.pressable(Tip.add({
			h = 26,
			pl = 7,
			pr = 6,
			gap = 5,
			min_w = 0,
			shrink = 1,
			rounded = T.radius.sm,
			color = C.text_muted,
			hover = { bg = C.raised, color = C.text_secondary },
			role = "button",
			on_click = function()
				open:set(not open:peek())
			end,
			Icons.icon("layers", 13),
			ui.text {
				function()
					local p = current()
					return if p then p.name else "No project"
				end,
				text_size = T.type.small.size,
				truncate = true,
				min_w = 0,
				max_w = 120,
			},
			Icons.icon("chevron_down", 12),
		}, "Project")),
		build = function()
			local chat = H.chat:peek() :: any
			local here = current()
			local items = { Menu.header("PROJECTS") }
			for _, p in H.projects:peek() do
				table.insert(items, Menu.item {
					label = p.name,
					icon = "layers",
					detail = #p.chats .. (if #p.chats == 1 then " chat" else " chats"),
					checked = here ~= nil and here.id == p.id,
					on_click = function()
						H.act("open_project", p.id)
						Projects.page:set(p.id)
					end,
				})
			end
			table.insert(items, Menu.item {
				label = "No project",
				checked = here == nil,
				on_click = function()
					H.act("open_project", nil)
				end,
			})
			table.insert(items, Menu.item { label = "New project…", icon = "plus", on_click = function()
				Projects.creating:set(true)
			end })
			if chat then
				table.insert(items, Menu.separator())
				table.insert(items, Menu.header("MOVE THIS CHAT"))
				for _, p in H.projects:peek() do
					if p.id ~= chat.project then
						table.insert(items, Menu.item { label = "To " .. p.name, icon = "arrow_up", on_click = function()
							H.act("move_chat_to_project", { chat = chat.id, project = p.id })
							Toast.show("Moved to " .. p.name)
						end })
					end
				end
				if chat.project then
					table.insert(items, Menu.item { label = "Out of the project", icon = "close", on_click = function()
						H.act("move_chat_to_project", { chat = chat.id, project = nil })
					end })
				end
			end
			return ui.column(items)
		end,
	}
end

-- ── The project page ────────────────────────────────────────────────────────────────────────────────────────────
local function section(title: string, right: any?): any
	return ui.row {
		items = "center",
		pt = 6,
		ui.text { string.upper(title), grow = 1, color = C.text_muted, text_size = T.type.caps.size, weight = T.type.caps.weight, letter_spacing = 0.8 },
		right,
	}
end

local function chatRow(id: number): any
	local info: any = nil
	for _, c in H.chats:peek() do
		if c.id == id then
			info = c
		end
	end
	if not info then
		return ui.div {}
	end
	local running: string? = nil
	for _, r in H.running:peek() do
		if r.chat == id then
			running = if r.pending_approval then "waiting" else r.status
		end
	end
	local a = H.agent(info.agent)
	return B.pressable {
		press_scale = 1,
		h = 44,
		px = 10,
		gap = 10,
		rounded = T.radius.md,
		hover = { bg = C.raised },
		role = "button",
		label = info.title,
		on_click = function()
			Projects.page:set(0)
			H.act("open_chat", id)
		end,
		if info.parent then ui.div { color = C.text_faint, w = 22, items = "center", Icons.icon("branch", 13) } else Names.chip(a, 22, C.card),
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 1,
			ui.text { info.title, truncate = true, text_size = T.type.label.size, weight = 500 },
			ui.text {
				(if a then Names.name(a) else info.agent) .. (if info.parent then "  ·  subagent" else ""),
				text_size = 11.5,
				color = C.text_muted,
			},
		},
		if running then Orb { status = running, size = 14 } else ui.text { ago(info.updated), text_size = 11.5, color = C.text_faint, font = T.font.mono },
	}
end

local function page(id: number): any
	local p = H.project(id)
	if not p then
		return ui.div {}
	end
	local project = p :: any
	local draft = ui.use_state(project.instructions)
	local changed = ui.computed(function()
		local now = H.project(id)
		return now ~= nil and draft:get() ~= now.instructions
	end)
	local notes = {}
	for i = #project.notes, 1, -1 do
		local n = project.notes[i]
		table.insert(notes, ui.row {
			gap = 10,
			items = "start",
			ui.div { w = 6, h = 6, mt = 8, shrink = 0, rounded = 3, bg = C.accent },
			ui.column {
				grow = 1,
				min_w = 0,
				gap = 2,
				ui.text { n.text, wrap = true, line_height = 20, text_size = T.type.label.size, selectable = true },
				ui.text { ago(n.created) .. " ago", text_size = 11.5, color = C.text_faint },
			},
		})
	end
	local board = H.board:peek()
	local posts = {}
	for i = #board.posts, 1, -1 do
		local post = board.posts[i]
		local a = H.agent(post.agent)
		local who = (if a then Names.name(a) else post.agent) .. " · chat " .. post.chat
		if post.to then
			who ..= " → chat " .. post.to
		end
		table.insert(posts, ui.column {
			gap = 2,
			ui.text { who, text_size = 11.5, weight = 500, color = C.text_muted },
			ui.text { post.text, wrap = true, line_height = 20, text_size = T.type.label.size, selectable = true },
			ui.text { ago(post.at) .. " ago", text_size = 11.5, color = C.text_faint },
		})
	end
	local chats = {}
	for _, cid in project.chats do
		table.insert(chats, chatRow(cid))
	end
	return ui.scroll {
		grow = 1,
		ui.column {
			px = 18,
			pt = 4,
			pb = 20,
			gap = 14,
			ui.row {
				gap = 4,
				items = "center",
				ml = -8,
				B.icon { icon = "arrow_left", size = 15, tooltip = "Back to the chat", on_click = function()
					Projects.page:set(0)
				end },
				ui.text { "PROJECT", color = C.text_muted, text_size = T.type.caps.size, weight = T.type.caps.weight, letter_spacing = 0.8 },
			},
			ui.column {
				gap = 8,
				ui.text { project.name, font = T.font.display, text_size = 26, weight = 500, wrap = true },
				ui.row {
					gap = 6,
					items = "center",
					color = C.text_muted,
					ui.div { color = C.accent_text, Icons.icon("folder", 13) },
					ui.text { project.folder, font = T.font.mono, text_size = T.type.mono.size, truncate = true, selectable = true },
				},
			},
			ui.row {
				gap = 6,
				B.button { "New chat here", tone = "primary", size = "sm", icon = "compose", on_click = function()
					local chat = H.chat:peek()
					H.act("open_project", id)
					H.act("new_chat", { agent = if chat then chat.agent else "claude-code", cwd = project.folder })
					Projects.page:set(0)
				end },
				if project.open
					then nil
					else B.button { "Make it the open project", tone = "ghost", size = "sm", on_click = function()
						H.act("open_project", id)
					end },
			},
			section("Instructions", ui.show(changed, function()
				return B.button { "Save", tone = "primary", size = "sm", on_click = function()
					H.act("set_project_instructions", { id = id, instructions = draft:peek() })
					Toast.show("Saved instructions", { kind = "success" })
				end }
			end)),
			ui.textarea {
				label = "Instructions",
				value = draft,
				placeholder = "What every chat here should know: goals, constraints, where things go.",
				placeholder_color = C.text_faint,
				wrap = true,
				w_full = true,
				h = 72,
				px = 12,
				py = 9,
				rounded = T.radius.md,
				bg = C.inset,
				border = 1,
				border_color = C.line,
				focus = { border_color = C.accent },
				color = C.text,
				caret_color = C.accent,
				line_height = 21,
			},
			section("Board"),
			if board.project ~= id
				then ui.text { "The board shows for the open chat's project. Open a chat here to see it.", color = C.text_muted, text_size = T.type.small.size, wrap = true }
				elseif #posts > 0 then ui.column {
					gap = 12,
					p = 14,
					rounded = T.radius.lg,
					bg = C.card,
					border = 1,
					border_color = C.line_subtle,
					table.unpack(posts),
				}
				else ui.text { "Agents post here as they work: findings, questions, messages to each other.", color = C.text_muted, text_size = T.type.small.size, wrap = true },
			if #notes > 0 then section("Notes") else nil,
			if #notes > 0
				then ui.column {
					gap = 12,
					p = 14,
					rounded = T.radius.lg,
					bg = C.card,
					border = 1,
					border_color = C.line_subtle,
					table.unpack(notes),
				}
				else nil,
			section("Chats  ·  " .. #project.chats),
			if #chats > 0 then ui.column { gap = 1, mx = -10, table.unpack(chats) } else ui.text { "No chats yet.", color = C.text_muted, text_size = T.type.small.size },
		},
	}
end

function Projects.view(): any
	return ui.presence(function()
		local id = Projects.page:get()
		if id == 0 then
			return nil
		end
		-- Rebuilt when the project changes (a note, a chat, its instructions saved) or its board gets a post.
		local p = H.project(id) :: any
		local board = H.board:get()
		local last = board.posts[#board.posts]
		local posts = tostring(board.project) .. ":" .. (if last then last.id else 0)
		return if p then id .. ":" .. #p.notes .. ":" .. #p.chats .. ":" .. tostring(p.open) .. ":" .. #p.instructions .. ":" .. posts else nil
	end, function(key: string)
		return page(tonumber(string.match(key, "^(%d+)")) :: number)
	end, {
		grow = 1,
		mode = "wait",
		enter = { opacity = { 0, 1 }, x = { 10, 0 }, duration = M.medium, ease = M.ease.enter },
		exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
	})
end

function Projects.dialog(): any
	local name = ui.state("new_project_name", "")
	local folder = ui.state("new_project_folder", "")
	local function create()
		local n = name:peek()
		if string.match(n, "^%s*$") then
			return
		end
		local f = folder:peek()
		H.act("new_project", { name = n, folder = if f ~= "" then f else nil })
		Projects.creating:set(false)
		name:set("")
		folder:set("")
		Toast.show("Started " .. n, { kind = "success" })
	end
	return Dialog {
		open = Projects.creating,
		title = "New project",
		w = 440,
		ui.column {
			p = 22,
			gap = 16,
			ui.text {
				"A project keeps a folder, instructions and a board that go before every prompt of its chats.",
				color = C.text_muted,
				wrap = true,
				line_height = 20,
			},
			Field { label = "Name", value = name, placeholder = "Lisbon trip" },
			Field {
				label = "Folder",
				value = folder,
				placeholder = "~/Kite/Projects/…",
				mono = true,
				hint = "Leave empty for ~/Kite/Projects/<name>. Agents work in this folder.",
			},
			ui.row {
				justify = "end",
				gap = 8,
				pt = 4,
				B.button { "Cancel", tone = "ghost", on_click = function()
					Projects.creating:set(false)
				end },
				B.button { "Create project", tone = "primary", on_click = create },
			},
		},
	}
end

return Projects
