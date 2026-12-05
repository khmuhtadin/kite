--!strict
-- Subagents at the top of a chat: the way up to the chat that started this one, and the tree of the ones this chat's
-- agent started (status, open, cancel).
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Orb = require("../../kit/orb")
local H = require("../../host")
local Names = require("./names")

local C, M = T.color, T.motion
local Sub = {}

local ORB: { [string]: string } = { working = "working", done = "done", error = "error", cancelled = "idle", waiting = "waiting" }
local WORD: { [string]: string } = { working = "Working", done = "Done", error = "Failed", cancelled = "Cancelled", waiting = "Needs you" }

local function chatTitle(id: number): string
	for _, c in H.chats:get() do
		if c.id == id then
			return c.title
		end
	end
	return "chat " .. id
end

local function child(c: any, depth: number, rows: { any })
	local a = H.agent(c.agent)
	table.insert(rows, B.pressable {
		press_scale = 1,
		h = 40,
		pl = 10 + depth * 18,
		pr = 6,
		gap = 9,
		rounded = T.radius.md,
		hover = { bg = C.raised },
		role = "button",
		label = c.title,
		on_click = function()
			H.act("open_chat", c.id)
		end,
		if depth > 0 then ui.div { color = C.text_faint, ml = -12, Icons.icon("chevron_right", 11) } else nil,
		Orb { status = ORB[c.status] or "idle", size = 14 },
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 1,
			ui.text { c.title, truncate = true, text_size = T.type.label.size, weight = 500 },
			ui.text {
				function()
					-- The step changes without a rebuild.
					local cur = c
					local chat = H.chat:get() :: any
					local function find(list: { any })
						for _, k in list do
							if k.id == c.id then
								cur = k
							end
							find(k.children or {})
						end
					end
					find(if chat then chat.children or {} else {})
					local step = if cur.status == "working" and cur.step then cur.step else WORD[cur.status] or cur.status
					return (if a then Names.name(a) else c.agent) .. "  ·  " .. step
				end,
				truncate = true,
				text_size = 11.5,
				color = if c.status == "error" then C.danger_text elseif c.status == "working" then C.accent_text else C.text_muted,
			},
		},
		if c.status == "working"
			then B.icon { icon = "square", size = 11, tooltip = "Cancel this subagent", on_click = function()
				H.act("cancel_subagent", { chat = c.id })
			end }
			else nil,
		ui.div { color = C.text_faint, Icons.icon("chevron_right", 13) },
	})
	for _, g in c.children or {} do
		child(g, depth + 1, rows)
	end
end

local function count(list: { any }, status: string): number
	local n = 0
	for _, c in list do
		if c.status == status then
			n += 1
		end
		n += count(c.children or {}, status)
	end
	return n
end

local function tree(): any
	local open = ui.state("subagents_open", true)
	local chevron = ui.ref()
	ui.effect(function()
		local o = open:get()
		if chevron:get() then
			anime.animate(chevron, { rotate = if o then 90 else 0, duration = M.base, ease = M.ease.out })
		end
	end)
	return ui.column {
		mx = 12,
		mb = 6,
		p = 4,
		rounded = T.radius.lg,
		bg = C.card,
		border = 1,
		border_color = C.line_subtle,
		B.pressable {
			press_scale = 1,
			h = 32,
			px = 8,
			gap = 8,
			rounded = T.radius.md,
			hover = { bg = C.raised },
			role = "button",
			label = "Subagents",
			on_click = function()
				open:set(not open:peek())
			end,
			ui.div { color = C.accent_text, Icons.icon("branch", 14) },
			ui.text {
				function()
					local chat = H.chat:peek()
					local kids = if chat then (chat :: any).children or {} else {}
					local working = count(kids, "working")
					return "Subagents" .. (if working > 0 then "  ·  " .. working .. " working" else "")
				end,
				grow = 1,
				text_size = T.type.small.size,
				weight = 600,
				color = C.text_secondary,
			},
			ui.div { ref = chevron, color = C.text_faint, Icons.icon("chevron_right", 13) },
		},
		ui.show(open, function()
			local chat = H.chat:peek()
			local rows = {}
			for _, c in if chat then (chat :: any).children or {} else {} do
				child(c, 0, rows)
			end
			return ui.column { gap = 1, table.unpack(rows) }
		end),
	}
end

-- What the tree shows (ids and statuses), so it rebuilds when one changes.
local function signature(list: { any }): string
	local out = ""
	for _, c in list do
		out ..= c.id .. c.status .. "(" .. signature(c.children or {}) .. ")"
	end
	return out
end

-- A subagent's chat: the way back up to its parent.
local function parentBar(parent: number): any
	return B.pressable {
		press_scale = 1,
		mx = 12,
		mb = 6,
		h = 32,
		px = 10,
		gap = 8,
		rounded = T.radius.md,
		bg = C.card,
		border = 1,
		border_color = C.line_subtle,
		hover = { bg = C.raised },
		color = C.text_secondary,
		role = "button",
		label = "Open the parent chat",
		on_click = function()
			H.act("open_chat", parent)
		end,
		Icons.icon("branch", 14),
		ui.text { "Subagent of", text_size = T.type.small.size, color = C.text_muted, shrink = 0 },
		ui.text { chatTitle(parent), text_size = T.type.small.size, weight = 500, truncate = true, grow = 1 },
		Icons.icon("arrow_up", 13),
	}
end

function Sub.view(): any
	return ui.switch(function()
		local chat = H.chat:get() :: any
		if chat and chat.parent then
			return "parent:" .. chat.parent
		elseif chat and chat.children and #chat.children > 0 then
			return "tree:" .. signature(chat.children)
		end
		return "none"
	end, {
		none = function()
			return ui.div {}
		end,
	}, function()
		local chat = H.chat:peek() :: any
		return if chat.parent then parentBar(chat.parent) else tree()
	end)
end

return Sub
