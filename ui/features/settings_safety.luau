--!strict
-- Settings › Permissions (how Kite guards agents: Guarded or Full Access; a check per kite-perm category: ask always,
-- ask the first time, or off, with a warning for the risky ones; showing where an agent will click; the answers it
-- remembers; what sites may use) and Settings › Bin (what agents deleted).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Toast = require("../kit/toast")
local H = require("../host")
local Cat = require("./agent/categories")
local K = require("./settings_kit")

local C, M = T.color, T.motion
local S = {}

local RISKY = { pay = true, send = true, shell_destructive = true, write_config = true }

local function isFull(): boolean
	return H.permission_mode:get() == "full"
end

-- An approach: a card with a title, a line and a radio. Full Access is red when chosen.
local function approach(mode: string, title: string, note: string, tag: string?): any
	local on = ui.computed(function()
		return H.permission_mode:get() == mode
	end)
	local danger = mode == "full"
	return B.pressable {
		press_scale = 0.99,
		grow = 1,
		basis = 0,
		min_w = 0,
		p = 14,
		gap = 6,
		direction = "column",
		items = "start",
		rounded = 12,
		border = 1,
		role = "radio",
		checked = on,
		label = title,
		focusable = true,
		border_color = ui.tween(on, { from = C.card, to = if danger then C.danger_line else C.line, duration = M.fast }),
		bg = ui.tween(on, { from = C.card, to = if danger then C.danger_surface else C.raised, duration = M.fast }),
		on_click = function()
			if H.permission_mode:peek() ~= mode then
				H.act("set_permission_mode", mode)
			end
		end,
		ui.row {
			w_full = true,
			gap = 8,
			items = "center",
			ui.text { title, weight = 500, text_size = T.type.body.size },
			if tag then K.pill(tag, C.danger_text, C.danger_wash) else nil,
			ui.div { grow = 1 },
			ui.div {
				w = 16,
				h = 16,
				rounded = 8,
				border = 1,
				items = "center",
				justify = "center",
				shrink = 0,
				border_color = ui.tween(on, { from = C.line, to = if danger then C.danger else C.accent, duration = M.fast }),
				bg = ui.tween(on, { from = C.clear, to = if danger then C.danger else C.accent, duration = M.fast }),
				color = C.window,
				ui.show(on, function()
					return Icons.icon("check", 11)
				end),
			},
		},
		ui.text { note, w_full = true, wrap = true, color = C.text_muted, text_size = T.type.small.size + 0.5, line_height = 17 },
	}
end

local function checkRow(c: { category: string, check: string, warn: boolean }): any
	local info = Cat.info(c.category)
	local tint = Cat.tint(c.category)
	local risky = c.warn or RISKY[c.category] == true
	return ui.column {
		K.row {
			lead = K.iconTile(info.icon, if info.tint then tint.ink else nil, if info.tint then tint.wash else nil),
			title = info.title,
			note = info.note,
			control = K.segmented {
				label = info.title,
				value = c.check,
				options = { { "always", "Ask" }, { "first_time", "First time" }, { "never", "Off" } },
				on_pick = function(v: any)
					H.act("set_check", { category = c.category, check = v })
				end,
			},
		},
		if risky and c.check == "never"
			then ui.div { pl = 56, pr = 16, pb = 12, K.callout("Off: agents can do this without asking you. Turn it back on unless you are testing.", "danger") }
			else nil,
	}
end

local function rememberedRow(r: { category: string, subject: string, allow: boolean }): any
	local info = Cat.info(r.category)
	return K.row {
		title = (string.gsub(r.subject, "\n", ", ")),
		mono_note = false,
		note = info.title .. "  ·  " .. (if r.allow then "allowed" else "refused"),
		control = K.action { label = "Forget", tone = "ghost", on_click = function()
			H.act("forget_rule", { category = r.category, subject = r.subject })
		end },
	}
end

local KINDS = { camera = "Camera", microphone = "Microphone", screen = "Screen", location = "Location", notifications = "Notifications", clipboard = "Clipboard" }

