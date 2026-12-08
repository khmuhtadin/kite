--!strict
-- A chat started from outside Kite (`kite.chat.origin`: the `kite` CLI, or an agent's `run_task`): one line above
-- its messages saying who started it, and whether it runs with Full Access.
local T = require("../../kit/tokens")
local Icons = require("../../kit/icons")
local H = require("../../host")

local C = T.color
local Origin = {}

function Origin.view(): any
	return ui.show(function()
		local chat = H.chat:get()
		return chat ~= nil and chat.origin ~= nil
	end, function()
		return ui.row {
			shrink = 0,
			mx = 8,
			mb = 8,
			h = 38,
			px = 12,
			gap = 10,
			items = "center",
			rounded = T.radius.md,
			bg = C.elevated,
			border = 1,
			border_color = C.line,
			ui.div { shrink = 0, color = C.text_muted, Icons.icon("terminal", 14) },
			ui.text {
				function()
					local chat = H.chat:get()
					return "Started via " .. (if chat and chat.origin then chat.origin else "")
				end,
				grow = 1,
				truncate = true,
				text_size = T.type.body.size,
				color = C.text,
			},
			ui.show(function()
				local chat = H.chat:get()
				return chat ~= nil and chat.full_access == true
			end, function()
				return ui.text { "Full Access", shrink = 0, text_size = 12, weight = T.type.label.weight, color = C.danger }
			end),
		}
	end)
end

return Origin
