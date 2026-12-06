--!strict
-- Settings › General: the AI switch (off: no agent starts, the panel and AI entry points hide), notifications, and
-- a way into Import.
local T = require("../kit/tokens")
local Toggle = require("../kit/toggle")
local H = require("../host")
local K = require("./settings_kit")

local C = T.color
local G = {}

-- Set by settings.luau: shows another page.
G.go = function(_: string) end

function G.page(): any
	local on = ui.computed(function()
		return H.ai_enabled:get()
	end)
	return K.page(
		"General",
		"Whether Kite's AI runs at all, and what tells you about it.",
		K.label("AI"),
		ui.column {
			rounded = T.radius.lg,
			border = 1,
			border_color = C.line_subtle,
			bg = C.card,
			K.row {
				lead = K.iconTile("sparkle", C.accent_text, C.accent_wash),
				title = "Kite AI",
				note = function()
					return if on:get()
						then "Agents, automations and the MCP server are on."
						else "Off: no agent starts, automations wait, the MCP server stops and the agent panel hides."
				end,
				control = Toggle {
					label = "Kite AI",
					on = on,
					on_change = function(v: boolean)
						H.act("set_ai_enabled", v)
					end,
				},
			},
			K.row {
				lead = K.iconTile("info"),
				title = "Notifications",
				note = "While Kite is in the background: an automation finished, an approval waits, a subagent finished.",
				control = Toggle {
					label = "Notifications",
					on = H.notifications,
					on_change = function(v: boolean)
						H.act("set_notifications", v)
					end,
				},
			},
		},
		K.section {
			title = "Import",
			K.card({
				K.row {
					title = "From another browser",
					note = "Bookmarks, history, passwords, open tabs and extensions.",
					control = K.action { label = "Import…", on_click = function()
						G.go("import")
					end },
				},
			}),
		}
	)
end

return G
