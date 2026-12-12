--!strict
-- Settings › Models, laid out as Ask's: Loadouts (`kite.loadouts`: named presets of an agent, a model, a reasoning
-- effort and instructions; one can be the default new chats start on), Switching (⌥1..⌥9 in this order, ⌥⇥ cycles)
-- and Background work. A row opens its editor in place; every change saves the whole list (`save_loadouts`).
--   Models.page()
--   Models.edit(i)     opens loadout i's editor (0: a new one)
--   Models.editing     the open editor's index, or nil
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Logos = require("../kit/logos")
local Toast = require("../kit/toast")
local H = require("../host")
local Names = require("./agent/names")
local Loadouts = require("./agent/loadouts")
local General = require("./settings_general")
local AI = require("./settings_ai")
local K = require("./settings_kit")

local C = T.color
local Models = {}

local editing = ui.state("models_editing", nil :: number?)
local form = {
	name = ui.state("models_name", ""),
	agent = ui.state("models_agent", ""),
	model = ui.state("models_model", ""), -- "" = the agent's default
	effort = ui.state("models_effort", ""), -- "" = the agent's default
	instructions = ui.state("models_instructions", ""),
}
Models.editing = editing
local modelOpen = ui.state("models_model_open", false) -- the model select's menu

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
	H.act("refresh_agent_models")
	modelOpen:set(false)
	local l: any = H.loadouts:peek()[i]
	if l == nil then
		local first = H.agents:peek()[1]
		l = { name = "", agent = if first then first.id else "claude-code" }
	end
	form.name:set(l.name)
	form.agent:set(l.agent)
	form.model:set(l.model or "")
	form.effort:set(l.effort or "")
	form.instructions:set(l.instructions or "")
	editing:set(i)
end
Models.edit = edit

local function agentOf(id: string): any
	return H.agent(id) or { id = id, name = id, kind = "acp", models = {} }
end

-- "Claude Code · Opus 5.5 · High", "Codex · Default".
local function describe(l: any): string
	local a = agentOf(l.agent)
	local parts = { Names.name(a), Names.model(l.model, a) }
	if l.effort then
		table.insert(parts, Loadouts.effortLabel(l.effort))
	end
	return table.concat(parts, "  ·  ")
end

local function input(state: any, label: string, placeholder: string, on_enter: () -> ()): any
	return ui.input {
		label = label,
		value = state,
		placeholder = placeholder,
		placeholder_color = C.text_faint,
		w = 300,
		h = 36,
		px = 10,
		rounded = T.radius.md,
		bg = C.elevated,
		border = 1,
		border_color = C.line,
		focus = { border_color = C.accent },
		color = C.text,
		caret_color = C.accent,
		text_size = T.type.small.size + 0.5,
		on_key = function(e: any): boolean?
			if e.key == "Enter" then
				on_enter()
				return true
			end
			return nil
		end,
	}
end

-- A label at the left, the control at the right of it.
local function field(label: string, control: any, top: boolean?): any
	return ui.row {
		w_full = true,
		gap = 12,
		items = if top then "start" else "center",
		ui.text { label, w = 96, shrink = 0, pt = if top then 6 else nil, color = C.text_secondary, text_size = T.type.small.size + 0.5 },
		ui.column { grow = 1, min_w = 0, items = "start", control },
	}
end

local function commit()
	local name = string.match(form.name:peek(), "^%s*(.-)%s*$") or ""
	if name == "" then
		Toast.show("Give the loadout a name")
		return
	end
	local list = copy()
	local i = editing:peek() or 0
	local before: any = list[i] or {}
	local l = {
		name = name,
		agent = form.agent:peek(),
		model = if form.model:peek() == "" then nil else form.model:peek(),
		effort = if form.effort:peek() == "" then nil else form.effort:peek(),
		instructions = form.instructions:peek(),
		default = before.default == true,
	}
	if i == 0 then
		table.insert(list, l)
	else
		list[i] = l
	end
	save(list)
	editing:set(nil)
end

local function agentSelect(): any
	local options: { { any } } = {}
	for _, a in H.agents:peek() do
		table.insert(options, { a.id, Names.name(a) })
	end
	return K.select {
		label = "Loadout agent",
		w = 300,
		value = function()
			return form.agent:get()
		end,
		options = options,
		on_pick = function(id: any)
			form.agent:set(id)
			form.model:set("")
			form.effort:set("")
		end,
	}
