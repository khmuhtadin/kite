--!strict
-- Import from another browser (contract "Import wizard"): choose browsers (their real app icons), choose profiles
-- (each becomes its own Kite profile or merges into one, with what to bring), review, then the import's progress and
-- what came over. Settings › Import shows it; so do the first-run welcome and the palette.
--   W.page()        Settings › Import
--   W.welcome()     the first-run step: a welcome over the browsers found, then the wizard (W.onboardingDialog() is
--                   its dialog; W.welcomeScreen() puts it over the Light grid)
--   W.reset()       back to the first step, scanning again
--   W.close         set by whoever shows the wizard: closes it ("Open profile")
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Menu = require("../kit/menu")
local Field = require("../kit/field")
local Toggle = require("../kit/toggle")
local Dialog = require("../kit/dialog")
local LightGrid = require("../kit/lightgrid")
local H = require("../host")
local K = require("./settings_kit")
local Profiles = require("./profiles")

local C, M = T.color, T.motion
local W = {}

W.step = ui.state("import_step", "browsers") -- "browsers" | "profiles" | "review" | "import"
W.chosen = ui.state("import_chosen", {} :: { [string]: boolean }) -- browser ids
W.onboarding = ui.state("import_onboarding_open", false)
W.close = function() end
-- The items of the running or last import, as sent.
local sent = ui.state("import_sent", {} :: { any })
local onboarded = ui.persist("import_onboarded", false)

-- What a profile can bring: the `kinds` key, its count key in a source's `counts`, and its words. In the order the
-- counts read ("37 bookmarks · 8.4k history · 2 logins…").
local KINDS = {
	{ id = "bookmarks", count = "bookmarks", one = "bookmark", many = "bookmarks", label = "Bookmarks" },
	{ id = "history", count = "history", one = "history", many = "history", label = "History" },
	{ id = "passwords", count = "passwords", one = "login", many = "logins", label = "Logins" },
	{ id = "cookies", count = "cookies", one = "cookie", many = "cookies", label = "Sign-ins (cookies)" },
	{ id = "extensions", count = "extensions", one = "extension", many = "extensions", label = "Extensions" },
	{ id = "pins", count = "pinned", one = "pin", many = "pins", label = "Pinned tabs" },
	{ id = "spaces", count = "spaces", one = "space", many = "spaces", label = "Spaces" },
	{ id = "open_tabs", count = "open_tabs", one = "open tab", many = "open tabs", label = "Open tabs" },
}
local KIND_NAME: { [string]: string } = {}
for _, k in KINDS do
	KIND_NAME[k.id] = k.label
end
KIND_NAME.cookies = "Sign-ins"

-- 940 → "940", 8412 → "8.4k", 12880 → "12k".
local function short(n: number): string
	if n < 1000 then
		return tostring(n)
	elseif n < 10000 then
		return (string.gsub(string.format("%.1fk", n / 1000), "%.0k", "k"))
	end
	return math.floor(n / 1000) .. "k"
end

-- "37 bookmarks · 8.4k history · …", the kinds with a count; `count(kind)` gives it.
local function summary(count: (any) -> number?): string
	local parts = {}
	for _, k in KINDS do
		local n = count(k)
		if n and n > 0 then
			table.insert(parts, short(n) .. " " .. (if n == 1 then k.one else k.many))
		end
	end
	return if #parts > 0 then table.concat(parts, " · ") else "Nothing to import"
end

local function source(browser: string): any
	for _, s in H.import_sources:get() do
		if s.browser == browser then
			return s
		end
	end
	return nil
end

local function locked(p: any): boolean
	return p.needs == "full_disk_access"
end

-- A browser's app icon (a host image), never a letter.
local function logo(src: string?, size: number): any
	return ui.image { src = src or "", w = size, h = size, shrink = 0 }
end

-- Enters with a short fade and rise.
local function appear(props: { [any]: any }): any
	local ref = ui.ref()
	props.ref = ref
	props.on_mount = function()
		if not M.reduced then
			anime.animate(ref, { opacity = { 0, 1 }, y = { -4, 0 }, duration = M.medium, ease = M.ease.enter })
		end
	end
	return ui.column(props)
