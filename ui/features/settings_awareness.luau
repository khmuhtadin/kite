--!strict
-- Settings › Memory › Awareness: context awareness (`kite.awareness`), off by default. The switch and its status
-- (pause for an hour, captures today, storage), exactly what is captured, where and for how long, desktop apps
-- (with the Accessibility permission), the hourly summary, how long raw captures stay, profiles, blocked sites,
-- and Delete all captures.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Toggle = require("../kit/toggle")
local Toast = require("../kit/toast")
local Segmented = require("../kit/segmented")
local H = require("../host")
local K = require("./settings_kit")

local C = T.color
local P = {}

local blockDraft = ui.state("awareness_block_draft", "")
local confirmDelete = ui.state("awareness_confirm_delete", false)

local function a(): any
	return H.awareness:get()
end

local function paused(): boolean
	return a().paused_until > os.time()
end

local function size(bytes: number): string
	return if bytes < 1024 then bytes .. " B"
		elseif bytes < 1024 * 1024 then string.format("%.0f KB", bytes / 1024)
		else string.format("%.1f MB", bytes / 1024 / 1024)
end

-- The switch, and while on: capturing or paused, today's count and storage, Pause / Resume.
local function status(): any
	return ui.show(function()
		return a().enabled
	end, function()
		return ui.column {
			ui.div { h = 1, mx = 16, bg = C.line_subtle },
			ui.row {
				px = 16,
				py = 12,
				gap = 12,
				items = "center",
				ui.show(paused, function()
					return K.pill("Paused", C.warning, C.warning_wash)
				end, function()
					return K.pill("Capturing", C.done, C.orb_done)
				end),
				ui.text {
					function()
						local s = a()
						local line = s.today .. (if s.today == 1 then " capture today · " else " captures today · ") .. size(s.bytes) .. " stored"
						return if paused() then "Resumes " .. K.ago(s.paused_until) .. " · " .. line else line
					end,
					grow = 1,
					truncate = true,
					tabular = true,
					color = C.text_muted,
					text_size = T.type.small.size,
				},
				ui.show(paused, function()
					return B.button { "Resume", tone = "secondary", size = "sm", icon = "play", on_click = function()
						H.act("pause_awareness", 0)
					end }
				end, function()
					return B.button { "Pause for 1 hour", tone = "secondary", size = "sm", icon = "pause", on_click = function()
						H.act("pause_awareness", 3600)
						Toast.show("Paused for an hour")
					end }
				end),
			},
		}
	end)
end

local function line(lead: string, text: string): any
	return ui.row {
		gap = 10,
		items = "start",
		ui.text { lead, w = 92, shrink = 0, weight = 500, text_size = T.type.small.size, line_height = 18 },
		ui.text { text, grow = 1, wrap = true, color = C.text_secondary, text_size = T.type.small.size, line_height = 18 },
	}
end

-- Exactly what, where and for how long.
local function explained(): any
	return ui.column {
		px = 16,
		py = 14,
		gap = 10,
		line("What", "The tab on screen while Kite is in front: its address, title and readable text (up to 8 KB), when it loads and once a minute. The same text is kept once."),
		line("Never", "Private tabs, profiles you turn off below, blocked sites, addresses carrying tokens or codes, and any page while a password, card or one-time-code field is focused or filled."),
		line("Where", "kite.db on this Mac. Agents read it through history_search and history_read. Only the hourly summary, if you turn it on, sends text to an agent's provider."),
		line("How long", "Raw captures go after the days you pick below. Hourly summaries are memory notes, kept like the rest of your memory."),
	}
end

local function accessibility(): any
	local function block(denied: boolean): any
		return ui.column {
			px = 16,
			pb = 14,
			gap = 10,
			K.callout(
				if denied
					then "Kite has no Accessibility access yet, so no app is recorded. Turn Kite on in System Settings › Privacy & Security › Accessibility."
					else "macOS asks before Kite can read window titles. Kite uses the access only for the app name and window title, every 30 seconds.",
				if denied then "warning" else nil
			),
			ui.row {
				if denied
					then B.button { "Open System Settings", tone = "secondary", size = "sm", icon = "external", on_click = function()
						H.act("open_accessibility_settings")
					end }
					else B.button { "Allow access…", tone = "primary", size = "sm", on_click = function()
						H.act("request_accessibility")
					end },
			},
		}
	end
	return ui.show(function()
		return a().desktop and a().accessibility ~= "granted"
	end, function()
		return ui.show(function()
			return a().accessibility == "denied"
		end, function()
			return block(true)
		end, function()
			return block(false)
		end)
	end)