end

-- The agent's models (name, its id at the right); a saved model the agent no longer lists gets a warning under it
-- and "Pick another" opens the list.
local function modelSelect(id: string): any
	local a = agentOf(id)
	local options: { { any } } = { { "", "Default" } }
	for _, m in a.models do
		table.insert(options, { m.id, m.name, m.id })
	end
	local function offered(m: string): boolean
		for _, o in options do
			if o[1] == m then
				return true
			end
		end
		return false
	end
	return ui.column {
		gap = 6,
		items = "start",
		K.select {
			label = "Loadout model",
			open = modelOpen,
			w = 360,
			value = function()
				return form.model:get()
			end,
			options = options,
			on_pick = function(m: any)
				form.model:set(m)
				if id == "acp:agy" or not table.find(Loadouts.effortsFor(a, m), form.effort:peek()) then
					form.effort:set("")
				end
			end,
		},
		ui.show(function()
			return not offered(form.model:get())
		end, function()
			return ui.row {
				gap = 8,
				items = "center",
				ui.text {
					function()
						return "Not offered by " .. Names.name(a) .. ": " .. form.model:get()
					end,
					color = C.danger,
					text_size = T.type.small.size + 0.5,
				},
				K.action { label = "Pick another", tone = "ghost", on_click = function()
					modelOpen:set(true)
				end },
			}
		end),
	}
end

local function effortPicker(id: string): any
	local efforts = Loadouts.effortsFor(agentOf(id), form.model:peek())
	if #efforts == 0 then
		return ui.text { "This agent takes no reasoning effort.", color = C.text_muted, text_size = T.type.small.size + 0.5 }
	end
	local options: { { any } } = { { "", "Default" } }
	for _, e in efforts do
		table.insert(options, { e, Loadouts.effortLabel(e) })
	end
	return K.select {
		label = "Reasoning",
		w = 240,
		value = function()
			return form.effort:get()
		end,
		options = options,
		on_pick = function(e: any)
			form.effort:set(e)
		end,
	}
end

-- Under a loadout's row (or the list, for a new one): its fields, then what can be done with it.
local function editor(i: number): any
	local n = #H.loadouts:peek()
	local l: any = H.loadouts:peek()[i]
	local function move(to: number)
		local list = copy()
		list[i], list[to] = list[to], list[i]
		save(list)
		editing:set(to)
	end
	local function setDefault(on: boolean)
		local list = copy()
		for j, x in list do
			x.default = on and j == i
		end
		save(list)
	end
	local actions: { any } = {}
	if l then
		actions = {
			B.icon { icon = "arrow_up", tooltip = "Move up", size = 14, disabled = i == 1, on_click = function()
				move(i - 1)
			end },
			B.icon { icon = "arrow_down", tooltip = "Move down", size = 14, disabled = i == n, on_click = function()
				move(i + 1)
			end },
			K.action { label = if l.default then "Clear default" else "Make default", tone = "ghost", on_click = function()
				setDefault(not l.default)
			end },
			K.action { label = "Duplicate", tone = "ghost", on_click = function()
				local list = copy()
				local dup = table.clone(list[i])
				dup.name ..= " copy"
				dup.default = false
				table.insert(list, i + 1, dup)
				save(list)
				editing:set(nil)
			end },
			K.action { label = "Delete", tone = "danger", on_click = function()
				local list = copy()
				table.remove(list, i)
				save(list)
				editing:set(nil)
				Toast.show("Deleted " .. l.name)
			end },
			K.action { label = "Test in new chat", tone = "ghost", on_click = function()
				H.act("new_chat", { agent = l.agent })
				Loadouts.apply(l)
				AI.close()
			end },
		}
	end
	return ui.column {
		w_full = true,
		pl = 84,
		pr = 20,
		pt = 4,
		pb = 14,
		gap = 10,
		field("Name", input(form.name, "Loadout name", "Opus", commit)),
		-- Rebuild only affected menus when a background probe finishes while the editor is open.
		field("Agent", ui.presence(function()
			local parts = {}
			for _, a in H.agents:get() do
				table.insert(parts, a.id)
			end
			return table.concat(parts, "\31")
		end, agentSelect)),
		field("Model", ui.presence(function()
			local a = agentOf(form.agent:get())
			local parts = { a.id }
			for _, m in a.models do
				table.insert(parts, m.id)
				table.insert(parts, m.name)
			end
			return table.concat(parts, "\31")
		end, function()
			return modelSelect(form.agent:peek())
		end)),
		field("Reasoning", ui.presence(function()
			local levels = Loadouts.effortsFor(agentOf(form.agent:get()), form.model:get())
			return table.concat(levels, "\31")
		end, function()
			return effortPicker(form.agent:peek())
		end)),
		field("Instructions", K.textarea {
			label = "Loadout instructions",
			value = form.instructions,
			placeholder = "Optional. For example: answer in British English.",
			h = 64,
		}, true),
		ui.row {
			w_full = true,
			pt = 4,
			gap = 4,
			items = "center",
			table.unpack(actions),
		},
		ui.row {
			w_full = true,
			gap = 8,
			justify = "end",
			K.action { label = "Cancel", tone = "ghost", on_click = function()
				editing:set(nil)
			end },
			B.button { "Save", tone = "primary", size = "sm", on_click = commit },
		},
	}