end

-- ── Choices per profile ─────────────────────────────────────────────────────────────────────────────────────────
-- Each source profile's choices, made once: on, target ("new" or a Kite profile id), the new profile's name, the
-- "What to import" fold and a switch per kind.
type Pick = { on: any, target: any, name: any, open: any, kinds: { [string]: any } }
local picks: { [string]: Pick } = {}
local function pick(s: any, p: any): Pick
	local key = s.browser .. "/" .. p.id
	local k = picks[key]
	if k == nil then
		local kinds = {}
		for _, kd in KINDS do
			kinds[kd.id] = ui.state("import_kind_" .. key .. "_" .. kd.id, true)
		end
		k = {
			on = ui.state("import_on_" .. key, not locked(p)),
			target = ui.state("import_target_" .. key, "new"),
			name = ui.state("import_name_" .. key, s.name .. " · " .. p.name),
			open = ui.state("import_open_" .. key, false),
			kinds = kinds,
		}
		picks[key] = k
	end
	return k :: Pick
end

-- The profiles to import (tracked): { s, p, k } of chosen browsers, ticked and readable.
local function selected(): { any }
	local list = {}
	local chosen = W.chosen:get()
	for _, s in H.import_sources:get() do
		if chosen[s.browser] then
			for _, p in s.profiles do
				local k = pick(s, p)
				if not locked(p) and k.on:get() then
					table.insert(list, { s = s, p = p, k = k })
				end
			end
		end
	end
	return list
end

local function payload(): { any }
	local items = {}
	for _, it in selected() do
		local kinds = {}
		for _, kd in KINDS do
			-- A kind with nothing to bring stays off (an empty Login Data would still ask for the Keychain).
			kinds[kd.id] = it.k.kinds[kd.id]:peek() and (it.p.counts[kd.count] or 0) > 0
		end
		local target = it.k.target:peek()
		local name = string.match(it.k.name:peek(), "^%s*(.-)%s*$")
		table.insert(items, {
			browser = it.s.browser,
			profile = it.p.id,
			target = target,
			name = if target == "new" then (if name == "" then it.s.name .. " · " .. it.p.name else name) else nil,
			kinds = kinds,
		})
	end
	return items
end

function W.reset()
	W.step:set("browsers")
	H.act("scan_import_sources")
end

-- ── Pieces ──────────────────────────────────────────────────────────────────────────────────────────────────────
local function sourceCard(rows: { any }): any
	local children: { [any]: any } = {
		w_full = true, rounded = T.radius.card, bg = C.elevated,
		border = 1, border_color = C.line, shadow = T.shadow.raised, overflow = "hidden",
	}
	for i, row in rows do
		if i > 1 then table.insert(children, ui.div { h = 1, bg = C.line }) end
		table.insert(children, row)
	end
	return ui.column(children)
end

local STEPS = { { "browsers", "Browsers" }, { "profiles", "Profiles" }, { "review", "Review" }, { "import", "Import" } }

-- `compact` (Settings › Import): the steps closer, without the lines between them.
local function stepper(compact: boolean?): any
	local items = {}
	for i, st in STEPS do
		local function index(): number
			for j, x in STEPS do
				if x[1] == W.step:get() then
					return j
				end
			end
			return 1
		end
		local current = ui.computed(function()
			return index() == i
		end)
		if i > 1 and not compact then
			table.insert(items, ui.div { w = 32, h = 1, bg = C.track })
		end
		table.insert(items, ui.row {
			gap = 8,
			items = "center",
			ui.div {
				w = 24,
				h = 24,
				rounded = T.radius.xs,
				items = "center",
				justify = "center",
				border = 1,
				border_color = function()
					return if index() >= i then C.accent else C.line_strong
				end,
				bg = function() return if current:get() then C.accent else C.clear end,
				color = function()
					return if index() == i then C.on_accent elseif index() > i then C.accent_text else C.text_muted
				end,
				ui.text { tostring(i), text_size = 13, weight = 600 },
			},
			ui.text {
				st[2],
				text_size = T.type.body.size,
				weight = 600,
				color = function() return if current:get() then C.text else C.text_muted end,
			},
		})
	end
	return ui.row { gap = if compact then 12 else 14, items = "center", table.unpack(items) }
