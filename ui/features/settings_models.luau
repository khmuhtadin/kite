--!strict
-- Settings › Models: the loadouts (`kite.loadouts`), named presets of an agent, a model and a reasoning effort that
-- the composer's model pill offers (⌥1..⌥9 in this order, ⌥⇥ cycles). Add, edit, move up or down, delete; every
-- change saves the whole list (`save_loadouts`).
--   Models.page()
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Logos = require("../kit/logos")
local Menu = require("../kit/menu")
local Field = require("../kit/field")
local Toast = require("../kit/toast")
local H = require("../host")
local Names = require("./agent/names")
local Loadouts = require("./agent/loadouts")
local K = require("./settings_kit")

local C = T.color
local Models = {}

-- The form: the loadout being edited (its index; 0 = a new one; nil = closed) and its fields.
local editing = ui.state("models_editing", nil :: number?)
local form = {
	name = ui.state("models_name", ""),
	agent = ui.state("models_agent", ""),
	model = ui.state("models_model", nil :: string?),
	effort = ui.state("models_effort", nil :: string?),
}
Models.editing = editing

local function save(list: { any })
	H.act("save_loadouts", list)
end

local function copy(): { any }
	local out = {}
	for _, l in H.loadouts:peek() do
		table.insert(out, table.clone(l))
	end
	return out
end

local function edit(i: number)
	local l = H.loadouts:peek()[i]
	if l == nil then
		local first = H.agents:peek()[1]
		l = { name = "", agent = if first then first.id else "claude-code", model = nil, effort = nil }
	end
	form.name:set(l.name)
	form.agent:set(l.agent)
	form.model:set(l.model)
	form.effort:set(l.effort)
	editing:set(i)
end

Models.edit = edit

local function efforts(): { string }
	local a = H.agent(form.agent:get()) :: any
	return if a and a.efforts then a.efforts else {}
end

-- "Claude Code · Opus · High".
local function describe(l: any): string
	local parts = { Names.name(H.agent(l.agent) or { id = l.agent, name = l.agent, kind = "acp", models = {} }), Names.model(l.model) }
	if l.effort then
		table.insert(parts, Loadouts.effortLabel(l.effort))
	end
	return table.concat(parts, "  ·  ")
end

local function picker(props: { id: string, label: string, current: () -> any, build: () -> { any } }): any
	local open = ui.state(props.id, false)
	return Menu.menu {
		open = open,
		label = props.label,
		w = 260,
		anchor = B.pressable {
			press_scale = 0.98,
			h = 34,
			px = 10,
			gap = 8,
			min_w = 0,
			w_full = true,
			rounded = T.radius.md,
			bg = C.inset,
			border = 1,
			border_color = C.line,
			hover = { border_color = C.line_strong },
			role = "button",
			label = props.label,
			on_click = function()
				open:set(not open:peek())
			end,
			props.current(),
			ui.div { grow = 1 },
			ui.div { color = C.text_faint, Icons.icon("chevron_down", 13) },
		},
		build = function()
			return ui.column(props.build())
		end,
	}
end

local function agentPicker(): any
	return picker {
		id = "models_agent_open",
		label = "Agent",
		current = function()
			return ui.presence(form.agent, function(id: string)
				return ui.row {
					gap = 8,
					items = "center",
					min_w = 0,
					Logos.mark(id, 15),
					ui.text { Names.name(H.agent(id) or { id = id, name = id, kind = "acp", models = {} }), truncate = true, text_size = T.type.label.size },
				}
			end)
		end,
		build = function()
			local items = {}
			for _, a in H.agents:peek() do
				table.insert(items, Menu.item {
					label = Names.name(a),
					lead = Logos.mark(a.id, 16),
					checked = form.agent:peek() == a.id,
					detail = if a.signed_in == false then "Sign in" else nil,
					on_click = function()
						form.agent:set(a.id)
						form.model:set(nil)
						local list = (a :: any).efforts or {}
						if not table.find(list, form.effort:peek() or "") then
							form.effort:set(nil)
						end
					end,
				})
			end
			return items
		end,
	}
end

local function modelPicker(): any
	return picker {
		id = "models_model_open",
		label = "Model",
		current = function()
			return ui.text {
				function()
					return Names.model(form.model:get())
				end,
				truncate = true,
				text_size = T.type.label.size,
			}
		end,
		build = function()
			local a = H.agent(form.agent:peek())
			local items = { Menu.item { label = "Default", checked = form.model:peek() == nil, on_click = function()
				form.model:set(nil)
			end } }
			for _, m in (if a then a.models else {}) do
				table.insert(items, Menu.item {
					label = Names.model(m),
					detail = if Names.model(m) ~= m then m else nil,
					checked = form.model:peek() == m,
					on_click = function()
						form.model:set(m)
					end,
				})
			end
			return items
		end,
	}
end