end

local function keycap(text: string): any
	return ui.text {
		text,
		px = 7,
		h = 22,
		line_height = 22,
		rounded = T.radius.xs,
		bg = C.inset,
		border = 1,
		border_color = C.line_subtle,
		font = T.font.mono,
		text_size = T.type.mono.size,
		color = C.text,
	}
end

local function row(l: any, i: number): any
	return ui.column {
		w_full = true,
		K.row {
			lead = ui.div {
				w = 28,
				h = 28,
				rounded = T.radius.md,
				items = "center",
				justify = "center",
				bg = C.raised,
				Logos.mark(l.agent, 15),
			},
			title = l.name,
			note = describe(l),
			on_click = function()
				if editing:peek() == i then
					editing:set(nil)
				else
					edit(i)
				end
			end,
			controls = {
				if l.default then K.pill("Default", C.accent_text, C.accent_wash) else nil,
				if i <= 9 then keycap("⌥" .. i) else nil,
				ui.div {
					color = C.text_faint,
					rotate = function()
						return if editing:get() == i then 90 else 0
					end,
					Icons.icon("chevron_right", 14),
				},
			},
		},
		ui.show(function()
			return editing:get() == i
		end, function()
			return editor(i)
		end),
	}
end

local function list(): any
	return ui.presence(function()
		-- Rebuilt when the list changes (rows know their place).
		local parts = {}
		for _, l in H.loadouts:get() do
			local x = l :: any
			table.insert(parts, table.concat({ x.name, x.agent, x.model or "", x.effort or "", x.instructions or "", tostring(x.default) }, "|"))
		end
		return table.concat(parts, ";")
	end, function()
		local all = H.loadouts:peek()
		local rows = {}
		for i, l in all do
			table.insert(rows, row(l, i))
		end
		table.insert(rows, ui.show(function()
			return editing:get() == 0
		end, function()
			return ui.column { w_full = true, pt = 14, editor(0) }
		end))
		if #all == 0 then
			table.insert(rows, K.row {
				title = "No loadouts yet",
				note = "Connect a provider, or add your own with New loadout.",
				control = K.action { label = "Providers", on_click = function()
					General.go("agents")
				end },
			})
		end
		return K.card(rows)
	end)
end

function Models.page(): any
	return K.page(
		"Models",
		"Loadouts are presets of an agent, a model and how hard it reasons. Pick one from the composer's model pill.",
		K.section {
			title = "Loadouts",
			action = ui.row {
				gap = 12,
				items = "center",
				K.hint("Order sets ⌥1–9"),
				K.action { label = "New loadout", icon = "plus", on_click = function()
					edit(0)
				end },
			},
			list(),
		},
		K.section {
			title = "Switching",
			K.card({
				K.row { title = "Switch to a loadout", note = "In the composer, in the order above.", control = keycap("⌥1–9") },
				K.row { title = "Next loadout", note = "Cycles through them.", control = keycap("⌥⇥") },
			}),
		},
		K.section {
			title = "Background work",
			K.card({
				K.toggleRow {
					title = "Delegate sub-tasks to subagents",
					note = "Agents split big tasks across subagents that work in parallel.",
					on = function()
						return (H.capabilities:get() :: any).subagents == true
					end,
					on_change = function(v: boolean)
						H.act("set_capability", { name = "subagents", on = v })
					end,
				},
			}),
		}
	)
end

return Models
