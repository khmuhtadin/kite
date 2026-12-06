--!strict
-- Profiles: separate sign-ins side by side (contract "Profiles"). A profile's mark (its initial on its colour) for
-- tab rows and menus, a pill that picks one (the composer, Import), and Settings › Profiles: make, rename, recolour
-- and delete them.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Menu = require("../kit/menu")
local Tip = require("../kit/tooltip")
local Field = require("../kit/field")
local Toast = require("../kit/toast")
local H = require("../host")
local K = require("./settings_kit")
local Tabtools = require("./tabtools")
local contract = require("../host/contract")
type Profile = contract.Profile

local C, M = T.color, T.motion
local P = {}

local function name(id: string?): string
	local p = H.profile(id)
	return if p then p.name else "Default"
end

-- The first character (UTF-8), upper-cased.
local function initial(text: string): string
	return string.upper(string.match(text, "^[%z\1-\127\194-\244][\128-\191]*") or "")
end

-- A profile's initial on a wash of its colour; an imported profile shows its browser's app icon.
function P.mark(profile: () -> string?, size: number?): any
	local s = size or 16
	local function color(): string?
		local p = H.profile(profile())
		return p and p.color
	end
	local function icon(): string?
		local p = H.profile(profile()) :: any
		return p and p.icon
	end
	return ui.show(function()
		return icon() ~= nil
	end, function()
		return ui.image { src = function()
			return icon() or ""
		end, w = s, h = s, shrink = 0 }
	end, function()
		return ui.div {
			w = s,
			h = s,
			shrink = 0,
			rounded = T.radius.pill,
			items = "center",
			justify = "center",
			bg = function()
				return Tabtools.tint(color(), 0.2)
			end,
			ui.text {
				function()
					return initial(name(profile()))
				end,
				color = function()
					return Tabtools.tint(color())
				end,
				text_size = math.floor(s * 0.58 + 0.5),
				weight = 600,
			},
		}
	end)
end

-- One menu item per profile; `current` gets the check.
function P.menuItems(pick: (string) -> (), current: string?): { any }
	local items = {}
	for _, p in H.profiles:peek() do
		table.insert(items, Menu.item {
			label = p.name,
			lead = P.mark(function()
				return p.id
			end, 15),
			checked = if current then current == p.id else nil,
			on_click = function()
				pick(p.id)
			end,
		})
	end
	return items
end

-- A pill naming a profile that opens a menu of them. Hidden while there is only "default".
function P.picker(props: { open: any, current: () -> string, pick: (string) -> (), tooltip: string }): any
	return ui.show(function()
		return #H.profiles:get() > 1
	end, function()
		return Menu.menu {
			open = props.open,
			label = "Profile",
			w = 220,
			anchor = B.pressable(Tip.add({
				h = 26,
				pl = 5,
				pr = 7,
				gap = 5,
				shrink = 0,
				rounded = T.radius.pill,
				bg = C.raised,
				color = C.text_secondary,
				hover = { bg = C.selected, color = C.text },
				role = "button",
				label = function()
					return "Profile: " .. name(props.current())
				end,
				on_click = function()
					props.open:set(not props.open:peek())
				end,
				P.mark(props.current, 16),
				ui.text {
					function()
						return name(props.current())
					end,
					text_size = T.type.small.size,
					truncate = true,
					max_w = 90,
				},
				Icons.icon("chevron_down", 12),
			}, props.tooltip)),
			build = function()
				local items = { Menu.header("PROFILE") }
				for _, item in P.menuItems(props.pick, props.current()) do
					table.insert(items, item)
				end
				return ui.column(items)
			end,
		}
	end)
end

-- Colour dots; the current one ringed (Settings › Spaces uses them too).
function P.swatches(current: () -> string, pick: (string) -> ()): any
	local dots = {}
	for _, color in Tabtools.COLORS do
		local on = ui.computed(function()
			return current() == color
		end)
		table.insert(dots, B.pressable {
			w = 24,
			h = 24,
			justify = "center",
			rounded = T.radius.pill,
			label = color,
			border = 2,
			border_color = ui.tween(on, { from = C.clear, to = C.text, duration = M.fast }),
			on_click = function()
				pick(color)
			end,
			ui.div { w = 14, h = 14, rounded = T.radius.pill, bg = Tabtools.tint(color) },
		})
	end
	return ui.row { gap = 2, items = "center", table.unpack(dots) }
end

local function tabCount(id: string): number
	local n = 0
	for _, t in H.tabs:get() do
		if (t :: any).profile == id then
			n += 1
		end
	end
	return n
end

