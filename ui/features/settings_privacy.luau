--!strict
-- Settings › Privacy: tracking (the ad blocker, Global Privacy Control), the sites the blocker skips, the answers
-- sites got for the camera, location and the rest, and clearing browsing data.
local B = require("../kit/button")
local H = require("../host")
local K = require("./settings_kit")

local P = {}

local KINDS: { [string]: string } = {
	camera = "Camera",
	microphone = "Microphone",
	screen = "Screen",
	location = "Location",
	notifications = "Notifications",
	clipboard = "Clipboard",
}

local function pref(key: string): () -> boolean
	return function()
		return (H.privacy:get() :: any)[key] == true
	end
end

local function setPref(key: string): (boolean) -> ()
	return function(v: boolean)
		H.act("set_privacy", { [key] = v })
	end
end

-- The saved answers, one entry per site: { site, kinds = "Camera allowed · Location blocked" }.
local sites = ui.computed(function(): { { site: string, kinds: string } }
	local order: { string } = {}
	local by: { [string]: { string } } = {}
	for _, p in H.site_permissions:get() do
		if not by[p.site] then
			by[p.site] = {}
			table.insert(order, p.site)
		end
		table.insert(by[p.site], (KINDS[p.kind] or p.kind) .. (if p.allow then " allowed" else " blocked"))
	end
	table.sort(order)
	local list = {}
	for _, s in order do
		table.insert(list, { site = s, kinds = table.concat(by[s], " · ") })
	end
	return list
end)

local adblockOff = ui.computed(function(): { string }
	return H.adblock:get().off
end)

-- The kind waiting for its Clear to be confirmed ("history" | "cookies" | "cache"), or "".
local confirming = ui.state("privacy_clear_confirm", "")

local CLEAR: { [string]: { title: string, warn: string } } = {
	history = { title = "History", warn = "Every visit in every profile is deleted, and the address bar stops suggesting them." },
	cookies = { title = "Cookies and site data", warn = "You are signed out of every site, in every profile." },
	cache = { title = "Cache", warn = "Pages load slower the next time you open them." },
}

local function clearRow(kind: string, note: string): any
	return K.row {
		title = CLEAR[kind].title,
		note = note,
		control = K.action { label = "Clear…", on_click = function()
			confirming:set(kind)
		end },
	}
end

function P.page(): any
	return K.page(
		"Privacy",
		"Blocking, site permissions and your data.",
		K.section {
			title = "Tracking",
			K.card({
				K.toggleRow {
					title = "Block ads and trackers",
					note = function()
						local n = H.adblock:get().rules
						local rules = if n > 0 then " (" .. n .. " rules)" else ""
						return "Blocks ads and trackers with EasyList and EasyPrivacy" .. rules .. ". Turn it off for one site from its site menu."
					end,
					on = pref("block_ads"),
					on_change = setPref("block_ads"),
				},
				K.toggleRow {
					title = "Global Privacy Control",
					note = "Asks websites not to sell or share your personal information. Reload open pages after changing this.",
					on = pref("gpc"),
					on_change = setPref("gpc"),
				},
			}),
		},
		ui.show(function()
			return #adblockOff:get() > 0
		end, function()
			return K.section {
				title = "Not blocked on",
				K.listCard(adblockOff, function(site: string)
					return K.row {
						title = site,
						control = B.button { "Block again", tone = "ghost", size = "sm", on_click = function()
							H.act("toggle_adblock", site)
						end },
					}
				end, function(site: string)
					return site
				end),
			}
		end),
		K.section {
			title = "Site permissions",
			ui.show(function()
				return #sites:get() > 0
			end, function()
				return K.listCard(sites, function(s: any)
					return K.row {
						title = s.site,
						note = s.kinds,
						control = B.button { "Reset", tone = "ghost", size = "sm", on_click = function()
							H.act("reset_site_permission", { site = s.site })
						end },
					}
				end, function(s: any)
					return s.site
				end)
			end, function()
				return K.emptyNote(
					"No site has asked yet",
					"When a site asks for the camera, microphone, location or notifications, your answer is kept here."
				)
			end),
		},
		K.section {
			title = "Clear browsing data",
			K.card({
				clearRow("history", "Pages you visited, in every profile."),
				clearRow("cookies", "Sign-ins and what sites keep on this Mac."),
				clearRow("cache", "Copies of pages and images kept to load them faster."),
			}),
			ui.show(function()
				return confirming:get() ~= ""
			end, function()
				local kind = confirming:get()
				local what = string.lower(CLEAR[kind].title)
				return ui.column {
					gap = 10,
					K.callout("Clear " .. what .. "? " .. CLEAR[kind].warn, "warning"),
					ui.row {
						gap = 8,
						justify = "end",
						B.button { "Cancel", size = "sm", on_click = function()
							confirming:set("")
						end },
						B.button { "Clear " .. what, tone = "danger", size = "sm", on_click = function()
							confirming:set("")
							H.act("clear_browsing_data", { [kind] = true })
						end },
					},
				}
			end),
		}
	)
end

return P
