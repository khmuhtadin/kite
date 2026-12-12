--!strict
-- The page popup from the site controls in the sidebar's omnibox (contract "Sidebar"): the page's actions (copy link, share, a
-- screenshot, reader mode), the extensions (each opens its popup; + the Chrome Web Store; Manage turns them on and
-- off, removes and imports them), Developer tools, and the site's security and permissions.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Popover = require("../kit/popover")
local Tip = require("../kit/tooltip")
local Toggle = require("../kit/toggle")
local Toast = require("../kit/toast")
local H = require("../host")
local Tabtools = require("./tabtools")
local contract = require("../host/contract")
type Extension = contract.Extension

local C, S, M = T.color, T.size, T.motion
local X = {}

X.open = ui.state("extensions_open", false)
-- "main" or "manage".
X.view = ui.state("extensions_view", "main")
local permissionsShown = ui.state("extensions_permissions", false)

local STORE = "https://chromewebstore.google.com/"
-- Browsers whose installed extensions Kite can copy (Chromium profiles).
local IMPORTABLE = { chrome = true, arc = true, aside = true, ask = true, brave = true, dia = true, comet = true,
	helium = true, vivaldi = true, edge = true }

local function close()
	X.open:set(false)
end

-- Extensions are per profile: the popup shows the active tab's profile's.
local function profile(): string
	local t = H.active()
	return if t then t.profile else "default"
end

local function isOn(e: Extension): boolean
	return e.profiles[profile()] == true
end

-- The profile's extensions (on or off).
local mine = ui.computed(function(): { Extension }
	local p = profile()
	local list = {}
	for _, e in H.extensions:get() do
		if e.profiles[p] ~= nil then
			table.insert(list, e)
		end
	end
	return list
end)

-- "Restart Kite to enable N extensions" after the accent mark, while some wait for a restart.
local function restartNote(): any
	return ui.show(function()
		return H.extensions_restart:get() > 0
	end, function()
		return ui.row {
			gap = 8,
			items = "center",
			Tabtools.mark(C.accent),
			ui.text {
				function()
					local n = H.extensions_restart:get()
					return "Restart Kite to enable " .. n .. (if n == 1 then " extension" else " extensions")
				end,
				color = C.text_muted,
				text_size = T.type.small.size,
			},
		}
	end)
end

local function activeUrl(): string?
	local t = H.active()
	return if t and string.match(t.url, "^https?://") then t.url else nil
end

-- One of the four page actions: a wide tile with its icon.
local function action(icon: string, label: string, run: () -> ()): any
	-- A fixed width, four across the popover: a node with a tooltip doesn't grow.
	return B.pressable(Tip.add({
		w = 72,
		h = 44,
		justify = "center",
		rounded = T.radius.md,
		bg = C.field,
		color = C.text_muted,
		hover = { bg = C.glass_hover, color = C.text },
		on_click = run,
		Icons.icon(icon, 16),
	}, label))
end

local function actions(): any
	return ui.row {
		gap = 6,
		action("link", "Copy link", function()
			local url = activeUrl()
			if url then
				ui.clipboard.write(url)
				Toast.show("Link copied", { kind = "success" })
			end
			close()
		end),
		action("share", "Share", function()
			close()
			H.act("share_page")
		end),
		action("camera", "Screenshot of the page", function()
			close()
			H.act("screenshot_page")
		end),
		action("reader", "Reader mode", function()
			close()
			H.act("reader_mode")
		end),
	}
end

-- An extension's icon, else its initial.
local function extIcon(e: Extension, size: number): any
	if e.icon then
		return ui.image { src = e.icon, w = size, h = size }
	end
	return ui.div {
		w = size,
		h = size,
		rounded = T.radius.xs,
		items = "center",
		justify = "center",
		bg = C.selected,
		ui.text { string.upper(string.sub(e.name, 1, 1)), text_size = math.floor(size * 0.6), weight = 600 },
	}
end

local function tile(props: { [string]: any }): any
	props.w = 52
	props.h = 44
	props.justify = "center"
	props.rounded = T.radius.md
	props.bg = C.field
	props.color = C.text_muted
	props.hover = { bg = C.glass_hover, color = C.text }
	return B.pressable(props)
end

-- A section's eyebrow, and what goes at its end.
local function sectionHead(title: string, extra: any?): any
	return ui.row {
		h = 22,
		items = "center",
		Tabtools.caps(string.upper(title), { grow = 1 }),
		extra,
	}
end

