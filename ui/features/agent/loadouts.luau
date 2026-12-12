--!strict
-- The composer's model pill and its popover: the loadouts (⌥1..⌥9, ⌥⇥ cycles), "Models ›" to search
-- every agent's models, and the reasoning slider for agents that take an effort. A loadout is an agent, a model and
-- an effort under a name (`kite.loadouts`, edited in Settings › Models).
--   Loadouts.pill()            the pill with its popover (the open chat's loadout, else its model and effort; the
--                              tooltip names the model the agent runs, `model_used`)
--   Loadouts.slider(props)     the reasoning bar { value = () -> string?, efforts = () -> {string}, on_pick }
--   Loadouts.commands()        ⌥1..⌥9 and ⌥⇥
--   Loadouts.open              the popover's state
--   Loadouts.view              what it shows: "loadouts" | "models"
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Logos = require("../../kit/logos")
local Popover = require("../../kit/popover")
local Menu = require("../../kit/menu")
local Tip = require("../../kit/tooltip")
local H = require("../../host")
local Names = require("./names")

local C, M = T.color, T.motion
local Loadouts = {}

Loadouts.open = ui.state("loadouts_open", false)
local view = ui.state("loadouts_view", "loadouts") -- "loadouts" | "models"
Loadouts.view = view
local query = ui.state("loadouts_query", "")

local EFFORT_LABEL: { [string]: string } = { low = "Low", medium = "Medium", high = "High", xhigh = "Extra High", max = "Max", ultra = "Ultra" }
Loadouts.EFFORT_LABEL = EFFORT_LABEL

function Loadouts.effortLabel(e: string?): string
	return if e then EFFORT_LABEL[e] or e else "Default"
end

-- The open chat's agent, model and effort (tracked, unless `peek`); no chat: the first agent's defaults.
local function current(peek: boolean?): (string?, string?, string?)
	local chat = (if peek then H.chat:peek() else H.chat:get()) :: any
	if chat then
		return chat.agent, chat.model, chat.effort
	end
	local first = (if peek then H.agents:peek() else H.agents:get())[1]
	return if first then first.id else nil, nil, nil
end

-- Both picker and editor must use the selected model's levels, not always the default's.
function Loadouts.effortsFor(a: any, model: string?): { string }
	if not a then
		return {}
	end
	if model and model ~= "" and a.efforts_by_model then
		return a.efforts_by_model[model] or {}
	end
	return a.efforts or {}
end

local function efforts(): { string }
	local agent, model = current()
	return Loadouts.effortsFor(H.agent(agent), model)
end

-- The index of the loadout the open chat runs with (tracked, unless `peek`), or nil.
function Loadouts.index(peek: boolean?): number?
	local agent, model, effort = current(peek)
	for i, l in (if peek then H.loadouts:peek() else H.loadouts:get()) do
		if l.agent == agent and l.model == model and l.effort == effort then
			return i
		end
	end
	return nil
end

function Loadouts.apply(l: any)
	H.act("set_chat_model", { agent = l.agent, model = l.model, effort = l.effort })
end