-- The saved answers, one row a site: what it may use and what it may not.
local function sites(): any
	return ui.computed(function()
		local list: { any } = {}
		local bySite: { [string]: any } = {}
		for _, p in H.site_permissions:get() do
			local s = bySite[p.site]
			if not s then
				s = { site = p.site, allowed = {}, blocked = {} }
				bySite[p.site] = s
				table.insert(list, s)
			end
			table.insert(if p.allow then s.allowed else s.blocked, KINDS[p.kind] or p.kind)
		end
		table.sort(list, function(a: any, b: any)
			return a.site < b.site
		end)
		return list
	end)
end

local function siteRow(s: any): any
	local parts = {}
	if #s.allowed > 0 then
		table.insert(parts, table.concat(s.allowed, ", ") .. " allowed")
	end
	if #s.blocked > 0 then
		table.insert(parts, table.concat(s.blocked, ", ") .. " blocked")
	end
	return K.row {
		lead = K.iconTile("globe"),
		title = s.site,
		note = table.concat(parts, "  ·  "),
		control = K.action { label = "Reset", tone = "ghost", on_click = function()
			H.act("reset_site_permission", { site = s.site })
			Toast.show(s.site .. " asks again")
		end },
	}
end

function S.permissions(): any
	local full = ui.computed(isFull)
	local siteList = sites()
	return K.page(
		"Permissions",
		"What agents may do on their own. \"First time\" asks once per site, command or file and remembers your yes. Secrets like ~/.ssh always ask.",
		K.section {
			title = "Approach",
			ui.row {
				w_full = true,
				gap = 8,
				approach("guard", "Ask before actions", "Agents act on their own and wait for you on what is marked below."),
				approach("full", "Full Access", "Nothing waits for your approval. Meant for testing.", "Unguarded"),
			},
			ui.show(full, function()
				return K.callout(
					"Full Access is on: every agent action runs without your approval, shell commands (rm included), "
						.. "writes anywhere on this Mac, sending messages and payments. Turn it on only in a folder you can lose.",
					"danger"
				)
			end),
		},
		K.section {
			title = "Ask before",
			action = ui.show(full, function()
				return K.hint("Not used while Full Access is on")
			end),
			ui.column {
				w_full = true,
				opacity = ui.tween(full, { from = 1, to = 0.45, duration = M.base }),
				K.listCard(H.checks, checkRow, function(c: any)
					return c.category .. ":" .. c.check
				end),
			},
		},
		K.section {
			title = "While it's acting",
			K.card({
				K.toggleRow {
					title = "Show where it will click",
					note = "Outline the element and show a picture of it before every click and typing, not only the ones Kite asks about.",
					on = function()
						return H.show_click_target:get()
					end,
					on_change = function(on: boolean)
						H.act("set_show_click_target", on)
					end,
				},
			}),
		},
		K.section {
			title = "Remembered answers",
			ui.show(function()
				return #H.remembered:get() > 0
			end, function()
				return K.listCard(H.remembered, rememberedRow, function(r: any)
					return r.category .. ":" .. r.subject
				end)
			end, function()
				return K.emptyNote("None yet", "Allow for this project on a card, or a yes in a \"First time\" category, adds an answer here.")
			end),
		},
		K.section {
			title = "Site permissions",
			action = K.hint("Camera, microphone, location and the like"),
			ui.show(function()
				return #siteList:get() > 0
			end, function()
				return K.listCard(siteList, siteRow, function(s: any)
					return s.site .. #s.allowed .. #s.blocked
				end)
			end, function()
				return K.emptyNote("No sites yet", "When a site asks for the camera, microphone or location, your answer is kept here.")
			end),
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
		control = K.action { label = "Restore", icon = "refresh", on_click = function()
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
			return K.section {
				title = "Deleted by agents",
				action = ui.show(confirm, function()
					return ui.row {
						gap = 6,
						items = "center",
						K.hint("Delete for good?"),
						K.action { label = "Cancel", tone = "ghost", on_click = function()
							confirm:set(false)
						end },
						K.action { label = "Empty Bin", tone = "danger", on_click = function()
							confirm:set(false)
							H.act("bin_empty")
							Toast.show("The Bin is empty")
						end },
					}
				end, function()
					return K.link { label = "Empty Bin…", on_click = function()
						confirm:set(true)
					end }
				end),
				K.listCard(H.bin, binRow, function(i: any)
					return i.id
				end),
			}
		end, function()
			return K.emptyNote("The Bin is empty", "Nothing an agent deleted in the last 30 days.")
		end)
	)
end

return S
