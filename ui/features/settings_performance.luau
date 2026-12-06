--!strict
-- Settings › Performance: the memory mode (how long hidden tabs stay awake under Automatic) and sleeping tabs
-- (`kite.tab_sleep`; their own settings are on Organization › Tabs).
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

-- When idle tabs sleep now: Never, the mode's time under Automatic, or the chosen time.
local function sleepAfter(): string
	local s = sleep()
	if not s.enabled then
		return "Never"
	end
	if s.minutes == 0 then
		return mode()[3]
	end
	for _, o in Tabs.SLEEP_AFTER do
		if o[1] == s.minutes then
			return o[2]
		end
	end
	return s.minutes .. " minutes"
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
				K.row {
					title = "Idle tabs sleep after",
					note = "Sleeping tabs give their memory back and wake when you select them.",
					chevron = true,
					control = K.hint(sleepAfter),
					on_click = function()
						ui.state("settings_page", "general"):set("tabs")
					end,
				},
				K.toggleRow {
					title = "Keep pinned tabs awake",
					note = "Pinned tabs never sleep, however long they've been hidden. Off, they sleep like the rest.",
					on = function()
						return sleep().keep_pinned
					end,
					on_change = function(on: boolean)
						H.act("set_tab_sleep", { keep_pinned = on })
					end,
				},
				K.row {
					title = "Sleeping now",
					note = function()
						local asleep, all = 0, 0
						for _, t in H.tabs:get() do
							all += 1
							if t.sleeping then
								asleep += 1
							end
						end
						return asleep .. " of " .. all .. " tabs are asleep."
					end,
					control = K.action { label = "Sleep now", on_click = function()
						H.act("sleep_other_tabs")
					end },
				},
			}),
		}
	)
end

return P
