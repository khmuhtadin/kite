--!strict
-- The sidebar's working pill, over its foot while agents run (`kite.running`): its status square, "1 working" (or
-- "1 needs you" while one waits for an answer) and how many agents; a click lists them (each opens its chat).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Popover = require("../kit/popover")
local H = require("../host")
local Tabtools = require("./tabtools")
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
		return ui.column { px = Tabtools.PAD, shrink = 0, Popover {
			open = Working.open,
			label = "Running chats",
			w = 300,
			placement = { side = "top", align = "start", offset = 6 },
			anchor = B.pressable {
				press_scale = 1,
				w_full = true,
				h = 40,
				px = 12,
				gap = 10,
				items = "center",
				rounded = T.radius.md,
				bg = C.elevated,
				border = 1,
				border_color = C.line,
				hover = { bg = C.selected },
				role = "button",
				label = "Running chats",
				on_click = function()
					Working.open:set(not Working.open:peek())
				end,
				Tabtools.mark(function()
					local _, _, waiting = counts()
					return if waiting > 0 then C.waiting else C.working
				end),
				ui.text {
					function()
						local chats, _, waiting = counts()
						return if waiting > 0 then waiting .. " needs you" else chats .. " working"
					end,
					shrink = 0,
					text_size = T.type.note.size,
					weight = T.type.label.weight,
				},
				-- The agents' count takes the room that is left, and gives way when there is none.
				ui.row {
					grow = 1,
					min_w = 0,
					justify = "end",
					ui.text {
						function()
							local _, agents = counts()
							return if agents == 1 then "1 agent" else agents .. " agents"
						end,
						min_w = 0,
						truncate = true,
						tabular = true,
						text_size = T.type.small.size,
						color = C.text_muted,
					},
				},
				ui.div { shrink = 0, color = C.text_muted, Icons.icon("chevron_up", 12) },
			},
			ui.column {
				gap = 1,
				Tabtools.caps("RUNNING", { px = 8, pt = 6, pb = 4 }),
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
