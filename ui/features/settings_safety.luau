--!strict
-- Settings pages for safety and looks: per-category checks (ask / first time / off, with a warning for the
-- risky ones) and "show where it will click", Kite's Bin (restore, empty), and appearance (theme, density, text
-- size, effects, shortcut preset). Plain controls; the redesign styles them.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Toggle = require("../kit/toggle")
local H = require("../host")

local C = T.color
local S = {}

local LABELS: { [string]: string } = {
	read_outside = "Reading files outside the project",
	write_in_project = "Writing in the project folder",
	write_outside = "Writing outside the project",
	write_config = "Changing agent, git or shell settings",
	shell = "Running commands",
	shell_destructive = "Destructive commands (rm -rf, force push…)",
	send = "Sending messages, posts and emails",
	pay = "Payments",
	signin = "Signing in",
	browse = "Browsing",
	script = "Running JavaScript in pages",
}

local function note(text: string, color: any?): any
	return ui.text { text, color = color or C.text_muted, text_size = T.type.small.size, wrap = true, line_height = 17 }
end

local function choice(current: string, value: string, label: string, on_pick: () -> ()): any
	return B.button { label, tone = if current == value then "primary" else "ghost", size = "sm", on_click = on_pick }
end

local function checkRow(c: { category: string, check: string, warn: boolean }): any
	local function set(v: string)
		return function()
			H.act("set_check", { category = c.category, check = v })
		end
	end
	return ui.column {
		px = 12,
		py = 10,
		gap = 6,
		ui.row {
			gap = 8,
			items = "center",
			ui.text { LABELS[c.category] or c.category, weight = 500, grow = 1 },
			choice(c.check, "always", "Ask", set("always")),
			choice(c.check, "first_time", "First time", set("first_time")),
			choice(c.check, "never", "Off", set("never")),
		},
		if c.warn and c.check == "never"
			then note("Off: agents can do this without asking you. Turn it back on unless you are testing.", C.danger)
			else nil,
	}
end

function S.checks(): any
	return ui.column {
		gap = 12,
		ui.text { "Checks", weight = 600, text_size = T.type.label.size },
		note("What Kite asks you before an agent acts. Any check can be turned off; \"First time\" asks once per site, command or file and remembers your yes."),
		ui.column {
			rounded = T.radius.lg,
			border = 1,
			border_color = C.line_subtle,
			bg = C.page,
			ui.each(H.checks, checkRow, {
				key = function(c: any)
					return c.category .. ":" .. c.check
				end,
			}),
		},
		ui.row {
			gap = 12,
			items = "center",
			ui.column {
				grow = 1,
				gap = 3,
				ui.text { "Show where it will click", weight = 500 },
				note("Outline the element and show a picture of it before every click and typing, not only the ones Kite asks about."),
			},
			Toggle {
				label = "Show where it will click",
				on = H.show_click_target,
				on_change = function(on: boolean)
					H.act("set_show_click_target", on)
				end,
			},
		},
	}
end

local function age(secs: number): string
	local days = math.floor((os.time() - secs) / 86400)
	return if days < 1 then "today" elseif days == 1 then "yesterday" else days .. " days ago"
end

local function binRow(item: { id: string, name: string, original: string, deleted_at: number }): any
	return ui.row {
		px = 12,
		py = 9,
		gap = 10,
		items = "center",
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 2,
			ui.text { item.name, weight = 500, truncate = true },
			ui.text { item.original .. " · " .. age(item.deleted_at), color = C.text_muted, text_size = T.type.small.size, truncate = true },
		},
		B.button { "Restore", tone = "ghost", size = "sm", on_click = function()
			H.act("bin_restore", item.id)
		end },
	}
end

function S.bin(): any
	H.act("bin_refresh")
	return ui.column {
		gap = 12,
		ui.row {
			items = "center",
			ui.text { "Bin", weight = 600, text_size = T.type.label.size, grow = 1 },
			B.button { "Empty Bin", tone = "danger", size = "sm", on_click = function()
				H.act("bin_empty")
			end },
		},
		note("Files agents delete wait here for 30 days, then go for good. A plain rm can be sent here from its approval card."),
		ui.show(function()
			return #H.bin:get() > 0
		end, function()
			return ui.column {
				rounded = T.radius.lg,
				border = 1,
				border_color = C.line_subtle,
				bg = C.page,
				ui.each(H.bin, binRow, {
					key = function(i: any)
						return i.id
					end,
				}),
			}
		end, function()
			return note("The Bin is empty.")
		end),
	}
end

local function appearanceRow(label: string, key: string, options: { { any } }): any
	return ui.row {
		gap = 8,
		items = "center",
		ui.text { label, weight = 500, grow = 1 },
		ui.row {
			gap = 4,
			ui.each(ui.computed(function()
				local current = H.appearance:get()[key]
				local list = {}
				for _, o in options do
					table.insert(list, { value = o[1], label = o[2], on = current == o[1] })
				end
				return list
			end), function(o: any)
				return B.button { o.label, tone = if o.on then "primary" else "ghost", size = "sm", on_click = function()
					H.act("set_appearance", { [key] = o.value })
				end }
			end, {
				key = function(o: any)
					return tostring(o.value) .. ":" .. tostring(o.on)
				end,
			}),
		},
	}
end

function S.appearance(): any
	return ui.column {
		gap = 14,
		ui.text { "Appearance", weight = 600, text_size = T.type.label.size },
		appearanceRow("Theme", "theme", { { "auto", "Auto" }, { "light", "Light" }, { "dark", "Dark" } }),
		appearanceRow("Density", "density", { { "compact", "Compact" }, { "comfortable", "Comfortable" } }),
		appearanceRow("Text size", "text_size", { { 12, "Small" }, { 13, "Default" }, { 15, "Large" } }),
		appearanceRow("Dither", "dither", { { true, "On" }, { false, "Off" } }),
		appearanceRow("Grain", "grain", { { true, "On" }, { false, "Off" } }),
		ui.row {
			gap = 8,
			items = "center",
			ui.text { "Keyboard shortcuts", weight = 500, grow = 1 },
			ui.row {
				gap = 4,
				ui.each(ui.computed(function()
					local s = H.shortcuts:get()
					local list = {}
					for _, p in s.presets do
						table.insert(list, { name = p, on = p == s.preset })
					end
					return list
				end), function(p: any)
					local label = string.upper(string.sub(p.name, 1, 1)) .. string.sub(p.name, 2)
					return B.button { label, tone = if p.on then "primary" else "ghost", size = "sm", on_click = function()
						H.act("set_shortcut_preset", p.name)
					end }
				end, {
					key = function(p: any)
						return p.name .. ":" .. tostring(p.on)
					end,
				}),
			},
		},
	}
end

return S
