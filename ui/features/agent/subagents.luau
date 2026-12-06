--!strict
-- Subagents at the top of a chat: the way up to the chat that started this one, or the group of the ones this chat's
-- agent started (the same as the full-screen pane's: features/subagents).
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local H = require("../../host")
local Rows = require("../subagents")

local C = T.color
local Sub = {}

local function chatTitle(id: number): string
	for _, c in H.chats:get() do
		if c.id == id then
			return c.title
		end
	end
	return "chat " .. id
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
			return "tree:" .. Rows.signature()
		end
		return "none"
	end, {
		none = function()
			return ui.div {}
		end,
	}, function()
		local chat = H.chat:peek() :: any
		return if chat.parent then parentBar(chat.parent) else ui.div { mx = 12, mb = 6, Rows.group() }
	end)
end

return Sub
