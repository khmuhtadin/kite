--!strict
-- Chat history, as in Ask: thin lines at the panel's left edge, one per recent chat (the open one longer and
-- brighter); resting on one shows a card with the chat's title and the first lines the agent said, a click opens it.
--   History.rail()     the lines (absolute, over the transcript's left margin)
--   History.card(c)    the hover card for a `kite.chats` entry (also the title menu's)
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local H = require("../../host")

local C, M = T.color, T.motion
local History = {}

local MAX = 10

function History.card(c: any): any
	local ref = ui.ref()
	return ui.column {
		ref = ref,
		w = 280,
		px = 14,
		py = 11,
		gap = 5,
		rounded = T.radius.lg,
		bg = C.elevated,
		border = 1,
		border_color = C.line,
		shadow = T.shadow.raised,
		on_mount = function()
			if not M.reduced then
				anime.animate(ref, { opacity = { 0, 1 }, x = { -4, 0 }, duration = M.overlay_enter, ease = M.ease.out })
			end
		end,
		ui.text { c.title, weight = 500, text_size = T.type.label.size, truncate = true },
		if c.preview
			then ui.text { c.preview, color = C.text_muted, text_size = T.type.small.size, line_height = 18, wrap = true, lines = 3 }
			else nil,
	}
end

-- Top-level chats, newest first (subagents' chats stay in their parent's).
local recent = ui.computed(function(): { any }
	local out = {}
	for _, c in H.chats:get() do
		if (c :: any).parent == nil then
			table.insert(out, c)
			if #out == MAX then
				break
			end
		end
	end
	return out
end)

local function line(c: any): any
	local on = ui.computed(function()
		local chat = H.chat:get()
		return chat ~= nil and chat.id == c.id
	end)
	local hovered = ui.state("history_line_" .. c.id, false)
	local wide = ui.computed(function()
		return on:get() or hovered:get()
	end)
	return B.pressable {
		press_scale = 1,
		-- Narrower than the transcript's 16 px margin, so the lines never touch the text.
		w = 14,
		h = 9,
		pl = 3,
		items = "center",
		role = "button",
		label = c.title,
		tooltip = History.card(c),
		tooltip_delay = 120,
		tooltip_placement = { side = "right", align = "center", offset = 6 },
		on_hover = function(inside: boolean)
			hovered:set(inside)
		end,
		on_click = function()
			H.act("open_chat", c.id)
		end,
		ui.div {
			h = 1.5,
			rounded = 1,
			-- Longer for the open chat and under the pointer; a width never animates.
			w = function()
				return if wide:get() then 10 else 6
			end,
			bg = ui.tween(on, { from = C.line_strong, to = C.text, duration = M.fast }),
		},
	}
end

function History.rail(): any
	return ui.show(function()
		return #recent:get() > 1
	end, function()
		return ui.column {
			absolute = true,
			left = 0,
			top = 10,
			ui.each(recent, line, {
				key = function(c: any)
					return c.id
				end,
			}),
		}
	end)
end

return History
