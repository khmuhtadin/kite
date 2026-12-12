--!strict
-- Settings › Extensions: a profile's extensions (`kite.extensions`), each with its switch for that profile, its
-- options and remove; then where more come from (the Chrome Web Store, another browser, the extensions folder).
local T = require("../kit/tokens")
local B = require("../kit/button")
local H = require("../host")
local K = require("./settings_kit")
local contract = require("../host/contract")
type Extension = contract.Extension

local C = T.color
local P = {}

local STORE = "https://chromewebstore.google.com/"
-- Browsers whose installed extensions Kite can copy (Chromium profiles).
local IMPORTABLE = { chrome = true, arc = true, aside = true, ask = true, brave = true, dia = true, comet = true,
	helium = true, vivaldi = true, edge = true }

-- The profile shown: the active tab's until another is picked here.
local picked = ui.state("settings_extensions_profile", nil :: string?)
local function profile(): string
	local p = picked:get()
	if p and H.profile(p) then
		return p
	end
	local t = H.active()
	return if t then t.profile else "default"
end

local function live(id: string): Extension?
	for _, e in H.extensions:get() do
		if e.id == id then
			return e
		end
	end
	return nil
end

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

local function icon(e: Extension): any
	if e.icon then
		return ui.div { w = 32, h = 32, rounded = T.radius.md, items = "center", justify = "center", bg = C.raised,
			ui.image { src = e.icon, w = 18, h = 18 } }
	end
	return ui.div {
		w = 32,
		h = 32,
		rounded = T.radius.md,
		items = "center",
		justify = "center",
		bg = C.raised,
		ui.text { string.upper(string.sub(e.name, 1, 1)), text_size = 13, weight = 600, color = C.text_secondary },
	}
end

local function row(e: Extension): any
	local function on(): boolean
		local r = live(e.id)
		return r ~= nil and r.profiles[profile()] == true
	end
	local controls: { any } = {}
	local options = e.options
	if options then
		table.insert(controls, B.icon { icon = "gear", tooltip = "Options", on_click = function()
			H.act("extension_options", { id = e.id, profile = profile() })
			ui.state("settings_open", false):set(false)
		end })
	end
	table.insert(controls, B.icon { icon = "trash", tooltip = "Remove from this profile", on_click = function()
		H.act("extension_remove", { id = e.id, profile = profile() })
	end })
	table.insert(controls, K.switch {
		label = "Turn " .. e.name .. " on",
		on = on,
		on_change = function()
			H.act("extension_toggle", { id = e.id, profile = profile() })
		end,
	})
	return K.row {
		py = 10,
		lead = icon(e),
		title = e.name,
		note = function()
			local r = live(e.id) or e
			return if r.loaded then "Version " .. r.version else "Version " .. r.version .. " · loads when Kite restarts"
		end,
		controls = controls,
	}
end

local function countOn(): string
	local n, all = 0, 0
	for _, e in mine:get() do
		all += 1
		if e.profiles[profile()] == true then
			n += 1
		end
	end
	return n .. " of " .. all .. " on"
end

-- The profile picker, while there is more than "default".
local function profileRow(): any
	return ui.presence(function()
		local parts = {}
		for _, p in H.profiles:get() do
			table.insert(parts, p.id .. "\0" .. p.name)
		end
		return table.concat(parts, "\1")
	end, function()
		local list = H.profiles:peek()
		if #list < 2 then
			return ui.div {}
		end
		local options = {}
		for _, p in list do
			table.insert(options, { p.id, p.name })
		end
		return K.card({
			K.row {
				title = "Profile",
				note = "Extensions are per profile. These are the ones this profile has.",
				control = K.select { label = "Extensions profile", w = 140, value = profile, options = options, on_pick = function(id: string)
					picked:set(id)
				end },
			},
		})
	end, { w_full = true })
end

local function importRow(): any
	local sources = ui.computed(function(): { any }
		local list = {}
		for _, b in H.browsers:get() do
			if IMPORTABLE[b.id] then
				table.insert(list, b)
			end
		end
		return list
	end)
	return ui.row {
			px = 20,
			py = 12,
			gap = 12,
			items = "center",
			ui.column {
				grow = 1,
				basis = 0,
				min_w = 0,
				gap = 2,
				ui.text { "Import from a browser", text_size = T.type.body.size, weight = 600 },
				ui.text {
					"Copies its extensions into this profile. They load when Kite restarts.",
					color = C.text_muted,
					text_size = T.type.small.size + 0.5,
					wrap = true,
					line_height = 17,
				},
			},
			ui.show(function()
				return #sources:get() > 0
			end, function()
				return ui.each(sources, function(b: any): any
					return B.button { b.name, size = "sm", on_click = function()
						H.act("extensions_import", { from = b.id, profile = profile() })
					end }
				end, { key = function(b: any)
					return b.id
				end, direction = "row", gap = 6, flex_wrap = true })
			end, function()
				return ui.text { "No other Chromium browser found on this Mac.", color = C.text_faint, text_size = T.type.small.size + 0.5 }
			end),
		}
end

function P.page(): any
	return K.page(
		"Extensions",
		"Chrome extensions, turned on and off per profile. Kite shows an extension's popup over the page.",
		profileRow(),
		K.section {
			title = "Installed",
			action = K.hint(countOn),
			ui.show(function()
				return #mine:get() == 0
			end, function()
				return K.emptyNote("No extensions yet", "Add them from the Chrome Web Store, import another browser's, or put an unpacked extension's folder in the extensions folder.")
			end, function()
				return K.listCard(mine, row, function(e: any)
					return e.id
				end)
			end),
			ui.presence(function()
				return H.extensions_restart:get()
			end, function()
				local n = H.extensions_restart:peek()
				if n == 0 then
					return ui.div {}
				end
				return K.callout("Restart Kite to load " .. n .. (if n == 1 then " extension." else " extensions."), "warning")
			end, { w_full = true }),
		},
		K.section {
			title = "Add extensions",
			K.card({
				K.row {
					title = "Chrome Web Store",
					note = "Find extensions and add them in a tab.",
					control = K.action { label = "Open", on_click = function()
						H.act("new_tab", STORE)
						ui.state("settings_open", false):set(false)
					end },
				},
				importRow(),
				K.row {
					title = "Extensions folder",
					note = "Put an unpacked extension's folder here. It loads when Kite starts.",
					control = K.action { label = "Show in Finder", on_click = function()
						H.act("extensions_reveal")
					end },
				},
			}),
		}
	)
end

return P