end

local function heading(title: any, note: any, compact: boolean?): any
	return ui.column {
		gap = if compact then 12 else 20,
		ui.text { title, font = T.font.display, text_size = if compact then T.type.heading.size else 56, weight = 700, letter_spacing = if compact then -0.48 else -1.12, wrap = true, line_height = if compact then 32 else 64 },
		ui.text { note, color = C.text_muted, text_size = if compact then 14 else 16, wrap = true, line_height = if compact then 20 else 24, max_w = 640 },
	}
end

-- Back at the left (when there is one), the next step at the right.
local function footer(back: (() -> ())?, ...: any): any
	return ui.row {
		pt = 4,
		gap = 8,
		items = "center",
		if back then B.button { "Back", tone = "ghost", icon = "arrow_left", on_click = back } else nil,
		ui.div { grow = 1 },
		...,
	}
end

-- The primary button, dimmed (and inert) while `ready()` is false.
local function next(label: string, ready: () -> boolean, go: () -> ()): any
	return B.button {
		label,
		tone = "primary",
		disabled = function()
			return not ready()
		end,
		on_click = go,
	}
end

local function checkbox(on: () -> boolean, toggle: () -> (), label: string): any
	local value = ui.computed(on)
	return B.pressable {
		w = 20,
		h = 20,
		shrink = 0,
		justify = "center",
		rounded = T.radius.xs + 1,
		border = 1,
		border_color = function() return if value:get() then C.accent else C.line_strong end,
		bg = function() return if value:get() then C.accent else C.clear end,
		color = C.on_accent,
		role = "checkbox",
		label = label,
		checked = value,
		focusable = true,
		focus = { outline = 2, outline_color = C.accent, outline_offset = 1 },
		on_click = toggle,
		ui.div { opacity = ui.tween(value, { from = 0, to = 1, duration = M.fast }), Icons.icon("check", 14) },
	}
end

-- A profile's picture, else its initial.
local function avatar(p: any, size: number): any
	if p.avatar then
		return ui.image { src = p.avatar, w = size, h = size, shrink = 0, rounded = T.radius.pill, fit = "cover" }
	end
	return ui.div {
		w = size,
		h = size,
		shrink = 0,
		rounded = T.radius.pill,
		items = "center",
		justify = "center",
		bg = C.selected,
		ui.text { string.upper(string.sub(p.name, 1, 1)), text_size = math.floor(size * 0.45), weight = 600, color = C.text_secondary },
	}
end

-- Safari's files need Full Disk Access: how to give it, and a scan again after.
local function fullDiskNote(): any
	return ui.row {
		px = 14,
		py = 12,
		gap = 12,
		items = "start",
		rounded = T.radius.card,
		bg = C.warning_surface,
		border = 1,
		border_color = C.warning_line,
		ui.div { mt = 2, color = C.warning, Icons.icon("lock", 16) },
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 3,
			ui.text { "Safari needs Full Disk Access", weight = 500 },
			ui.text {
				"macOS keeps Safari's bookmarks and history private. Turn Kite on under Privacy & Security › Full Disk Access, then check again.",
				color = C.text_secondary,
				text_size = T.type.small.size,
				wrap = true,
				line_height = 18,
			},
		},
		ui.column {
			gap = 6,
			items = "end",
			B.button { "Open System Settings", size = "sm", on_click = function()
				H.act("new_tab", "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
			end },
			B.button { "Check again", size = "sm", tone = "ghost", on_click = function()
				H.act("scan_import_sources")
			end },
		},
	}
end

