--!strict
-- The subagents, folded into one line at the top of the composer: "3 subagents · <the one at work> · <its step>  ▴";
-- open, their group (features/subagents) above it.
--   Strip.view()  in the composer
--   Strip.top()   above the transcript: only a subagent's way back to its parent (the group lives in the strip)
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Logos = require("../../kit/logos")
local H = require("../../host")
local Sub = require("../subagents")
local Tree = require("./subagents")

local C, M = T.color, T.motion
local Strip = {}

Strip.open = ui.state("subagent_strip_open", false)

local function has(): boolean
	local chat = H.chat:get() :: any
	return chat ~= nil and chat.children ~= nil and #chat.children > 0
end

-- The subagent the line names: the first at work, else the first.
local function lead(): any?
	local items = Sub.flat()
	for _, it in items do
		if it.c.status == "working" or it.c.status == "waiting" then
			return it.c
		end
	end
	return if items[1] then items[1].c else nil
end

local function line(): any
	local ref = ui.ref()
	ui.effect(function()
		local o = Strip.open:get()
		if ref:get() then
			anime.animate(ref, { rotate = if o then 180 else 0, duration = M.base, ease = M.ease.out })
		end
	end)
	return B.pressable {
		press_scale = 1,
		h = 28,
		px = 6,
		mx = -6,
		gap = 8,
		min_w = 0,
		rounded = T.radius.sm,
		hover = { bg = C.raised },
		role = "button",
		label = "Subagents",
		expanded = Strip.open,
		on_click = function()
			Strip.open:set(not Strip.open:peek())
		end,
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
		ui.switch(function()
			local c = lead()
			return if c then c.agent else ""
		end, {}, function()
			local c = lead()
			return if c then ui.div { shrink = 0, Logos.mark(c.agent, 12) } else ui.div {}
		end),
		ui.text {
			function()
				local c = lead()
				return if c then c.title else ""
			end,
			shrink = 2,
			min_w = 30,
			truncate = true,
			text_size = T.type.small.size,
			color = C.text_secondary,
		},
		ui.text {
			function()
				local c = lead()
				if c and (c.status == "working" or c.status == "waiting") then
					return if c.step then Sub.step(c.step) else ""
				end
				return Sub.summary()
			end,
			shrink = 1,
			min_w = 0,
			truncate = true,
			text_size = T.type.small.size,
			color = C.text_faint,
		},
		ui.div { grow = 1 },
		ui.div { ref = ref, shrink = 0, color = C.text_faint, Icons.icon("chevron_down", 13) },
	}
end

function Strip.view(): any
	return ui.show(has, function()
		return ui.column {
			mx = -8,
			px = 8,
			pb = 6,
			gap = 6,
			border_sides = { 0, 0, 1, 0 },
			border_color = C.line_subtle,
			ui.show(Strip.open, function()
				local ref = ui.ref()
				return ui.scroll {
					ref = ref,
					max_h = 300,
					on_mount = function()
						if not M.reduced then
							anime.animate(ref, { opacity = { 0, 1 }, y = { 6, 0 }, duration = M.medium, ease = M.ease.enter })
						end
					end,
					ui.switch(Sub.signature, {}, function()
						return Sub.group()
					end),
				}
			end),
			line(),
		}
	end)
end

-- Above the transcript: a subagent's chat shows the way up to its parent; the group itself is in the strip.
function Strip.top(): any
	return ui.show(function()
		local chat = H.chat:get() :: any
		return chat ~= nil and chat.parent ~= nil
	end, Tree.view)
end

return Strip