-- ⌥⇥: the next loadout after the current one.
function Loadouts.cycle()
	local list = H.loadouts:peek()
	if #list == 0 then
		return
	end
	local i = Loadouts.index(true) or 0
	Loadouts.apply(list[i % #list + 1])
end

function Loadouts.commands()
	for i = 1, 9 do
		ui.command { id = "loadout_" .. i, title = "Loadout " .. i, menu = "Agent", key = "alt+" .. i, run = function()
			local l = H.loadouts:peek()[i]
			if l and H.panel:peek() then
				Loadouts.apply(l)
			end
		end }
	end
	ui.command { id = "loadout_next", title = "Next Loadout", menu = "Agent", key = "alt+tab", run = function()
		if H.panel:peek() then
			Loadouts.cycle()
		end
	end }
end

-- What the pill says: the loadout's name, else the model ("Opus 5.5", "GPT-5 Codex") or the agent's name.
local function pillName(): string
	local i = Loadouts.index()
	if i then
		return H.loadouts:get()[i].name
	end
	local agent, model = current()
	if model then
		return Names.model(model, H.agent(agent))
	end
	return Names.name(H.agent(agent))
end

-- The pill's tooltip: the model the agent says it runs (`model_used`), when it said.
local function pillTip(): string
	local chat = H.chat:get() :: any
	if chat and chat.model_used then
		return "Running " .. chat.model_used
	end
	return "Model and reasoning"
end

local function caps(text: string, right: any?): any
	return ui.row {
		px = 10,
		pt = 8,
		pb = 8,
		items = "center",
		ui.text { text, grow = 1, color = C.text, text_size = 12, weight = T.type.label.weight },
		right,
	}
end

-- A row of the popover: lead, label, a muted detail (beside it, or under it as `sub`), something at the right; `on` is
-- the selected fill inside an accent stroke.
local function row(props: { lead: any, label: string, detail: string?, sub: string?, right: any?, on: boolean?, on_click: () -> () }): any
	local label = ui.text { props.label, shrink = 1, min_w = 0, truncate = true, text_size = T.type.label.size, weight = T.type.label.weight }
	if props.sub then
		label = ui.column {
			shrink = 1,
			min_w = 0,
			label,
			ui.text { props.sub, min_w = 0, truncate = true, color = C.text_muted, font = T.font.mono, text_size = 11 },
		}
	end
	return B.pressable {
		press_scale = 1,
		w_full = true,
		h = if props.sub then 44 else 36,
		px = 10,
		gap = 10,
		min_w = 0,
		rounded = T.radius.md,
		role = "option",
		label = props.label,
		checked = props.on,
		bg = if props.on then C.selected else nil,
		border = 1.5,
		border_color = if props.on then C.accent else C.clear,
		hover = { bg = C.raised },
		focus = { bg = C.raised },
		focusable = true,
		on_click = props.on_click,
		props.lead,
		label,
		if props.detail then ui.text { props.detail, shrink = 2, min_w = 0, truncate = true, color = C.text_muted, text_size = 13 } else nil,
		ui.div { grow = 1 },
		props.right,
	}
end

local function tile(agent: string?): any
	return ui.div { w = 16, h = 16, shrink = 0, items = "center", justify = "center", Logos.mark(agent, 16) }
end

-- The reasoning slider: one bar, magenta from the left up to the chosen effort (the i-th of n fills i/n; none
-- chosen, the agent's default: nothing) and a tick per step. A click jumps, a drag snaps to the nearest effort,
-- ←/→ step.
Loadouts.slider = ui.component(function(props: { value: () -> string?, efforts: () -> { string }, on_pick: (string?) -> () }): any
	local track = ui.ref()
	local hot = ui.use_state(false)
	local dragging = false

	-- The chosen effort's place in the list (0: none).
	local function at(): number
		return table.find(props.efforts(), props.value() or "") or 0
	end

	local function pick(i: number)
		local list = props.efforts()
		local e = list[math.clamp(i, 1, #list)]
		if e and e ~= props.value() then
			props.on_pick(e)
		end
	end

	local function pickAt(e: any)
		local el = track:peek()
		if el and el.width and el.width > 0 then
			pick(math.floor((e.x - el.x) / el.width * #props.efforts() + 0.5))
		end
	end

	local ticks = ui.computed(function()
		local list = {}
		for k = 1, #props.efforts() - 1 do
			table.insert(list, k)
		end
		return list
	end)

	return ui.div {
		ref = track,
		relative = true,
		w_full = true,
		h = 30,
		rounded = T.radius.xs,
		bg = C.inset,
		border = 1,
		border_color = C.line,
		overflow = "hidden",
		cursor = "pointer",
		focusable = true,
		focus = { outline = 2, outline_color = C.accent, outline_offset = 1 },
		role = "slider",
		label = "Reasoning",
		min = 0,
		max = 1,
		value = ui.computed(function()
			local n = #props.efforts()
			return if n > 0 then at() / n else 0
		end),
		value_text = function()
			return Loadouts.effortLabel(props.value())
		end,
		on_hover = function(inside: boolean)
			hot:set(inside)
		end,
		on_press = function(e: any)
			dragging = true
			pickAt(e)
		end,
		on_pointer_move = function(e: any)
			if dragging then
				pickAt(e)
			end
		end,
		on_release = function()
			dragging = false
		end,
		on_key = function(e: any)
			if e.key == "ArrowLeft" or e.key == "ArrowRight" then
				pick(at() + (if e.key == "ArrowLeft" then -1 else 1))
				return true
			end
			return false
		end,
		ui.each(ticks, function(k: number)
			return ui.div {
				absolute = true,
				top = 11,
				w = 1,
				h = 8,
				bg = C.line_strong,
				hidden = function()
					return k <= at()
				end,
				left = function()
					return string.format("%.2f%%", k / #props.efforts() * 100)
				end,
			}
		end, { absolute = true, left = 0, top = 0, right = 0, bottom = 0 }),
		ui.div {
			absolute = true,
			left = 0,
			top = 0,
			bottom = 0,
			bg = ui.tween(hot, { from = C.accent, to = C.accent_hover, duration = M.fast }),
			w = function()
				local n = #props.efforts()
				return string.format("%.2f%%", if n > 0 then at() / n * 100 else 0)
			end,
		},
	}
end)

local function reasoning(): any
	return ui.show(function()
		return #efforts() > 0
	end, function()
		return ui.column {
			pt = 4,
			gap = 10,
			ui.div { h = 1, mb = 6, bg = C.line },
			ui.row {
				px = 8,
				items = "center",
				ui.text { "REASONING", grow = 1, color = C.text_muted, text_size = T.type.caps.size, weight = T.type.caps.weight, letter_spacing = T.type.caps.size * 0.08 },
				ui.text {
					function()
						local _, _, effort = current()
						return Loadouts.effortLabel(effort)
					end,
					text_size = 13,
					weight = T.type.label.weight,
					color = C.text,
				},
			},
			Loadouts.slider {
				value = function()
					local _, _, effort = current()
					return effort
				end,
				efforts = efforts,
				on_pick = function(e: string?)
					H.act("set_effort", e)
				end,
			},
		}
	end)
end

-- Set by the panel: opens Settings at a page.
Loadouts.openSettings = function(_page: string?) end

local function loadoutsView(): any
	local items = {
		caps("Loadouts · ⌥⇥ cycles", B.pressable(Tip.add({
			h = 20,
			px = 6,
			rounded = T.radius.xs,
			color = C.text,
			hover = { bg = C.raised },
			role = "button",
			on_click = function()
				Loadouts.open:set(false)
				Loadouts.openSettings("models")
			end,
			ui.text { "Edit", text_size = 12, weight = T.type.label.weight },
		}, "Settings › Models"))),
	}
	local list = H.loadouts:peek()
	if #list == 0 then
		table.insert(items, ui.text {
			"No loadouts yet. Make them in Settings › Models.",
			px = 10,
			py = 6,
			wrap = true,
			color = C.text_muted,
			text_size = 13,
		})
	end
	local here = Loadouts.index(true)
	for i, l in list do
		table.insert(items, row {
			lead = tile(l.agent),
			label = l.name,
			detail = if l.effort then Loadouts.effortLabel(l.effort) else nil,
			right = if i <= 9 then ui.text { "⌥" .. i, color = C.text_muted, text_size = 12, shrink = 0 } else nil,
			on = i == here,
			on_click = function()
				Loadouts.open:set(false)
				Loadouts.apply(l)
			end,
		})
	end
	table.insert(items, row {
		lead = ui.div { w = 16, items = "center", color = C.text_muted, Icons.icon("search", 14) },
		label = "Models",
		right = ui.div { color = C.text_muted, Icons.icon("chevron_right", 12) },
		on_click = function()
			query:set("")
			view:set("models")
		end,
	})
	table.insert(items, reasoning())
	items.w = 250
	return ui.column(items)
end

-- Every agent's models (its name, its id under it), filtered by what was typed; an agent that lists none is one
-- "Default" row.
local function modelsView(): any
	local field = ui.ref()
	local function pick(r: any)
		Loadouts.open:set(false)
		local agent, _, effort = current(true)
		-- An Antigravity variant already encodes its level; never inherit a contradictory override.
		if r.agent ~= agent or r.agent == "acp:agy" or not table.find(Loadouts.effortsFor(H.agent(r.agent), r.model), effort or "") then
			effort = nil
		end
		H.act("set_chat_model", { agent = r.agent, model = r.model, effort = effort })
	end
	local rows = ui.computed(function(): { any }
		local q = string.lower(query:get())
		local agent, model = current(true)
		local out = {}
		for _, a in H.agents:get() do
			if a.signed_in ~= false then
				local models: { { id: string?, name: string } } = if #a.models > 0 then a.models :: any else { { id = nil, name = "Default" } }
				local head = false
				for _, m in models do
					local hay = string.lower(Names.name(a) .. " " .. m.name .. " " .. (m.id or ""))
					if q == "" or string.find(hay, q, 1, true) then
						if not head then
							table.insert(out, { head = Names.name(a), key = "h:" .. a.id })
							head = true
						end
						table.insert(out, { agent = a.id, model = m.id, label = m.name, on = a.id == agent and m.id == model, key = a.id .. ":" .. (m.id or "") })
					end
				end
			end
		end
		return out
	end)
	return ui.column {
		w = 250,
		ui.row {
			pb = 6,
			gap = 4,
			items = "center",
			B.icon { icon = "back", tooltip = "Loadouts", size = 15, on_click = function()
				view:set("loadouts")
			end },
			ui.input {
				ref = field,
				label = "Search models",
				value = query,
				placeholder = "Search models",
				placeholder_color = C.text_muted,
				grow = 1,
				h = 32,
				px = 10,
				rounded = T.radius.sm,
				bg = C.inset,
				border = 1,
				border_color = C.line,
				focus = { border_color = C.accent },
				color = C.text,
				caret_color = C.accent,
				text_size = T.type.label.size,
				on_mount = function()
					ui.after(30, function()
						local el = field:get()
						if el then
							el:focus()
						end
					end)
				end,
				on_key = function(e: any)
					if e.key == "Escape" then
						view:set("loadouts")
						return true
					elseif e.key == "Enter" then
						for _, r in rows:peek() do
							if r.agent then
								pick(r)
								return true
							end
						end
					end
					return false
				end,
			},
		},
		ui.scroll {
			max_h = 300,
			w = 250,
			ui.column {
				gap = 0,
				min_w = 0,
				ui.show(function()
					return #rows:get() == 0
				end, function()
					return ui.text { "Nothing matches", px = 10, py = 8, color = C.text_muted, text_size = 13 }
				end),
				ui.each(rows, function(r: any)
					if r.head then
						return Menu.header(string.upper(r.head))
					end
					return row {
						lead = tile(r.agent),
						label = r.label,
						sub = r.model,
						on = r.on,
						right = if r.on then ui.div { w = 8, h = 8, shrink = 0, bg = C.accent } else nil,
						on_click = function()
							pick(r)
						end,
					}
				end, {
					key = function(r: any)
						return r.key
					end,
				}),
			},
		},
	}
end

function Loadouts.pill(): any
	ui.effect(function()
		if Loadouts.open:get() then
			H.act("refresh_agent_models")
		else
			view:set("loadouts")
		end
	end)
	return Popover {
		open = Loadouts.open,
		label = "Loadouts",
		w = 264,
		placement = { side = "top", align = "end", offset = 8 },
		anchor = B.pressable({
			h = 28,
			px = 6,
			gap = 6,
			min_w = 0,
			shrink = 1,
			rounded = T.radius.md,
			hover = { bg = C.raised },
			role = "button",
			label = "Model",
			tooltip = Tip.card(pillTip, "⌥⇥"),
			tooltip_delay = M.tooltip_delay,
			on_click = function()
				Loadouts.open:set(not Loadouts.open:peek())
			end,
			ui.presence(function()
				local agent = current()
				return agent or ""
			end, function(agent: string)
				return Logos.mark(agent, 12)
			end, { shrink = 0 }),
			ui.text { pillName, shrink = 1, min_w = 0, truncate = true, text_size = 13, weight = T.type.label.weight, color = C.text },
			ui.show(function()
				local _, _, effort = current()
				return effort ~= nil
			end, function()
				return ui.text {
					function()
						local _, _, effort = current()
						return Loadouts.effortLabel(effort)
					end,
					shrink = 0,
					color = C.text_muted,
					text_size = 13,
				}
			end),
		}),
		build = function()
			return ui.presence(view, function(v: string)
				return if v == "models" then modelsView() else loadoutsView()
			end, {
				mode = "wait",
				w_full = true,
				enter = { opacity = { 0, 1 }, duration = M.base, ease = M.ease.out },
				exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
			})
		end,
	}
end

return Loadouts