-- ── 1. Browsers ─────────────────────────────────────────────────────────────────────────────────────────────────
local function browserCard(s: any, compact: boolean?, welcome: boolean?): any
	local chosen = ui.computed(function()
		return W.chosen:get()[s.browser] == true
	end)
	local fda = #s.profiles > 0 and locked(s.profiles[1])
	return B.pressable {
		direction = "column",
		w = if welcome then 204 elseif compact then 160 else 200,
		px = if welcome then 20 else 0,
		py = if welcome then 20 else 24,
		gap = if welcome then 8 else 4,
		items = if welcome then "start" else "center",
		rounded = T.radius.card,
		border = function() return if chosen:get() then 1.5 else 1 end,
		border_color = function() return if chosen:get() then C.accent else C.line end,
		bg = function() return if chosen:get() then C.accent_wash else C.elevated end,
		shadow = T.shadow.raised,
		role = "checkbox",
		label = s.name,
		checked = chosen,
		focusable = true,
		focus = { outline = 2, outline_color = C.accent, outline_offset = 1 },
		on_click = function()
			W.chosen:update(function(c)
				c[s.browser] = not c[s.browser] or nil
			end)
		end,
		ui.div { pb = if welcome then 0 else 8, logo(s.icon, if welcome then 16 elseif compact then 44 else 48) },
		ui.text { s.name, weight = 600, text_size = if welcome then 20 else T.type.label.size + 0.5 },
		ui.text {
			if fda then "Needs disk access" elseif #s.profiles == 1 then "1 profile" else #s.profiles .. " profiles",
			color = if fda then C.warning else C.text_muted,
			text_size = if welcome then T.type.body.size else T.type.small.size,
		},
	}
end

local function browsersStep(compact: boolean?): any
	return ui.column {
		gap = 20,
		heading("Bring your browser over", "Kite found these browsers on this Mac. Pick the ones to import; they're only read, never changed.", compact),
		ui.show(function()
			return #H.import_sources:get() > 0
		end, function()
			return ui.row {
				gap = 16,
				flex_wrap = "wrap",
				ui.each(H.import_sources, function(s: any) return browserCard(s, compact) end, { key = function(s: any)
					return s.browser
				end }),
			}
		end, function()
			return K.emptyNote("No other browser found", "Kite reads Chrome, Arc, Dia, Brave, Edge, Vivaldi, Opera, Comet, Helium, Aside, Ask, Zen, Firefox and Safari.")
		end),
		ui.show(function()
			for _, s in H.import_sources:get() do
				if W.chosen:get()[s.browser] and #s.profiles > 0 and locked(s.profiles[1]) then
					return true
				end
			end
			return false
		end, function()
			return appear { fullDiskNote() }
		end),
		footer(nil, next("Continue", function()
			for _, s in H.import_sources:get() do
				if W.chosen:get()[s.browser] then
					return true
				end
			end
			return false
		end, function()
			W.step:set("profiles")
		end)),
	}
end

-- ── 2. Profiles ─────────────────────────────────────────────────────────────────────────────────────────────────
-- Where a profile goes: a new Kite profile (default) or an existing one to merge into.
local function targetSelect(s: any, p: any, k: Pick): any
	local open = ui.state("import_target_open_" .. s.browser .. "/" .. p.id, false)
	return Menu.menu {
		open = open,
		label = "Import into",
		w = 260,
		anchor = B.pressable {
			w = 200,
			h = T.size.input,
			pl = 11,
			pr = 9,
			gap = 7,
			shrink = 0,
			rounded = T.radius.md,
			bg = C.field,
			border = 1,
			border_color = C.line_subtle,
			hover = { border_color = C.line },
			role = "button",
			label = "Import into",
			text_size = T.type.small.size,
			on_click = function()
				open:set(not open:peek())
			end,
			ui.show(function()
				return k.target:get() == "new"
			end, function()
				return ui.div { color = C.accent_text, Icons.icon("plus", 13) }
			end, function()
				return Profiles.mark(function()
					return k.target:get()
				end, 16)
			end),
			ui.text {
				function()
					local t = k.target:get()
					if t == "new" then
						return "New Kite profile"
					end
					local kp = H.profile(t)
					return "Merge into " .. (if kp then kp.name else t)
				end,
				grow = 1,
				truncate = true,
			},
			ui.div { color = C.text_muted, Icons.icon("chevron_down", 12) },
		},
		build = function()
			local current = k.target:get()
			local items = {
				Menu.item { label = "New Kite profile", icon = "plus", checked = current == "new", on_click = function()
					k.target:set("new")
				end },
				Menu.separator(),
				Menu.header("MERGE INTO"),
			}
			for _, kp in H.profiles:get() do
				table.insert(items, Menu.item {
					label = kp.name,
					lead = Profiles.mark(function()
						return kp.id
					end, 15),
					checked = current == kp.id,
					on_click = function()
						k.target:set(kp.id)
					end,
				})
			end
			return ui.column(items)
		end,
	}
