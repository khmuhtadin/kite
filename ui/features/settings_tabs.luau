--!strict
-- Settings › Organization › Tabs: tidy and duplicates, sleeping tabs (`kite.tab_sleep`), and the archive
-- (`kite.archive_hours`, `kite.archive`).
local H = require("../host")
local K = require("./settings_kit")

local P = {}

-- Sleep after, in minutes: 0 follows the memory mode (Performance).
P.SLEEP_AFTER = {
	{ 0, "Automatic" },
	{ 15, "15 minutes" },
	{ 30, "30 minutes" },
	{ 60, "1 hour" },
	{ 120, "2 hours" },
	{ 360, "6 hours" },
}
local ARCHIVE_AFTER = { { 6, "6 hours" }, { 12, "12 hours" }, { 24, "24 hours" }, { 168, "7 days" }, { 720, "30 days" } }

local function sleep(): any
	return H.tab_sleep:get()
end

local function setSleep(change: { [string]: any })
	H.act("set_tab_sleep", change)
end

local function plural(n: number, word: string): string
	return n .. " " .. word .. (if n == 1 then "" else "s")
end

function P.page(): any
	return K.page(
		"Tabs",
		"How tabs are grouped, put to sleep and archived.",
		K.section {
			title = "Tidy",
			K.card({
				K.row {
					title = "Tidy tabs",
					note = "Your default agent groups this space's loose tabs by topic. Only titles and links are sent.",
					disabled = function()
						return H.tidying:get()
					end,
					control = K.action {
						label = "Tidy now",
						on_click = function()
							if not H.tidying:peek() then
								H.act("tidy_tabs")
							end
						end,
					},
				},
				K.row {
					title = "Close duplicates",
					note = "Closes this space's tabs open on the same page twice, keeping the copy you used last.",
					control = K.action { label = "Close", on_click = function()
						H.act("close_duplicate_tabs")
					end },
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
						setSleep({ enabled = on })
					end,
				},
				K.row {
					title = "Sleep after",
					note = "Counted from when the tab went out of sight. Automatic follows the memory mode in Performance.",
					disabled = function()
						return not sleep().enabled
					end,
					control = K.select {
						label = "Sleep after",
						w = 130,
						value = function()
							return sleep().minutes
						end,
						options = P.SLEEP_AFTER,
						on_pick = function(m: number)
							setSleep({ minutes = m })
						end,
					},
				},
				K.row {
					title = "Sleep other tabs now",
					note = "Every tab you can't see goes to sleep now, except those that stay awake.",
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
						setSleep({ keep_pinned = on })
					end,
				},
			}),
		},
		K.section {
			title = "Archive",
			K.card({
				K.toggleRow {
					title = "Archive idle tabs",
					note = "Unpinned tabs you haven't looked at for a while close and move to the archive.",
					on = function()
						return H.archive_hours:get() > 0
					end,
					on_change = function(on: boolean)
						H.act("set_archive_hours", if on then 12 else 0)
					end,
				},
				K.row {
					title = "Archive after",
					note = "Counted from the last time you looked at the tab.",
					disabled = function()
						return H.archive_hours:get() == 0
					end,
					control = K.select {
						label = "Archive after",
						w = 130,
						value = function()
							return H.archive_hours:get()
						end,
						options = ARCHIVE_AFTER,
						on_pick = function(hours: number)
							H.act("set_archive_hours", hours)
						end,
					},
				},
				K.row {
					title = "Archived tabs",
					note = function()
						local n = #H.archive:get()
						return if n == 0
							then "None yet."
							else plural(n, "tab") .. ". Reopen them from the space menu at the foot of the sidebar."
					end,
					disabled = function()
						return #H.archive:get() == 0
					end,
					control = K.action { label = "Clear", on_click = function()
						H.act("clear_archive")
					end },
				},
			}),
		}
	)
end

return P
