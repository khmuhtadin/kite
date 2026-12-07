--!strict
-- The subagents' tray, a card over the composer: "3 subagents  2 working · 33s" (a click brings the run's
-- subagents step, agent/run, into view), then each subagent with its provider's logo, its status square and the step
-- it is on (a click opens its chat).
--   Strip.view()  over the composer
--   Strip.top()   above the transcript: only a subagent's way back to its parent
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Logos = require("../../kit/logos")
local H = require("../../host")
local Sub = require("../subagents")
local Tree = require("./subagents")

local C = T.color
local Strip = {}

local function has(): boolean
	local chat = H.chat:get() :: any
	return chat ~= nil and chat.children ~= nil and #chat.children > 0
end

local function jump()
	Sub.jump:set(Sub.jump:peek() + 1)
	-- Once the run and its step have opened.
	ui.after(80, function()
		local el = Sub.anchor and Sub.anchor:get()
		if el then
			el:scroll_into_view({ block = "center" })
		end
	end)
end

-- The tray's head: "2 subagents  1 working · 33s"; a click brings their step into view.
local function head(): any
	return B.pressable {
		press_scale = 1,
		h = 16,
		gap = 8,
		min_w = 0,
		role = "button",
		label = "Show the subagents",
		on_click = jump,
		ui.div { shrink = 0, color = C.accent, Icons.icon("branch", 12) },
		ui.text {
			function()
				local n = #Sub.flat()
				return if n == 1 then "1 subagent" else n .. " subagents"
			end,
			shrink = 0,
			text_size = 13,
			weight = T.type.label.weight,
			color = C.text,
		},
		ui.text {
			function()
				local total = Sub.total()
				return Sub.summary(true) .. (if total == "" then "" else " · " .. total)
			end,
			shrink = 1,
			min_w = 0,
			truncate = true,
			tabular = true,
			text_size = 13,
			color = C.text_muted,
		},
	}
end

-- One subagent: its provider's logo, title, status square and the step it is on (or how it ended). A click opens
-- its chat.
local function row(id: number): any
	local function it(): any
		for _, item in Sub.flat() do
			if item.c.id == id then
				return item.c
			end
		end
		return nil
	end
	return B.pressable {
		press_scale = 1,
		h = 32,
		px = 10,
		gap = 10,
		min_w = 0,
		rounded = T.radius.md,
		bg = C.selected,
		hover = { bg = C.line_strong },
		role = "button",
		label = function()
			local c = it()
			return if c then "Open " .. c.title else ""
		end,
		on_click = function()
			H.act("open_chat", id)
		end,
		Logos.mark(it().agent, 14),
		ui.text {
			function()
				local c = it()
				return if c then c.title else ""
			end,
			shrink = 1,
			min_w = 0,
			truncate = true,
			text_size = 13,
			weight = T.type.label.weight,
			color = C.text,
		},
		ui.div {
			w = 8,
			h = 8,
			shrink = 0,
			bg = function()
				local c = it()
				local st = if c then c.status else "done"
				return if st == "working" then C.working elseif st == "waiting" then C.waiting elseif st == "done" then C.done else C.error
			end,
		},
		ui.text {
			function()
				local c = it()
				if not c then
					return ""
				end
				return if c.status == "waiting" then "Needs you"
					elseif c.status == "working" then (if c.step then Sub.step(c.step) else "Starting")
					elseif c.status == "done" then "Finished"
					elseif c.status == "cancelled" then "Cancelled"
					else "Failed"
			end,
			shrink = 2,
			min_w = 0,
			truncate = true,
			text_size = 12,
			color = C.text_muted,
		},
	}
end

-- The subagents' ids (tracked): changes only as they come and go.
local ids = ui.computed(function(): { number }
	local list = {}
	for _, item in Sub.flat() do
		table.insert(list, item.c.id)
	end
	return list
end)

function Strip.view(): any
	return ui.show(has, function()
		return ui.column {
			mx = 8,
			mb = 12,
			px = 14,
			py = 12,
			gap = 8,
			rounded = T.radius.xl,
			bg = C.elevated,
			border = 1,
			border_color = C.accent_line,
			-- One accent glow per view: a pending approval or a question has it instead.
			shadow = function()
				local chat = H.chat:get() :: any
				return if chat and (chat.pending or chat.question) then T.shadow.raised else T.shadow.glow
			end,
			Sub.ticker(),
			head(),
			ui.each(ids, row, {
				key = function(id: number)
					return id
				end,
				gap = 8,
			}),
		}
	end)
end

-- Above the transcript: a subagent's chat shows the way up to its parent.
function Strip.top(): any
	return ui.show(function()
		local chat = H.chat:get() :: any
		return chat ~= nil and chat.parent ~= nil
	end, Tree.view)
end

return Strip
