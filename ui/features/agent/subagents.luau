--!strict
-- Subagents at the top of a chat: the way up to the chat that started this one, and the tree of the ones this chat's
-- agent started (one row each, the same as the full-screen pane's: features/subagents).
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local H = require("../../host")
local Rows = require("../subagents")

local C, M = T.color, T.motion
local Sub = {}

local function chatTitle(id: number): string
	for _, c in H.chats:get() do
		if c.id == id then
			return c.title
		end
	end
	return "chat " .. id
end

local function child(c: any, depth: number, rows: { any })
	table.insert(rows, Rows.row(c, depth))
	for _, g in c.children or {} do
		child(g, depth + 1, rows)
	end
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
				Rows.heading,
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
