--!strict
-- A subagent's chat, at its top: the way up to the chat that started it.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local H = require("../../host")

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
		return if chat and chat.parent then "parent:" .. chat.parent else "none"
	end, {
		none = function()
			return ui.div {}
		end,
	}, function()
		local chat = H.chat:peek() :: any
		return parentBar(chat.parent)
	end)
end

return Sub
