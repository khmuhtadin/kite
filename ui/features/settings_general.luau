--!strict
-- Settings › General, in Ask's order: the AI switch and notifications, what a new tab opens in, tabs (after closing
-- one, on startup), downloads (the folder, asking where to save), quitting, and a way into Import.
local H = require("../host")
local K = require("./settings_kit")
local Newtab = require("./newtab")

local G = {}

-- Set by settings.luau: shows another page.
G.go = function(_: string) end

local function pref(key: string): () -> any
	return function()
		return (H.browser:get() :: any)[key]
	end
end

local function setPref(key: string): (any) -> ()
	return function(v: any)
		H.act("set_browser_prefs", { [key] = v })
	end
end

-- The downloads folder as a path from ~, or "Downloads folder" when it's the default.
local function folder(): string
	local dir = H.browser:get().download_dir
	if dir == "" then
		return "Downloads folder"
	end
	local home = string.match(dir, "^(/Users/[^/]+)")
	return if home then "~" .. string.sub(dir, #home + 1) else dir
end

function G.page(): any
	return K.page(
		"General",
		nil,
		K.section {
			title = "AI",
			K.card({
				K.toggleRow {
					title = "Kite AI",
					note = function()
						return if H.ai_enabled:get()
							then "Agents, automations and the MCP server are on."
							else "Off: no agent starts, automations wait, the MCP server stops and the agent panel hides."
					end,
					on = H.ai_enabled,
					on_change = function(v: boolean)
						H.act("set_ai_enabled", v)
					end,
				},
				K.toggleRow {
					title = "Notifications",
					note = "While Kite is in the background: an automation finished, an approval waits, a subagent finished.",
					on = H.notifications,
					on_change = function(v: boolean)
						H.act("set_notifications", v)
					end,
				},
			}),
		},
		K.section {
			title = "Search",
			K.card({
				K.row {
					title = "New tab opens in",
					note = function()
						return if H.ai_enabled:get()
							then "Search the web, or ask an agent. Tab switches it on the new tab."
							else "Needs Kite AI for Agent. New tabs open in Search."
					end,
					control = K.segmented {
						label = "New tab opens in",
						value = function()
							return if H.ai_enabled:get() then Newtab.mode:get() else "search"
						end,
						options = { { "search", "Search" }, { "agent", "Agent" } },
						on_pick = function(v: any)
							Newtab.mode:set(v)
						end,
					},
				},
			}),
		},
		K.section {
			title = "Tabs",
			K.card({
				K.row {
					title = "After closing a tab",
					note = "Show the tab below it, or the last tab you used.",
					control = K.select {
						label = "After closing a tab",
						value = pref("after_close"),
						options = { { "next", "Next tab" }, { "recent", "Last used tab" } },
						on_pick = setPref("after_close"),
					},
				},
				K.row {
					title = "On startup",
					note = "Pinned tabs and folders stay either way.",
					control = K.select {
						label = "On startup",
						value = pref("startup"),
						options = { { "restore", "Continue where you left off" }, { "newtab", "Open a new tab" } },
						on_pick = setPref("startup"),
					},
				},
			}),
		},
		K.section {
			title = "Downloads",
			K.card({
				K.row {
					title = "Location",
					note = folder,
					controls = {
						K.action { label = "Change…", on_click = function()
							H.act("choose_download_folder")
						end },
						K.action { label = "Show in folder", icon = "folder", on_click = function()
							H.act("open_downloads_folder")
						end },
					},
				},
				K.toggleRow {
					title = "Ask where to save each file",
					note = "Choose a folder and name for every download instead of saving it straight away.",
					on = function()
						return H.browser:get().download_ask == true
					end,
					on_change = setPref("download_ask"),
				},
			}),
		},
		K.section {
			title = "Quitting",
			K.card({
				K.toggleRow {
					title = "Confirm before quitting",
					note = "Asks before Kite quits, from ⌘Q, the close button or the menu.",
					on = function()
						return H.browser:get().confirm_quit == true
					end,
					on_change = setPref("confirm_quit"),
				},
			}),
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
