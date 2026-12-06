--!strict
-- The sidebar's working pill, over its foot while agents run (`kite.running`): "1 working · 2 agents", or "1 needs
-- you" in gold while one waits for an answer; a click lists them (each opens its chat).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Orb = require("../kit/orb")
local Popover = require("../kit/popover")
local H = require("../host")
local Running = require("./agent/running")

local C = T.color
local Working = {}

Working.open = ui.state("working_pill_open", false)

local function parent(id: number): number?
	for _, c in H.chats:get() do
		if c.id == id then
			return (c :: any).parent
		end
	end
	return nil
end

-- (chats at work, agents at work in all, how many wait for the user)
local function counts(): (number, number, number)
	local chats, waiting = 0, 0
	local list = H.running:get()
	for _, r in list do
		if parent(r.chat) == nil then
			chats += 1
		end
		if r.pending_approval or r.status == "waiting" then
			waiting += 1
		end
	end
	return chats, #list, waiting
end

function Working.view(): any
	return ui.show(function()
		return #H.running:get() > 0
	end, function()
		return ui.column { px = 10, mb = 4, Popover {
			open = Working.open,
			label = "Running chats",
			w = 300,
			placement = { side = "top", align = "start", offset = 6 },
			anchor = B.pressable {
				press_scale = 1,
				w_full = true,
				h = 34,
				pl = 9,
				pr = 10,
				gap = 8,
				items = "center",
				rounded = T.radius.lg,
				bg = C.card,
				border = 1,
				border_color = C.line_subtle,
				hover = { bg = C.raised },
				role = "button",
				label = "Running chats",
				on_click = function()
					Working.open:set(not Working.open:peek())
				end,
				Orb { status = function()
					local _, _, waiting = counts()
					return if waiting > 0 then "waiting" else "working"
				end, size = 15 },
				ui.text {
					function()
						local chats, _, waiting = counts()
						return if waiting > 0 then waiting .. " needs you" else chats .. " working"
					end,
					shrink = 0,
					text_size = T.type.small.size + 0.5,
					weight = 500,
					color = function()
						local _, _, waiting = counts()
						return if waiting > 0 then C.waiting else C.text
					end,
				},
				ui.div { grow = 1 },
				ui.text {
					function()
						local _, agents = counts()
						return if agents == 1 then "1 agent" else agents .. " agents"
					end,
					shrink = 1,
					min_w = 0,
					truncate = true,
					tabular = true,
					text_size = T.type.small.size,
					color = C.text_faint,
				},
				ui.div { shrink = 0, color = C.text_faint, Icons.icon("chevron_down", 12), rotate = 180 },
			},
			ui.column {
				gap = 1,
				ui.text { "RUNNING", px = 8, pt = 6, pb = 4, color = C.text_muted, text_size = T.type.caps.size, weight = T.type.caps.weight },
				ui.switch(function()
					local key = ""
					for _, r in H.running:get() do
						key ..= r.chat .. r.status .. tostring(r.pending_approval) .. ";"
					end
					return key
				end, {}, function()
					return ui.column { gap = 1, table.unpack(Running.rows(H.running:peek())) }
				end),
			},
		} }
	end)
end

return Working
