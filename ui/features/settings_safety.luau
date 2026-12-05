--!strict
-- Settings › Permissions (a check per kite-perm category: ask always, ask the first time, or off, with a warning for
-- the risky ones; showing where an agent will click; Full Access) and Settings › Bin (what agents deleted).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Toggle = require("../kit/toggle")
local Segmented = require("../kit/segmented")
local Toast = require("../kit/toast")
local H = require("../host")
local Cat = require("./agent/categories")
local K = require("./settings_kit")

local C, M = T.color, T.motion
local S = {}

local RISKY = { pay = true, send = true, shell_destructive = true, write_config = true }

local function checkRow(c: { category: string, check: string, warn: boolean }): any
	local info = Cat.info(c.category)
	local tint = Cat.tint(c.category)
	local risky = c.warn or RISKY[c.category] == true
	return ui.column {
		px = 16,
		py = 12,
		gap = 10,
		ui.row {
			gap = 14,
			items = "center",
			K.iconTile(info.icon, if info.tint then tint.ink else nil, if info.tint then tint.wash else nil),
			ui.column {
				grow = 1,
				min_w = 0,
				gap = 3,
				ui.text { info.title, weight = 500, text_size = T.type.label.size + 0.5, truncate = true },
				ui.text { info.note, color = C.text_muted, text_size = T.type.small.size, truncate = true },
			},
			Segmented {
				label = info.title,
				size = "sm",
				value = function()
					return c.check
				end,
				options = { { "always", "Ask" }, { "first_time", "First time" }, { "never", "Off" } },
				on_pick = function(v: any)
					H.act("set_check", { category = c.category, check = v })
				end,
			},
		},
		if risky and c.check == "never"
			then ui.div { pl = 48, K.callout("Off: agents can do this without asking you. Turn it back on unless you are testing.", "danger") }
			else nil,
	}
end

function S.permissions(): any
	local full = ui.computed(function()
		return H.permission_mode:get() == "full"
	end)
	return K.page(
		"Permissions",
		"What Kite asks you before an agent acts. \"First time\" asks once per site, command or file and remembers your yes. Secrets like ~/.ssh always ask.",
		K.label("Checks"),
		K.listCard(H.checks, checkRow, function(c: any)
			return c.category .. ":" .. c.check
		end),
		K.label("Clicks"),
		K.card({
			K.row {
				lead = K.iconTile("eye"),
				title = "Show where it will click",
				note = "Outline the element and show a picture of it before every click and typing, not only the ones Kite asks about.",
				control = Toggle {
					label = "Show where it will click",
					on = H.show_click_target,
					on_change = function(on: boolean)
						H.act("set_show_click_target", on)
					end,
				},
			},
		}),
		K.label("Danger zone"),
		ui.column {
			rounded = T.radius.lg,
			border = 1,
			border_color = ui.tween(full, { from = C.line_subtle, to = C.danger_line, duration = M.base, ease = M.ease.out }),
			bg = ui.tween(full, { from = C.card, to = C.danger_surface, duration = M.base, ease = M.ease.out }),
			K.row {
				lead = K.iconTile("bolt", C.danger_text, C.danger_wash),
				title = "Full Access",
				note = "Agents act without asking. Meant for testing.",
				control = Toggle {
					label = "Full Access",
					tone = "danger",
					on = full,
					on_change = function(on: boolean)
						H.act("set_permission_mode", if on then "full" else "guard")
					end,
				},
			},
			ui.div {
				mx = 16,
				mb = 16,
				K.callout(
					"With Full Access on, every agent action runs without your approval: shell commands (rm included), "
						.. "writes anywhere on this Mac, sending messages and payments. Turn it on only in a folder you can lose.",
					"danger"
				),
			},
			K.row {
				lead = K.iconTile("terminal", C.danger_text, C.danger_wash),
				title = "Allow CLI to request Full Access",
				note = "Off: kite run --permission full-access is refused. On: a task started that way runs without asking, "
					.. "whatever the switch above says.",
				control = Toggle {
					label = "Allow CLI to request Full Access",
					tone = "danger",
					on = H.cli_full_access,
					on_change = function(on: boolean)
						H.act("set_cli_full_access", on)
					end,
				},
			},
		}
	)
end

local function age(secs: number): string
	local days = math.floor((os.time() - secs) / 86400)
	return if days < 1 then "today" elseif days == 1 then "yesterday" else days .. " days ago"
end

local function binRow(item: { id: string, name: string, original: string, deleted_at: number }): any
	local left = math.max(0, 30 - math.floor((os.time() - item.deleted_at) / 86400))
	return K.row {
		lead = K.iconTile(if string.find(item.name, "%.") then "file" else "folder"),
		title = item.name,
		note = item.original .. "  ·  deleted " .. age(item.deleted_at) .. "  ·  " .. left .. " days left",
		control = B.button { "Restore", size = "sm", icon = "refresh", on_click = function()
			H.act("bin_restore", item.id)
		end },
	}
end

function S.bin(): any
	H.act("bin_refresh")
	local confirm = ui.state("bin_confirm", false)
	return K.page(
		"Bin",
		"Files agents delete wait here for 30 days, then go for good. A plain rm can be sent here from its approval card.",
		ui.show(function()
			return #H.bin:get() > 0
		end, function()
			return ui.column {
				gap = 22,
				K.label("Deleted by agents", ui.show(confirm, function()
					return ui.row {
						gap = 6,
						items = "center",
						ui.text { "Delete for good?", color = C.danger_text, text_size = T.type.small.size },
						B.button { "Cancel", tone = "ghost", size = "sm", on_click = function()
							confirm:set(false)
						end },
						B.button { "Empty Bin", tone = "danger", size = "sm", on_click = function()
							confirm:set(false)
							H.act("bin_empty")
							Toast.show("The Bin is empty")
						end },
					}
				end, function()
					return B.button { "Empty Bin…", tone = "ghost", size = "sm", icon = "trash", on_click = function()
						confirm:set(true)
					end }
				end)),
				K.listCard(H.bin, binRow, function(i: any)
					return i.id
				end),
			}
		end, function()
			return ui.column {
				items = "center",
				gap = 10,
				py = 48,
				ui.div { color = C.text_faint, Icons.icon("trash", 28) },
				ui.text { "The Bin is empty", font = T.font.display, text_size = T.type.title.size + 3 },
				ui.text { "Nothing an agent deleted in the last 30 days.", color = C.text_muted, text_size = T.type.small.size },
			}
		end)
	)
end

return S
