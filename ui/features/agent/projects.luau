--!strict
-- Projects: a folder, instructions and a board that go before every prompt of its chats.
--   Projects.view()    a project's page in the panel: instructions, the board (what agents posted), its chats
--   Projects.dialog()  "New project": a name and a folder
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Orb = require("../../kit/orb")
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

local function ago(t: number): string
	local d = os.time() - t
	if d < 3600 then
		return math.max(1, math.floor(d / 60)) .. "m"
	elseif d < 86400 then
		return math.floor(d / 3600) .. "h"
	end
	return math.floor(d / 86400) .. "d"
end

-- ── The project page ────────────────────────────────────────────────────────────────────────────────────────────
local function section(title: string, right: any?): any
	return ui.row {
		items = "center",
		pt = 4,
		ui.text { string.upper(title), grow = 1, color = C.text_muted, text_size = T.type.caps.size, weight = T.type.caps.weight, letter_spacing = T.type.caps.size * 0.08 },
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
		if info.parent then ui.div { color = C.text_muted, w = 20, items = "center", Icons.icon("branch", 12) } else Names.chip(a, 20, C.window),
		ui.column {
			grow = 1,
			min_w = 0,
			ui.text { info.title, truncate = true, text_size = 13, weight = T.type.label.weight },
			ui.text {
				(if a then Names.name(a) else info.agent) .. (if info.parent then "  ·  subagent" else ""),
				text_size = 12,
				color = C.text_muted,
			},
		},
		if running then Orb { status = running, size = 12 } else ui.text { ago(info.updated), text_size = 12, color = C.text_muted },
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
			ui.div { w = 8, h = 8, mt = 5, shrink = 0, bg = C.accent },
			ui.column {
				grow = 1,
				min_w = 0,
				gap = 2,
				ui.text { n.text, wrap = true, line_height = 18, text_size = T.type.body.size, selectable = true },
				ui.text { ago(n.created) .. " ago", text_size = 12, color = C.text_muted },
			},
		})
	end
	local board = H.board:peek()
	local posts = {}
	for i = #board.posts, 1, -1 do
		local post = board.posts[i]
		local a = H.agent(post.agent)
		local who = (if a then Names.name(a) else post.agent) .. "  ·  chat " .. post.chat
		if post.to then
			who ..= " › chat " .. post.to
		end
		table.insert(posts, ui.column {
			gap = 2,
			ui.text { who, text_size = 12, color = C.text_muted },
			ui.text { post.text, wrap = true, line_height = 18, text_size = T.type.body.size, selectable = true },
			ui.text { ago(post.at) .. " ago", text_size = 12, color = C.text_muted },
		})
	end
	local chats = {}
	for _, cid in project.chats do
		table.insert(chats, chatRow(cid))
	end
	return ui.scroll {
		grow = 1,
		ui.column {
			px = 20,
			pt = 0,
			pb = 20,
			gap = 10,
			ui.row {
				gap = 2,
				items = "center",
				ml = -8,
				B.icon { icon = "back", size = 12, tooltip = "Back to the chat", on_click = function()
					Projects.page:set(0)
				end },
				ui.text { "PROJECT", color = C.text_muted, text_size = T.type.caps.size, weight = T.type.caps.weight, letter_spacing = T.type.caps.size * 0.08 },
			},
			ui.column {
				gap = 10,
				ui.text { project.name, text_size = T.type.display.size, weight = T.type.display.weight, letter_spacing = -T.type.display.size * 0.02, line_height = 40, wrap = true },
				ui.row {
					gap = 8,
					items = "center",
					color = C.text_muted,
					Icons.icon("folder", 14),
					ui.text { project.folder, text_size = 13, truncate = true, selectable = true },
				},
			},
			ui.row {
				gap = 8,
				flex_wrap = "wrap",
				B.button { "New chat here", tone = "primary", on_click = function()
					local chat = H.chat:peek()
					H.act("open_project", id)
					H.act("new_chat", { agent = if chat then chat.agent else "claude-code", cwd = project.folder })
					Projects.page:set(0)
				end },
				if project.open
					then nil
					else B.button { "Make it the open project", tone = "secondary", on_click = function()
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
				placeholder_color = C.text_muted,
				wrap = true,
				w_full = true,
				h = 76,
				px = 14,
				py = 12,
				rounded = T.radius.lg,
				bg = C.window,
				border = 1,
				border_color = C.line,
				focus = { border_color = C.accent },
				color = C.text,
				caret_color = C.accent,
				line_height = 20,
			},
			section("Board"),
			if board.project ~= id
				then ui.text { "The board shows for the open chat's project. Open a chat here to see it.", color = C.text_muted, text_size = 13, wrap = true }
				elseif #posts > 0 then ui.column {
					gap = 12,
					p = 14,
					rounded = T.radius.lg,
					bg = C.elevated,
					border = 1,
					border_color = C.line,
					table.unpack(posts),
				}
				else ui.text { "Agents post here as they work: findings, questions, messages to each other.", color = C.text_muted, text_size = 13, wrap = true },
			if #notes > 0 then section("Notes") else nil,
			if #notes > 0
				then ui.column {
					gap = 12,
					p = 14,
					rounded = T.radius.lg,
					bg = C.elevated,
					border = 1,
					border_color = C.line,
					table.unpack(notes),
				}
				else nil,
			section("Chats  ·  " .. #project.chats),
			if #chats > 0 then ui.column { gap = 1, mx = -10, table.unpack(chats) } else ui.text { "No chats yet.", color = C.text_muted, text_size = 13 },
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
		w = 480,
		ui.div { h = 1, w_full = true, bg = C.line },
		ui.column {
			pt = 20,
			px = 24,
			pb = 24,
			gap = 8,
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
				hint = "Leave empty for ~/Kite/Projects/<name>. Agents work in this folder.",
			},
			ui.row {
				justify = "end",
				gap = 8,
				pt = 12,
				B.button { "Cancel", tone = "secondary", on_click = function()
					Projects.creating:set(false)
				end },
				B.button { "Create project", tone = "primary", on_click = create },
			},
		},
	}
end

return Projects