end

local function profileRow(p: any): any
	return K.row {
		title = p.name,
		note = "Tabs in this profile",
		control = Toggle {
			on = function()
				return not table.find(a().skip_profiles, p.id)
			end,
			label = "Capture " .. p.name,
			on_change = function(v: boolean)
				H.act("set_awareness_profile", { profile = p.id, capture = v })
			end,
		},
	}
end

local function blocklist(): any
	local function save()
		local list = {}
		for _, l in string.split(blockDraft:peek(), "\n") do
			local entry = string.match(l, "^%s*(.-)%s*$") :: string
			if entry ~= "" then
				table.insert(list, entry)
			end
		end
		H.act("set_awareness_blocklist", list)
		Toast.show("Blocked sites saved")
	end
	return ui.column {
		gap = 10,
		K.textarea { label = "Blocked sites", value = blockDraft, placeholder = "bank.example.com", h = 150, mono = true },
		ui.row {
			gap = 8,
			items = "center",
			ui.text {
				"One per line. A site covers its subdomains; *.bank and *mandiri* match patterns.",
				grow = 1,
				color = C.text_muted,
				text_size = T.type.small.size,
			},
			B.button { "Save", tone = "secondary", size = "sm", on_click = save },
		},
	}
end

function P.page(): any
	confirmDelete:set(false)
	blockDraft:set(table.concat(H.awareness:peek().blocklist, "\n"))
	local profiles = ui.computed(function()
		return H.profiles:get()
	end)
	return ui.column {
		gap = 22,
		K.card({ ui.column {
			K.row {
				title = "Context awareness",
				note = "Kite keeps the text of pages you read for a few days, so agents can find what you were looking at. Off until you turn it on.",
				control = Toggle { on = function()
					return a().enabled
				end, label = "Context awareness", on_change = function(v: boolean)
					H.act("set_awareness", v)
					Toast.show(if v then "Context awareness is on" else "Context awareness is off. Nothing new is captured.")
				end },
			},
			status(),
		} }),
		K.label("What is kept"),
		K.card({ explained() }),
		K.label("Desktop apps"),
		K.card({
			K.row {
				title = "Record the app in front",
				note = "Every 30 seconds, the app's name and its window title. No screenshots and no text from inside apps. Password managers are skipped. Separate from the switch above, and off by default.",
				control = Toggle { on = function()
					return a().desktop
				end, label = "Record the app in front", on_change = function(v: boolean)
					H.act("set_awareness_desktop", v)
				end },
			},
			accessibility(),
		}),
		K.label("Summary and storage"),
		K.card({
			K.row {
				title = "Hourly summary",
				note = "Off by default. Once an hour your cheapest agent turns that hour into a line or two in today's episodic memory file, so that hour's captures are sent to the agent's provider. Needs Memory on.",
				control = Toggle { on = function()
					return a().summary
				end, label = "Hourly summary", on_change = function(v: boolean)
					H.act("set_awareness_summary", v)
				end },
			},
			K.row {
				title = "Keep raw captures",
				note = "Older captures are deleted once a day.",
				control = Segmented {
					label = "Keep raw captures",
					size = "sm",
					value = function()
						return a().retention
					end,
					options = { { 1, "1 day" }, { 7, "7 days" }, { 30, "30 days" } },
					on_pick = function(days: number)
						H.act("set_awareness_retention", days)
					end,
				},
			},
		}),
		K.label("Profiles"),
		K.listCard(profiles, profileRow, function(p: any)
			return p.id
		end),
		K.label("Blocked sites"),
		blocklist(),
		K.callout("Screenshots and reading text inside apps are not part of this version. They may come later as a separate option."),
		K.label("Danger zone"),
		K.card({
			K.row {
				title = "Delete all captures",
				note = "Removes every raw capture from this Mac. Summaries already in memory stay; delete them in Overview.",
				control = ui.show(confirmDelete, function()
					return ui.row {
						gap = 6,
						items = "center",
						B.button { "Cancel", tone = "ghost", size = "sm", on_click = function()
							confirmDelete:set(false)
						end },
						B.button { "Delete all", tone = "danger", size = "sm", on_click = function()
							confirmDelete:set(false)
							H.act("delete_all_captures")
							Toast.show("All captures deleted")
						end },
					}
				end, function()
					return B.button { "Delete all captures…", tone = "danger", size = "sm", on_click = function()
						confirmDelete:set(true)
					end }
				end),
			},
		}),
	}
end

return P