end

-- The switches of "What to import", two columns, each with its count.
local function kindSwitches(p: any, k: Pick): any
	local cells = {}
	for _, kd in KINDS do
		local n = p.counts[kd.count] or 0
		table.insert(cells, ui.row {
			w = "50%",
			h = 34,
			pr = 16,
			gap = 10,
			items = "center",
			opacity = if n > 0 then 1 else 0.5,
			Toggle { label = kd.label, on = k.kinds[kd.id], on_change = function(v: boolean)
				k.kinds[kd.id]:set(v)
			end },
			ui.text { kd.label, grow = 1, truncate = true, text_size = T.type.small.size },
			ui.text { if n > 0 then short(n) else "none", color = C.text_faint, text_size = T.type.small.size, tabular = true },
		})
	end
	return ui.row { flex_wrap = "wrap", table.unpack(cells) }
end

local function profileRow(s: any, p: any): any
	local k = pick(s, p)
	if locked(p) then
		return K.row {
			lead = ui.row { gap = 12, items = "center", checkbox(function()
				return false
			end, function() end, p.name), avatar(p, 32) },
			title = p.name,
			note = "Needs Full Disk Access first",
		}
	end
	-- A row of its source's card (sourceCard draws the card and the lines between rows).
	return ui.column {
		ui.row {
			px = 20,
			py = 16,
			gap = 12,
			items = "center",
			checkbox(function()
				return k.on:get()
			end, function()
				k.on:set(not k.on:peek())
			end, p.name),
			avatar(p, 32),
			ui.column {
				grow = 1,
				min_w = 0,
				gap = 3,
				ui.row {
					gap = 8,
					items = "baseline",
					ui.text { p.name, weight = 500, text_size = T.type.label.size + 0.5, shrink = 0 },
					if p.email then ui.text { p.email, color = C.text_muted, text_size = T.type.small.size, truncate = true } else nil,
				},
				ui.text {
					summary(function(kd: any): number?
						return p.counts[kd.count]
					end),
					color = C.text_muted,
					text_size = T.type.small.size,
					wrap = true,
					line_height = 18,
				},
			},
		},
		ui.show(function()
			return k.on:get()
		end, function()
			return appear {
				pl = 80,
				pr = 16,
				pb = 14,
				gap = 10,
				ui.row {
					gap = 16,
					items = "end",
					ui.column {
						gap = 7,
						ui.text { "Import into", color = C.text_secondary, text_size = T.type.label.size, weight = T.type.label.weight },
						targetSelect(s, p, k),
					},
					ui.show(function()
						return k.target:get() == "new"
					end, function()
						return Field { label = "Name", value = k.name, placeholder = s.name .. " · " .. p.name, grow = 1 }
					end),
				},
				B.pressable {
					press_scale = 1,
					h = 26,
					gap = 6,
					color = C.text_secondary,
					hover = { color = C.text },
					role = "button",
					label = "What to import",
					focusable = true,
					rounded = T.radius.xs,
					focus = { outline = 2, outline_color = C.accent, outline_offset = 2 },
					on_click = function()
						k.open:set(not k.open:peek())
					end,
					ui.div {
						rotate = ui.tween(k.open, { from = 0, to = 90, duration = M.base, ease = M.ease.out }),
						Icons.icon("chevron_right", 13),
					},
					ui.text { "What to import", text_size = T.type.small.size, weight = 500 },
					ui.text {
						function()
							local off = 0
							for _, kd in KINDS do
								if not k.kinds[kd.id]:get() then
									off += 1
								end
							end
							return if off == 0 then "· everything" else "· " .. (#KINDS - off) .. " of " .. #KINDS
						end,
						color = C.text_faint,
						text_size = T.type.small.size,
					},
				},
				ui.show(k.open, function()
					return appear { kindSwitches(p, k) }
				end),
			}
		end),
	}
end

local function browserSection(s: any): any
	local rows = {}
	for _, p in s.profiles do
		table.insert(rows, profileRow(s, p))
	end
	return ui.column {
		gap = 10,
		ui.row { pl = 2, gap = 9, items = "center", logo(s.icon, 22), ui.text { s.name, weight = 600 } },
		sourceCard(rows),
	}
end

local function profilesStep(compact: boolean?): any
	local sections = {}
	for _, s in H.import_sources:peek() do
		if W.chosen:peek()[s.browser] then
			table.insert(sections, browserSection(s))
		end
	end
	return ui.column {
		gap = 20,
		heading("Choose profiles", "Each profile becomes its own Kite profile, with its sign-ins apart from the others. Or merge one into a profile you have.", compact),
		ui.column { gap = 20, table.unpack(sections) },
		footer(function()
			W.step:set("browsers")
		end, next("Continue", function()
			return #selected() > 0
		end, function()
			W.step:set("review")
		end)),
	}
end

-- ── 3. Review ───────────────────────────────────────────────────────────────────────────────────────────────────
local function reviewRow(it: any): any
	return K.row {
		lead = logo(it.s.icon, 32),
		title = function()
			local t = it.k.target:get()
			if t == "new" then
				return it.p.name .. "  →  " .. it.k.name:get()
			end
			local kp = H.profile(t)
			return it.p.name .. "  →  " .. (if kp then kp.name else t)
		end,
		note = function()
			local merge = if it.k.target:get() == "new" then "New profile · " else "Merged · "
			return merge .. summary(function(kd: any): number?
				return if it.k.kinds[kd.id]:get() then it.p.counts[kd.count] else 0
			end)
		end,
	}
end

local function reviewStep(compact: boolean?): any
	local rows = {}
	for _, it in selected() do
		table.insert(rows, reviewRow(it))
	end
	return ui.column {
		gap = 20,
		heading("Ready to import", function()
			local n = #selected()
			return if n == 1 then "One profile comes over. You can keep using Kite while it does."
				else n .. " profiles come over. You can keep using Kite while they do."
		end, compact),
		sourceCard(rows),
		ui.show(function()
			for _, it in selected() do
				local c = it.p.counts
				if it.p.needs == "keychain" and ((it.k.kinds.cookies:get() and c.cookies > 0) or (it.k.kinds.passwords:get() and c.passwords > 0)) then
					return true
				end
			end
			return false
		end, function()
			return K.callout("macOS asks once per browser for its Keychain password, so Kite can read sign-ins and logins. Choose Always Allow. Kite never shows the values.")
		end),
		footer(function()
			W.step:set("profiles")
		end, next("Import", function()
			return #selected() > 0
		end, function()
			local items = payload()
			sent:set(items)
			W.step:set("import")
			H.act("import_profiles", { items = items })
		end)),
	}
end

-- ── 4. Progress ─────────────────────────────────────────────────────────────────────────────────────────────────
local function result(item: any): any
	for _, r in H.import_progress:get().results do
		if r.browser == item.browser and r.profile == item.profile then
			return r
		end
	end
	return nil
end

local function profileName(browser: string, id: string): string
	local s = source(browser)
	if s then
		for _, p in s.profiles do
			if p.id == id then
				return s.name .. " · " .. p.name
			end
		end
	end
	return id
end

local function progressRow(item: any): any
	local s = source(item.browser)
	local function current(): any
		local c = H.import_progress:get().current
		return if c and c.browser == item.browser and c.profile == item.profile then c else nil
	end
	local function fraction(): number
		if result(item) then
			return 1
		end
		local c = current()
		return if c and c.total > 0 then c.done / c.total else 0
	end
	return ui.row {
		px = 20,
		py = 16,
		gap = 14,
		items = "center",
		logo(s and s.icon, 32),
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 8,
			ui.row {
				gap = 8,
				ui.text { profileName(item.browser, item.profile), weight = 500, grow = 1, truncate = true },
				ui.text {
					function()
						if result(item) then
							return "Done"
						end
						local c = current()
						if c then
							return (KIND_NAME[c.kind] or c.kind) .. " · " .. short(c.done) .. " of " .. short(c.total)
						end
						return "Waiting"
					end,
					color = function()
						return if result(item) then C.done elseif current() then C.text_secondary else C.text_faint
					end,
					text_size = T.type.small.size,
					tabular = true,
				},
			},
			ui.row {
				gap = 4,
				(function()
					local squares = {}
					for i = 1, 50 do
						table.insert(squares, ui.div {
							w = 8, h = 8, shrink = 0,
							bg = function() return if fraction() >= i / 50 then C.accent else C.track end,
						})
					end
					return table.unpack(squares)
				end)(),
			},
		},
	}
