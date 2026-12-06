--!strict
-- Settings › Performance: the memory mode (how long hidden tabs stay awake under Automatic) and sleeping tabs
-- (`kite.tab_sleep`): when idle tabs sleep and which never do.
local H = require("../host")
local K = require("./settings_kit")
local Tabs = require("./settings_tabs")

local P = {}

local MODES = {
	{ "lenient", "Lenient", "6 hours", "Tabs stay awake for hours. Fastest, uses the most memory." },
	{ "balanced", "Balanced", "20 minutes", "Tabs sleep after 20 minutes out of sight." },
	{ "aggressive", "Aggressive", "5 minutes", "Tabs sleep after 5 minutes. Uses the least memory, but tabs reload more often." },
}
local OPTIONS = {}
for _, m in MODES do
	table.insert(OPTIONS, { m[1], m[2] })
end

local function sleep(): any
	return H.tab_sleep:get()
end

local function mode(): { string }
	for _, m in MODES do
		if m[1] == sleep().mode then
			return m
		end
	end
	return MODES[2]
end

function P.page(): any
	return K.page(
		"Performance",
		"How Kite keeps memory in check.",
		K.section {
			title = "Memory",
			K.card({
				K.row {
					title = "Memory mode",
					note = function()
						return mode()[4]
					end,
					control = K.segmented {
						label = "Memory mode",
						value = function()
							return sleep().mode
						end,
						options = OPTIONS,
						on_pick = function(m: string)
							H.act("set_tab_sleep", { mode = m })
						end,
					},
				},
			}),
		},
		K.section {
			title = "Sleeping tabs",
			K.card({
				K.toggleRow {
					title = "Put idle tabs to sleep",
					note = "Tabs you haven't looked at for a while give their memory back. They stay in the sidebar and wake when you select them.",
					on = function()
						return sleep().enabled
					end,
					on_change = function(on: boolean)
						H.act("set_tab_sleep", { enabled = on })
					end,
				},
				K.row {
					title = "Sleep after",
					note = "Counted from when the tab went out of sight. Automatic follows the memory mode above.",
					disabled = function()
						return not sleep().enabled
					end,
					control = K.select {
						label = "Sleep after",
						w = 130,
						value = function()
							return sleep().minutes
						end,
						options = Tabs.SLEEP_AFTER,
						on_pick = function(m: number)
							H.act("set_tab_sleep", { minutes = m })
						end,
					},
				},
				K.row {
					title = "Sleep other tabs now",
					note = function()
						local asleep, all = 0, 0
						for _, t in H.tabs:get() do
							all += 1
							if t.sleeping then
								asleep += 1
							end
						end
						return asleep .. " of " .. all .. " tabs are asleep. Every tab you can't see goes to sleep now, except those that stay awake."
					end,
					control = K.action { label = "Sleep now", on_click = function()
						H.act("sleep_other_tabs")
					end },
				},
			}),
		},
		K.section {
			title = "Never sleep",
			K.card({
				K.row {
					title = "Always awake",
					note = "The tab on screen, and tabs playing sound or using the camera or microphone.",
				},
				K.toggleRow {
					title = "Pinned tabs",
					note = "Pinned tabs sleep like the rest unless this is on.",
					on = function()
						return sleep().keep_pinned
					end,
					on_change = function(on: boolean)
						H.act("set_tab_sleep", { keep_pinned = on })
					end,
				},
			}),
		}
	)
end

return P