local function plural(n: number, word: string): string
	return n .. " " .. word .. (if n == 1 then "" else "s")
end

local function profileRow(p: Profile): any
	local editing = ui.use_state(false)
	local confirming = ui.use_state(false)
	local draft = ui.use_state(p.name)
	local function current(): Profile
		return H.profile(p.id) or p
	end
	local function rename()
		local text = draft:peek()
		if not string.match(text, "^%s*$") then
			H.act("edit_profile", { id = p.id, name = text })
		end
		editing:set(false)
	end
	return ui.column {
		K.row {
			lead = P.mark(function()
				return p.id
			end, 30),
			title = function()
				return current().name
			end,
			note = function()
				local n = 0
				for _, s in H.spaces:get() do
					if (H.space_profiles:get()[tostring(s.id)] or "default") == p.id then
						n += 1
					end
				end
				local tabs = plural(tabCount(p.id), "tab") .. " open"
				if n > 0 then
					tabs ..= " · new tabs of " .. plural(n, "space")
				end
				return if p.id == "default" then "Kite's own sign-ins · " .. tabs else tabs
			end,
			control = ui.show(confirming, function()
				return ui.row {
					gap = 6,
					items = "center",
					ui.text { "Delete it and its sign-ins?", color = C.danger_text, text_size = T.type.small.size },
					B.button { "Cancel", tone = "ghost", size = "sm", on_click = function()
						confirming:set(false)
					end },
					B.button { "Delete", tone = "danger", size = "sm", on_click = function()
						confirming:set(false)
						H.act("delete_profile", p.id)
						Toast.show("Deleted " .. current().name)
					end },
				}
			end, function()
				return ui.row {
					gap = 4,
					items = "center",
					B.button { "New Tab", tone = "ghost", size = "sm", icon = "plus", on_click = function()
						H.act("new_tab_in_profile", p.id)
					end },
					B.icon { icon = "pencil", tooltip = "Rename and colour", on_click = function()
						draft:set(current().name)
						editing:set(not editing:peek())
					end },
					if p.id ~= "default"
						then B.icon { icon = "trash", tooltip = "Delete profile", on_click = function()
							confirming:set(true)
						end }
						-- Keeps the buttons in line with the other rows'.
						else ui.div { w = T.size.icon_button, shrink = 0 },
				}
			end),
		},
		ui.show(editing, function()
			return ui.row {
				px = 16,
				pb = 14,
				gap = 12,
				items = "end",
				Field { label = "Name", value = draft, grow = 1, on_enter = rename },
				ui.column {
					gap = 7,
					ui.text { "Colour", color = C.text_secondary, text_size = T.type.label.size, weight = T.type.label.weight },
					ui.div {
						h = T.size.field,
						justify = "center",
						P.swatches(function()
							return current().color
						end, function(color: string)
							H.act("edit_profile", { id = p.id, color = color })
						end),
					},
				},
				B.button { "Save", tone = "primary", on_click = rename },
			}
		end),
	}
end

local function newForm(): any
	local draft = ui.state("profile_new_name", "")
	local color = ui.state("profile_new_color", "blue")
	local function create()
		local text = draft:peek()
		if string.match(text, "^%s*$") then
			return
		end
		H.act("new_profile", { name = text, color = color:peek() })
		Toast.show("Made " .. text .. ": open a tab in it to sign in", { kind = "success" })
		draft:set("")
	end
	return K.card({
		ui.row {
			px = 16,
			py = 14,
			gap = 12,
			items = "end",
			Field { label = "Name", value = draft, placeholder = "Work, IG US…", grow = 1, on_enter = create },
			ui.column {
				gap = 7,
				ui.text { "Colour", color = C.text_secondary, text_size = T.type.label.size, weight = T.type.label.weight },
				ui.div {
					h = T.size.field,
					justify = "center",
					P.swatches(function()
						return color:get()
					end, function(c: string)
						color:set(c)
					end),
				},
			},
			B.button { "Create", tone = "primary", icon = "plus", on_click = create },
		},
	})
end

function P.page(): any
	return K.page(
		"Profiles",
		"Each profile keeps its own sign-ins, cookies and site data, so two accounts of one site stay open side by side. To sign in to a profile, open a tab in it and sign in. A chat's agent browses in the chat's profile, and each space opens new tabs in the profile set in Spaces.",
		K.section {
			title = "Profiles",
			K.listCard(H.profiles, profileRow, function(p: any)
				return p.id
			end),
		},
		K.section { title = "New profile", newForm() },
		K.callout("Private tabs stay apart from every profile, and agents never see them.")
	)
end

return P