local function grid(): any
	-- The enabled extensions, then "+" (id "+": the Chrome Web Store).
	local tiles = ui.computed(function(): { any }
		local list = {}
		for _, e in mine:get() do
			if isOn(e) then
				table.insert(list, e)
			end
		end
		table.insert(list, { id = "+" })
		return list
	end)
	return ui.column {
		gap = 8,
		sectionHead("Extensions", B.pressable {
			press_scale = 1,
			h = 22,
			px = 6,
			mr = -6,
			rounded = T.radius.xs,
			color = C.text_muted,
			hover = { color = C.text, bg = C.field },
			text_size = T.type.small.size,
			on_click = function()
				X.view:set("manage")
			end,
			ui.text { "Manage" },
		}),
		restartNote(),
		ui.each(tiles, function(e: any): any
			if e.id == "+" then
				return tile(Tip.add({
					on_click = function()
						close()
						H.act("new_tab", STORE)
					end,
					Icons.icon("plus", 17),
				}, "Chrome Web Store"))
			end
			return tile(Tip.add({
				on_click = function()
					close()
					H.act("extension_open", e.id)
				end,
				extIcon(e, 22),
			}, e.name))
		end, { key = function(e: any)
			return e.id .. (e.icon or "")
		end, direction = "row", gap = 6, flex_wrap = true }),
	}
end

local function devtools(): any
	return B.pressable {
		press_scale = 1,
		-- The hover fill reaches 8 past the row's content, so the content stays on the panel's margin.
		h = 48,
		mx = -8,
		px = 8,
		gap = 10,
		rounded = T.radius.md,
		hover = { bg = C.raised },
		label = "Developer tools",
		on_click = function()
			close()
			H.act("open_devtools")
		end,
		ui.div {
			w = 28,
			h = 28,
			rounded = T.radius.md,
			items = "center",
			justify = "center",
			bg = C.field,
			color = C.text_muted,
			Icons.icon("code", 16),
		},
		ui.column {
			gap = 2,
			ui.text { "Developer tools", weight = 600 },
			ui.text {
				function()
					local i = H.site_info:get()
					return if i and i.devtools then "Open" else "Closed"
				end,
				color = C.text_muted,
				text_size = T.type.small.size,
			},
		},
	}
end

local SECURITY = {
	secure = { "lock", "Secure", "The connection to this site is encrypted." },
	insecure = { "warning", "Not secure", "This site sends what you type in plain text." },
	["local"] = { "file", "Local page", "A page on this Mac or in an extension." },
}
local PERMISSION_ICONS = { camera = "video", microphone = "mic", location = "location", notifications = "bell" }
-- The site's rows: every kind, its saved answer (`kite.site_permissions`) or "ask".
local KINDS = { { "camera", "Camera" }, { "microphone", "Microphone" }, { "location", "Location" }, { "notifications", "Notifications" } }
local VALUES = { allow = "Allowed", block = "Blocked", ask = "Ask" }

local function permissions(): any
	return ui.show(permissionsShown, function()
		return ui.column {
			gap = 2,
			ui.text {
				function()
					local i = H.site_info:get()
					return SECURITY[if i then i.security else "local"][3]
				end,
				color = C.text_muted,
				text_size = T.type.small.size,
				wrap = true,
				pb = 4,
			},
			ui.each(ui.computed(function()
				local i = H.site_info:get()
				local saved = H.site_permissions:get()
				local rows = {}
				for _, k in KINDS do
					local value = "ask"
					for _, sp in saved do
						if i and sp.site == i.host and sp.kind == k[1] then
							value = if sp.allow then "allow" else "block"
						end
					end
					table.insert(rows, { kind = k[1], label = k[2], value = value, site = if i then i.host else "" })
				end
				return rows
			end), function(p: any): any
				return ui.row {
					h = 36,
					gap = 10,
					items = "center",
					ui.div { color = C.text_muted, Icons.icon(PERMISSION_ICONS[p.kind] or "info", 16) },
					ui.text { p.label, grow = 1 },
					ui.text {
						VALUES[p.value] or p.value,
						color = if p.value == "allow" then C.accent_text elseif p.value == "block" then C.danger_text else C.text_muted,
						text_size = T.type.small.size,
					},
					if p.value ~= "ask"
						then B.button { "Reset", tone = "ghost", size = "sm", h = 24, on_click = function()
							H.act("reset_site_permission", { site = p.site, kind = p.kind })
						end }
						else nil,
				}
			end, { key = function(p: any)
				return p.kind .. p.value
			end }),
		}
	end)
end

local function siteRow(): any
	return ui.row {
		items = "center",
		B.pressable {
			press_scale = 1,
			h = 32,
			px = 12,
			gap = 8,
			rounded = T.radius.md,
			bg = C.field,
			color = function()
				local i = H.site_info:get()
				return if i and i.security == "insecure" then C.danger_text else C.text
			end,
			hover = { bg = C.glass_hover },
			label = "Site security and permissions",
			expanded = permissionsShown,
			on_click = function()
				permissionsShown:set(not permissionsShown:peek())
			end,
			ui.switch(function()
				local i = H.site_info:get()
				return if i then i.security else "local"
			end, {
				secure = function()
					return Icons.icon("lock", 14)
				end,
				insecure = function()
					return Icons.icon("warning", 14)
				end,
				["local"] = function()
					return Icons.icon("file", 14)
				end,
			}),
			ui.text { function()
				local i = H.site_info:get()
				return SECURITY[if i then i.security else "local"][2]
			end, text_size = T.type.note.size, weight = 600 },
		},
		ui.div { grow = 1 },
		ui.text {
			function()
				local i = H.site_info:get()
				return if i then i.host else ""
			end,
			color = C.text_muted,
			text_size = T.type.small.size,
			truncate = true,
			max_w = 150,
		},
	}