local function formCard(): any
	local function commit()
		local name = string.match(form.name:peek(), "^%s*(.-)%s*$") or ""
		if name == "" then
			Toast.show("Give the loadout a name")
			return
		end
		local l = { name = name, agent = form.agent:peek(), model = form.model:peek(), effort = form.effort:peek() }
		local list = copy()
		local i = editing:peek() or 0
		if i == 0 then
			table.insert(list, l)
		else
			list[i] = l
		end
		save(list)
		editing:set(nil)
	end
	return ui.column {
		p = 16,
		gap = 14,
		rounded = T.radius.lg,
		bg = C.card,
		border = 1,
		border_color = C.line,
		Field { label = "Name", value = form.name, placeholder = "Opus", on_enter = commit },
		ui.row {
			gap = 10,
			ui.column { grow = 1, basis = 0, min_w = 0, gap = 7, ui.text { "Agent", color = C.text_secondary, text_size = T.type.label.size, weight = 500 }, agentPicker() },
			ui.column { grow = 1, basis = 0, min_w = 0, gap = 7, ui.text { "Model", color = C.text_secondary, text_size = T.type.label.size, weight = 500 }, modelPicker() },
		},
		ui.show(function()
			return #efforts() > 0
		end, function()
			return ui.column {
				gap = 7,
				ui.row {
					ui.text { "Reasoning", grow = 1, color = C.text_secondary, text_size = T.type.label.size, weight = 500 },
					ui.text {
						function()
							return Loadouts.effortLabel(form.effort:get())
						end,
						color = C.text_muted,
						text_size = T.type.small.size,
					},
				},
				Loadouts.slider {
					value = function()
						return form.effort:get()
					end,
					efforts = efforts,
					on_pick = function(e: string?)
						form.effort:set(e)
					end,
				},
			}
		end),
		ui.row {
			gap = 8,
			justify = "end",
			B.button { "Cancel", tone = "ghost", size = "sm", on_click = function()
				editing:set(nil)
			end },
			B.button { "Save", tone = "primary", size = "sm", on_click = commit },
		},
	}
end

local function row(l: any, i: number, n: number): any
	local function move(to: number)
		local list = copy()
		list[i], list[to] = list[to], list[i]
		save(list)
	end
	return ui.row {
		px = 14,
		py = 11,
		gap = 12,
		items = "center",
		ui.div {
			w = 32,
			h = 32,
			shrink = 0,
			rounded = T.radius.md,
			items = "center",
			justify = "center",
			bg = C.inset,
			border = 1,
			border_color = C.line_subtle,
			Logos.mark(l.agent, 17),
		},
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 3,
			ui.text { l.name, weight = 500, text_size = T.type.label.size + 0.5, truncate = true },
			ui.text { describe(l), color = C.text_muted, text_size = T.type.small.size, truncate = true },
		},
		if i <= 9 then ui.text { "⌥" .. i, shrink = 0, color = C.text_faint, text_size = T.type.small.size, pr = 4 } else nil,
		B.icon { icon = "arrow_up", tooltip = "Move up", size = 14, disabled = i == 1, on_click = function()
			move(i - 1)
		end },
		B.icon { icon = "arrow_down", tooltip = "Move down", size = 14, disabled = i == n, on_click = function()
			move(i + 1)
		end },
		B.icon { icon = "pencil", tooltip = "Edit", size = 14, on_click = function()
			edit(i)
		end },
		B.icon { icon = "trash", tooltip = "Delete", size = 14, on_click = function()
			local list = copy()
			table.remove(list, i)
			save(list)
			if editing:peek() == i then
				editing:set(nil)
			end
			Toast.show("Deleted " .. l.name)
		end },
	}
end

local function list(): any
	return ui.presence(function()
		-- Rebuilt when the list changes (rows know their place).
		local parts = {}
		for _, l in H.loadouts:get() do
			table.insert(parts, l.name .. "|" .. l.agent .. "|" .. (l.model or "") .. "|" .. (l.effort or ""))
		end
		return table.concat(parts, ";")
	end, function()
		local all = H.loadouts:peek()
		if #all == 0 then
			return K.emptyNote("No loadouts yet", "Add one: the composer's model pill then offers it, with ⌥1 to ⌥9.")
		end
		local rows = {}
		for i, l in all do
			table.insert(rows, row(l, i, #all))
		end
		return K.card(rows)
	end)
end

function Models.page(): any
	return K.page(
		"Models",
		"Loadouts are presets of an agent, a model and how hard it reasons. Pick one from the composer's model pill, with ⌥1 to ⌥9, or cycle with ⌥⇥.",
		K.label("Loadouts", B.button { "New loadout", tone = "ghost", size = "sm", icon = "plus", on_click = function()
			edit(0)
		end }),
		list(),
		ui.show(function()
			return editing:get() ~= nil
		end, formCard)
	)
end

return Models
