--!strict
-- Settings › Organization › Spaces: each space with its tabs and the profile its new tabs open in
-- (`kite.space_profiles`); rename, re-mark, recolour, delete, and make new ones.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Field = require("../kit/field")
local Toast = require("../kit/toast")
local H = require("../host")
local K = require("./settings_kit")
local Tabtools = require("./tabtools")
local Profiles = require("./profiles")
local contract = require("../host/contract")
type Space = contract.Space

local C = T.color
local P = {}

local function find(id: number): Space?
	for _, s in H.spaces:get() do
		if s.id == id then
			return s
		end
	end
	return nil
end

local function profileOf(id: number): string
	return H.space_profiles:get()[tostring(id)] or "default"
end

local function plural(n: number, word: string): string
	return n .. " " .. word .. (if n == 1 then "" else "s")
end

-- The space's mark on a wash of its colour.
local function mark(id: number): any
	local function space(): Space?
		return find(id)
	end
	return ui.div {
		w = 30,
		h = 30,
		rounded = T.radius.md,
		items = "center",
		justify = "center",
		bg = function()
			local s = space()
			return Tabtools.tint(s and s.color, 0.18)
		end,
		color = function()
			local s = space()
			return Tabtools.tint(s and s.color)
		end,
		ui.presence(function()
			local s = space()
			return if s and table.find(Tabtools.ICONS, s.icon) then s.icon else "circle"
		end, function(icon: string)
			return Icons.icon(icon, 15)
		end),
	}
end

-- The profile picker: rebuilt when profiles come, go or are renamed; hidden while there is only "default".
local function profileSelect(id: number): any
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
		return K.select {
			label = "Profile of space " .. id,
			w = 120,
			value = function()
				return profileOf(id)
			end,
			options = options,
			on_pick = function(profile: string)
				H.act("set_space_profile", { space = id, profile = profile })
			end,
		}
	end)
end

local function iconPicker(id: number): any
	local icons = {}
	for _, icon in Tabtools.ICONS do
		local on = ui.computed(function()
			local s = find(id)
			return s ~= nil and s.icon == icon
		end)
		table.insert(icons, B.pressable {
			w = 28,
			h = 28,
			justify = "center",
			rounded = T.radius.sm,
			label = icon,
			bg = function() return if on:get() then C.selected else C.clear end,
			color = function()
				local s = find(id)
				return if on:get() then Tabtools.tint(s and s.color) else C.text_muted
			end,
			hover = { bg = C.raised },
			on_click = function()
				H.act("edit_space", { id = id, icon = icon })
			end,
			Icons.icon(icon, 14),
		})
	end
	return ui.row { gap = 2, items = "center", flex_wrap = true, table.unpack(icons) }
end

local function spaceRow(s: Space): any
	local id = s.id
	local editing = ui.use_state(false)
	local confirming = ui.use_state(false)
	local draft = ui.use_state(s.name)
	local function current(): Space
		return find(id) or s
	end
	local function rename()
		local text = draft:peek()
		if not string.match(text, "^%s*$") then
			H.act("edit_space", { id = id, name = text })
		end
		editing:set(false)
	end
	return ui.column {
		K.row {
			lead = mark(id),
			title = function()
				return current().name
			end,
			note = function()
				local n = 0
				for _, t in H.tabs:get() do
					if (t :: any).space == id and not (t :: any).pinned then
						n += 1
					end
				end
				local note = plural(n, "tab")
				return if H.space:get() == id then note .. " · Current space" else note
			end,
			control = ui.show(confirming, function()
				return ui.row {
					gap = 6,
					items = "center",
					ui.text { "Delete it and close its tabs?", color = C.danger_text, text_size = T.type.small.size },
					B.button { "Cancel", tone = "ghost", size = "sm", on_click = function()
						confirming:set(false)
					end },
					B.button { "Delete", tone = "danger", size = "sm", on_click = function()
						confirming:set(false)
						local name = current().name
						H.act("delete_space", id)
						Toast.show("Deleted " .. name)
					end },
				}
			end, function()
				return ui.row {
					gap = 4,
					items = "center",
					profileSelect(id),
					B.icon { icon = "pencil", tooltip = "Rename, mark and colour", on_click = function()
						draft:set(current().name)
						editing:set(not editing:peek())
					end },
					ui.show(function()
						return #H.spaces:get() > 1
					end, function()
						return B.icon { icon = "trash", tooltip = "Delete space", on_click = function()
							confirming:set(true)
						end }
					end, function()
						-- Keeps the buttons in line with the other rows'.
						return ui.div { w = T.size.icon_button, shrink = 0 }
					end),
				}
			end),
		},
		ui.show(editing, function()
			return ui.column {
				px = 20,
				pb = 14,
				gap = 12,
				ui.row {
					gap = 12,
					items = "end",
					Field { label = "Name", value = draft, grow = 1, on_enter = rename },
					B.button { "Save", tone = "primary", on_click = rename },
				},
				ui.row {
					gap = 16,
					items = "center",
					iconPicker(id),
					Profiles.swatches(function()
						return current().color
					end, function(color: string)
						H.act("edit_space", { id = id, color = color })
					end),
				},
			}
		end),
	}
end

local function newSpace()
	-- new_space switches to it; Settings stays on the space it was opened from.
	local here = H.space:peek()
	H.act("new_space", { name = "New space" })
	H.act("switch_space", here)
	Toast.show("Made a new space: rename it here", { kind = "success" })
end

function P.page(): any
	return K.page(
		"Spaces",
		"Each space keeps its own tabs, pinned tabs and folders; spaces of the same profile share bookmarks and sign-ins.",
		K.section {
			title = "Spaces",
			action = K.link { label = "New space", icon = "plus", on_click = newSpace },
			K.listCard(H.spaces, spaceRow, function(s: any)
				return s.id
			end),
		},
		K.callout("New tabs in a space open in its profile, with that profile's sign-ins. Make profiles on the Profiles page.")
	)
end

return P