end

local function progressStep(compact: boolean?): any
	local rows = {}
	for _, item in sent:peek() do
		table.insert(rows, progressRow(item))
	end
	return ui.column {
		gap = 20,
		heading("Importing…", "Keep using Kite; this runs in the background. Each profile is ready as soon as its row is done.", compact),
		sourceCard(rows),
		footer(nil, B.button { "Cancel import", tone = "ghost", on_click = function()
			H.act("cancel_import")
		end }),
	}
end

-- ── 5. Done ─────────────────────────────────────────────────────────────────────────────────────────────────────
local function doneRow(r: any): any
	local s = source(r.browser)
	local kp = H.profile(r.kite_profile)
	local note = summary(function(kd: any): number?
		return r.counts[kd.count]
	end)
	if (r.counts.cookies or 0) > 0 then
		note ..= ". Sign-ins are ready in tabs of this profile"
	end
	for _, error in r.errors do
		note ..= ". " .. error
	end
	return K.row {
		lead = logo(s and s.icon, 32),
		title = if kp then kp.name else profileName(r.browser, r.profile),
		note = note,
		control = B.button { "Open profile", size = "sm", on_click = function()
			H.act("new_tab_in_profile", r.kite_profile)
			W.onboarding:set(false)
			W.close()
		end },
	}
