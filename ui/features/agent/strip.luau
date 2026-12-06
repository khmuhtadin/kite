--!strict
-- The subagents, as one slim line at the top of the composer: "3 subagents · 2 working · 33s  ↑". A click
-- brings the run's subagents step (their list, agent/run) into view; the list itself lives only there.
--   Strip.view()  in the composer
--   Strip.top()   above the transcript: only a subagent's way back to its parent
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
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

local function line(): any
	Sub.tick()
	return B.pressable {
		press_scale = 1,
		h = 26,
		px = 6,
		mx = -6,
		gap = 8,
		min_w = 0,
		rounded = T.radius.sm,
		color = C.text_faint,
		hover = { bg = C.raised, color = C.text_secondary },
		role = "button",
		label = "Show the subagents",
		on_click = jump,
		ui.div { shrink = 0, color = C.accent_text, Icons.icon("branch", 13) },
		ui.text {
			function()
				local n = #Sub.flat()
				return if n == 1 then "1 subagent" else n .. " subagents"
			end,
			shrink = 0,
			text_size = T.type.small.size,
			weight = 600,
			color = C.text,
		},
		ui.text {
			function()
				return "· " .. Sub.summary(true)
			end,
			shrink = 1,
			min_w = 0,
			truncate = true,
			text_size = T.type.small.size,
			color = C.text_muted,
		},
		ui.text {
			function()
				return "· " .. Sub.total()
			end,
			shrink = 0,
			tabular = true,
			text_size = T.type.small.size,
			color = C.text_muted,
		},
		ui.div { grow = 1 },
		ui.div { shrink = 0, Icons.icon("arrow_up", 12) },
	}
end

function Strip.view(): any
	return ui.show(has, function()
		return ui.column {
			mx = -8,
			px = 8,
			pb = 6,
			border_sides = { 0, 0, 1, 0 },
			border_color = C.line_subtle,
			line(),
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
