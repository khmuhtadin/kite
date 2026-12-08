--!strict
-- A subagent's chat, at its top: the way up to the chat that started it (with that chat's provider logo).
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Logos = require("../../kit/logos")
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

local function chatAgent(id: number): string?
	for _, c in H.chats:get() do
		if c.id == id then
			return c.agent
		end
	end
	return nil
end

-- A subagent's chat: the way back up to its parent.
local function parentBar(parent: number): any
	return B.pressable {
		press_scale = 1,
		mx = 8,
		mb = 8,
		h = 38,
		px = 12,
		gap = 8,
		rounded = T.radius.md,
		bg = C.elevated,
		border = 1,
		border_color = C.line,
		hover = { bg = C.selected },
		color = C.text_muted,
		role = "button",
		label = "Open the parent chat",
		on_click = function()
			H.act("open_chat", parent)
		end,
		Icons.icon("branch", 14),
		ui.text { "Subagent of", text_size = 13, color = C.text_muted, shrink = 0 },
		Logos.mark(chatAgent(parent), 14),
		ui.text { chatTitle(parent), text_size = 13, weight = T.type.label.weight, color = C.text, truncate = true, grow = 1 },
		Icons.icon("arrow_up", 12),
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