end

local function doneStep(compact: boolean?): any
	local results = H.import_progress:peek().results
	local stopped = #results < #sent:peek()
	local rows = {}
	for _, r in results do
		table.insert(rows, doneRow(r))
	end
	return ui.column {
		gap = 20,
		heading(
			if stopped then "Import stopped" else "Your browsers are in Kite",
			if stopped then "These profiles came over before it stopped. Import again for the rest."
				else "Bookmarks, pins and spaces now look like Kite's own, and sites stay signed in.",
			compact
		),
		if #rows > 0 then sourceCard(rows) else K.emptyNote("Nothing came over", "The import stopped before the first profile was done."),
		ui.show(function()
			return H.extensions_restart:get() > 0
		end, function()
			return ui.row {
				gap = 8,
				items = "center",
				color = C.warning,
				Icons.icon("info", 13),
				ui.text { function()
					local n = H.extensions_restart:get()
					return "Restart Kite to enable " .. n .. (if n == 1 then " extension" else " extensions")
				end, text_size = T.type.small.size },
			}
		end),
		footer(nil, B.button { "Import more", tone = "ghost", on_click = W.reset }, B.button { "Done", tone = "primary", on_click = function()
			W.reset()
			W.onboarding:set(false)
			W.close()
		end }),
	}
end

-- The gallery's scenes (over the mock): "browsers", "safari-fda", "profiles", "review", "progress", "done".
function W.scene(name: string)
	local sources = H.import_sources:peek()
	H.mock.import_scene(if name == "progress" or name == "done" then name else "")
	W.chosen:set(if name == "browsers" then {} elseif name == "safari-fda" then { safari = true } else { dia = true, aside = true })
	for _, s in sources do
		for _, p in s.profiles do
			local k = pick(s, p)
			k.on:set(not locked(p))
			k.target:set(if name == "review" and p.id == "Profile 1" then "work" else "new")
			k.open:set(name == "profiles" and s.browser == "dia" and p.id == "Default")
		end
	end
	if name == "progress" or name == "done" then
		sent:set(payload())
	end
	W.step:set(if name == "safari-fda" then "browsers" elseif name == "progress" or name == "done" then "import" else name)
end