end

local function main(): any
	return ui.column {
		gap = 12,
		actions(),
		grid(),
		ui.column { gap = 2, sectionHead("This page"), devtools() },
		ui.div { h = 1, bg = C.line },
		siteRow(),
		permissions(),
	}
end

local function manageRow(e: Extension): any
	return ui.row {
		h = 44,
		gap = 10,
		items = "center",
		ui.div { opacity = if isOn(e) then 1 else 0.6, extIcon(e, 20) },
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 1,
			ui.text { e.name, truncate = true, weight = 600, color = if isOn(e) then C.text else C.text_muted },
			ui.text { "Version " .. e.version, color = C.text_muted, text_size = T.type.small.size },
		},
		if e.options
			then B.icon { icon = "gear", tooltip = "Options", size = 14, on_click = function()
				close()
				H.act("extension_options", e.id)
			end }
			else nil,
		B.icon { icon = "trash", tooltip = "Remove", size = 14, on_click = function()
			H.act("extension_remove", e.id)
		end },
		Toggle { label = "Turn " .. e.name .. " on", on = function()
			return isOn(e)
		end, on_change = function()
			H.act("extension_toggle", e.id)
		end },
	}
end

local function manage(): any
	local sources = ui.computed(function(): { any }
		local list = {}
		for _, b in H.browsers:get() do
			if IMPORTABLE[b.id] then
				table.insert(list, b)
			end
		end
		return list
	end)
	return ui.column {
		gap = 10,
		ui.row {
			h = 20,
			items = "center",
			gap = 5,
			ui.div { ml = -5, B.icon { icon = "arrow_left", tooltip = "Back", size = 16, on_click = function()
				X.view:set("main")
			end } },
			ui.text { "Extensions", grow = 1, text_size = T.type.title.size, weight = T.type.title.weight },
			B.pressable(Tip.add({
				press_scale = 1,
				h = 22,
				px = 6,
				mr = -6,
				rounded = T.radius.xs,
				color = C.text_muted,
				hover = { color = C.text, bg = C.field },
				text_size = T.type.small.size,
				on_click = function()
					H.act("extensions_reveal")
				end,
				ui.text { "Show folder" },
			}, "Show the extensions folder")),
		},
		ui.show(function()
			return #mine:get() == 0
		end, function()
			return ui.text {
				"No extensions yet. Import the ones another browser has, or put an unpacked extension's folder in the extensions folder.",
				color = C.text_muted,
				text_size = T.type.small.size,
				wrap = true,
			}
		end, function()
			return ui.scroll {
				max_h = 260,
				ui.each(mine, manageRow, { key = function(e: Extension)
					return e.id .. tostring(isOn(e))
				end, gap = 10 }),
			}
		end),
		restartNote(),
		ui.show(function()
			return #sources:get() > 0
		end, function()
			return ui.column {
				gap = 4,
				sectionHead("Import from"),
				ui.each(sources, function(b: any): any
					return B.button { b.name, size = "sm", on_click = function()
						H.act("extensions_import", { from = b.id })
					end }
				end, { key = function(b: any)
					return b.id
				end, direction = "row", gap = 6, flex_wrap = true }),
			}
		end),
		ui.div { h = 1, bg = C.line },
		B.button { "Chrome Web Store", icon = "plus", on_click = function()
			close()
			H.act("new_tab", STORE)
		end },
		ui.text {
			"Extensions are per profile: these are this tab's profile's. New ones load when Kite starts. Kite shows an extension's popup over the page.",
			color = C.text_muted,
			text_size = T.type.small.size,
			wrap = true,
		},
	}
end

function X.toggle()
	local opening = not X.open:peek()
	if opening then
		X.view:set("main")
		H.act("site_info")
	end
	X.open:set(opening)
end

-- The button and its popover; `anchor` in the button's place (the omnibox's site controls).
function X.button(anchor: any?): any
	-- A popup belongs to the page it opened over: another tab closes it, as in Chrome.
	local shown: number? = nil
	ui.effect(function()
		local t = H.active()
		local id = if t then t.id else nil
		if shown ~= nil and id ~= shown then
			-- Not here: this runs inside the tab model's own change.
			ui.after(1, function()
				local p = H.peek:peek() :: any
				if p ~= nil and p.popup ~= nil then
					H.act("close_peek")
				end
			end)
		end
		shown = id
	end)
	return Popover {
		items = "stretch",
		open = X.open,
		label = "Page and extensions",
		w = 340,
		p = 16,
		gap = 0,
		placement = { side = "bottom", align = "start", offset = 8 },
		anchor = anchor or B.icon { icon = "sliders", tooltip = "Page and extensions", size = 15, on_click = X.toggle },
		build = function()
			return ui.switch(X.view, { main = main, manage = manage })
		end,
	}
end

return X