-- ── The wizard ──────────────────────────────────────────────────────────────────────────────────────────────────
local function screen(): string
	local step = W.step:get()
	if step == "import" then
		return if H.import_progress:get().running then "progress" else "done"
	end
	return step
end

local BUILD = { browsers = browsersStep, profiles = profilesStep, review = reviewStep, progress = progressStep, done = doneStep }

function W.view(compact: boolean?): any
	return ui.column {
		gap = if compact then 20 else 32,
		on_mount = function()
			H.act("scan_import_sources")
		end,
		stepper(compact),
		ui.presence(screen, function(id: string)
			return BUILD[id](compact)
		end, {
			mode = "wait",
			enter = { opacity = { 0, 1 }, y = { 6, 0 }, duration = M.medium, ease = M.ease.enter },
			exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
		}),
	}
end

-- Settings › Import: a sub-page of General, the wizard under its title.
function W.page(): any
	return K.page("Import", nil, W.view(true))
end

-- The first-run step: a welcome (eyebrow, headline, the browsers found, Continue or start fresh); past the first step,
-- the wizard itself. Its container puts the Light grid behind it.
function W.welcome(): any
	local function ready(): boolean
		for _, s in H.import_sources:get() do
			if W.chosen:get()[s.browser] then
				return true
			end
		end
		return false
	end
	return ui.column {
		w_full = true,
		grow = 1,
		min_h = 0,
		on_mount = function()
			H.act("scan_import_sources")
		end,
		ui.show(function()
			return W.step:get() == "browsers"
		end, function()
			return ui.column {
				grow = 1,
				min_h = 0,
				ui.scroll {
					grow = 1,
					ui.column {
						pl = 80,
						pr = 80,
						pt = 56,
						pb = 16,
						gap = 28,
							ui.text {
								"WELCOME TO KITE",
								color = C.text_muted,
								text_size = 12,
								weight = T.type.caps.weight,
								letter_spacing = 12 * 0.08,
							},
							ui.text {
								"A light browser with an agent that can work on your files.",
								max_w = 880,
								wrap = true,
								font = T.font.display,
								text_size = T.type.hero.size,
								weight = T.type.hero.weight,
								line_height = 76,
								letter_spacing = T.type.hero.size * -0.02,
							},
							ui.text {
								"Bring your tabs, bookmarks and logins from your old browser. Pick one to start.",
								max_w = 560,
								wrap = true,
								color = C.text_muted,
								text_size = 18,
								line_height = 24,
							},
							ui.row {
								gap = 16,
								flex_wrap = "wrap",
								ui.each(H.import_sources, function(s: any) return browserCard(s, true, true) end, { key = function(s: any)
									return s.browser
								end }),
							},
							ui.show(function()
								for _, s in H.import_sources:get() do
									if W.chosen:get()[s.browser] and #s.profiles > 0 and locked(s.profiles[1]) then
										return true
									end
								end
								return false
							end, function()
								return appear { fullDiskNote() }
							end),
					},
				},
				ui.row {
					pl = 80,
					pr = 80,
					pt = 16,
					pb = 32,
					gap = 20,
					shrink = 0,
					items = "center",
					next("Continue", ready, function()
						W.step:set("profiles")
					end),
					B.button { "Start fresh", tone = "ghost", on_click = function()
						W.onboarding:set(false)
					end },
				},
			}
		end, function()
			return ui.scroll { grow = 1, ui.column { pl = 80, pr = 80, pt = 56, pb = 40, W.view() } }
		end),
	}
end

-- The welcome over the Light grid: the onboarding dialog's body and the gallery's.
function W.welcomeScreen(): any
	return ui.column {
		grow = 1,
		w_full = true,
		relative = true,
		overflow = "hidden",
		bg = C.window,
		LightGrid(),
		W.welcome(),
	}
end

-- Opens once, on the first launch.
function W.onboardingDialog(): any
	ui.effect(function()
		if H.live and not onboarded:peek() then
			onboarded:set(true)
			W.reset()
			W.onboarding:set(true)
		end
	end)
	return Dialog {
		open = W.onboarding,
		title = "Welcome to Kite",
		bare = true,
		w = 1040,
		h = 720,
		W.welcomeScreen(),
	}
end

return W
