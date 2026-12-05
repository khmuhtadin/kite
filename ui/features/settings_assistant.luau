--!strict
-- Settings › Assistant (what every agent hears first: a name, the language and tone of answers, your instructions;
-- the agent and folder new chats start with) and Settings › Capabilities (what agents may use at all). Contract:
-- "Assistant and capabilities".
--   A.assistant()     the Assistant page
--   A.capabilities()  the Capabilities page
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Menu = require("../kit/menu")
local Field = require("../kit/field")
local Toggle = require("../kit/toggle")
local Segmented = require("../kit/segmented")
local Toast = require("../kit/toast")
local H = require("../host")
local Names = require("./agent/names")
local K = require("./settings_kit")

local C, M = T.color, T.motion
local A = {}

-- A select: the current choice on a quiet button, its options in a menu.
local function select(props: { id: string, label: string, current: () -> string, items: () -> { any }, w: number? }): any
	local open = ui.state(props.id .. "_open", false)
	return Menu.menu {
		id = props.id,
		open = open,
		label = props.label,
		w = props.w or 240,
		anchor = B.pressable {
			h = 30,
			pl = 11,
			pr = 9,
			gap = 7,
			shrink = 0,
			items = "center",
			rounded = T.radius.md,
			bg = C.inset,
			border = 1,
			border_color = C.line_subtle,
			hover = { border_color = C.line },
			role = "button",
			label = props.label,
			text_size = T.type.small.size,
			on_click = function()
				open:set(not open:peek())
			end,
			ui.text { props.current, truncate = true, max_w = 200 },
			ui.div { color = C.text_muted, Icons.icon("chevron_down", 12) },
		},
		build = props.items,
	}
end

local function languageName(code: string): string
	local a = H.assistant:get()
	if code == "system" then
		return "Same as this Mac (" .. a.system_language .. ")"
	end
	for _, l in a.languages do
		if l.code == code then
			return l.name
		end
	end
	return code
end

local function agentName(id: string): string
	if id == "" then
		return "First one found"
	end
	for _, a in H.agents:get() do
		if a.id == id then
			return Names.name(a)
		end
	end
	return id
end

-- Name and instructions are typed: kept here until Save.
local draft = {
	name = ui.state("assistant_name", ""),
	instructions = ui.state("assistant_instructions", ""),
}

function A.assistant(): any
	local a = H.assistant:peek()
	draft.name:set(a.name)
	draft.instructions:set(a.instructions)
	local dirty = ui.computed(function()
		local saved = H.assistant:get()
		return draft.name:get() ~= saved.name or draft.instructions:get() ~= saved.instructions
	end)
	local function save()
		if not dirty:peek() then
			return
		end
		H.act("set_assistant", { name = draft.name:peek(), instructions = draft.instructions:peek() })
		Toast.show("Saved. New chats start with it.", { kind = "success" })
	end
	return K.page(
		"Assistant",
		"What every agent hears before your first message: chats, subagents and automations alike. Chats already running keep what they started with.",
		K.label("Voice"),
		K.card({
			ui.column {
				px = 16,
				py = 16,
				gap = 14,
				Field { label = "Name", value = draft.name, placeholder = "Kite", on_enter = save },
				ui.column {
					gap = 6,
					ui.text { "Instructions for every task", color = C.text_secondary, text_size = T.type.label.size, weight = T.type.label.weight },
					K.textarea {
						label = "Instructions for every task",
						value = draft.instructions,
						placeholder = "Prices in rupiah. I live in Jakarta. Short answers, tables for comparisons.",
						h = 110,
					},
				},
			},
			ui.row {
				px = 16,
				py = 12,
				gap = 8,
				items = "center",
				bg = C.window,
				ui.text {
					"Not a place for passwords or keys: every agent reads this.",
					grow = 1,
					color = C.text_faint,
					text_size = T.type.small.size,
				},
				B.button {
					"Save",
					tone = "primary",
					size = "sm",
					opacity = ui.tween(dirty, { from = 0.4, to = 1, duration = M.fast }),
					on_click = save,
				},
			},
		}),
		K.card({
			K.row {
				lead = K.iconTile("globe"),
				title = "Answers in",
				note = "Unless you write in another language",
				control = select {
					id = "assistant-language",
					label = "Language of answers",
					current = function()
						return languageName(H.assistant:get().language)
					end,
					items = function()
						local current = H.assistant:get().language
						local items = {}
						for _, code in { "system" } do
							table.insert(items, Menu.item { label = languageName(code), checked = current == code, on_click = function()
								H.act("set_assistant", { language = code })
							end })
						end
						table.insert(items, Menu.separator())
						for _, l in H.assistant:get().languages do
							table.insert(items, Menu.item { label = l.name, checked = current == l.code, on_click = function()
								H.act("set_assistant", { language = l.code })
							end })
						end
						return items
					end,
				},
			},
			K.row {
				lead = K.iconTile("sparkle"),
				title = "Tone",
				control = Segmented {
					label = "Tone",
					size = "sm",
					value = function()
						return H.assistant:get().tone
					end,
					options = { { "balanced", "Balanced" }, { "concise", "Concise" }, { "friendly", "Friendly" }, { "formal", "Formal" } },
					on_pick = function(v: any)
						H.act("set_assistant", { tone = v })
					end,
				},
			},
		}),
		K.label("New chats"),
		K.card({
			K.row {
				lead = K.iconTile("compose"),
				title = "Agent",
				note = "The agent a new chat starts with; you can switch in the chat",
				control = select {
					id = "assistant-agent",
					label = "Default agent",
					current = function()
						return agentName(H.assistant:get().default_agent)
					end,
					items = function()
						local current = H.assistant:get().default_agent
						local items = { Menu.item { label = "First one found", checked = current == "", on_click = function()
							H.act("set_assistant", { default_agent = "" })
						end }, Menu.separator() }
						for _, ag in H.agents:get() do
							table.insert(items, Menu.item {
								label = Names.name(ag),
								checked = current == ag.id,
								on_click = function()
									H.act("set_assistant", { default_agent = ag.id })
								end,
							})
						end
						return items
					end,
				},
			},
			K.row {
				lead = K.iconTile("folder"),
				title = "Project folder",
				note = function()
					local f = H.assistant:get().default_folder
					return if f == "" then "~/Kite · chats in a project use its folder" else f
				end,
				mono_note = true,
				control = ui.row {
					gap = 6,
					items = "center",
					ui.show(function()
						return H.assistant:get().default_folder ~= ""
					end, function()
						return B.button { "Reset", tone = "ghost", size = "sm", on_click = function()
							H.act("set_assistant", { default_folder = "" })
						end }
					end),
					B.button { "Choose…", size = "sm", on_click = function()
						H.act("pick_assistant_folder")
					end },
				},
			},
		})
	)
end

-- ── Capabilities ────────────────────────────────────────────────────────────────────────────────────────────────

-- A switch row: `on` reads its state, `set` changes it.
local function capability(icon: string, title: string, note: string, on: () -> boolean, set: (boolean) -> ()): any
	return K.row {
		lead = K.iconTile(icon),
		title = title,
		note = note,
		control = Toggle { label = title, on = on, on_change = set },
	}
end

-- A capability kept in `kite.capabilities`.
local function cap(name: string, icon: string, title: string, note: string): any
	return capability(icon, title, note, function()
		return (H.capabilities:get() :: any)[name] == true
	end, function(v: boolean)
		H.act("set_capability", { name = name, on = v })
	end)
end

function A.capabilities(): any
	return K.page(
		"Capabilities",
		"What agents may use at all. Off, an agent doesn't see the tools; on, the usual approvals still apply.",
		K.label("On the web"),
		K.card({
			cap("browser", "globe", "Browser use", "Open tabs, read pages, click and type in Kite"),
			cap("web", "link", "Web requests", "Call a site's API with your session and read pages without a tab"),
		}),
		K.label("On this Mac"),
		K.card({
			cap("outside_files", "folder", "Files outside projects", "Read and write outside the chat's folder, asking you each time. When off, agents can't"),
			capability("monitor", "Computer use", "Control other apps, asking you for each action", function()
				return H.computer:get().enabled
			end, function(v: boolean)
				H.act("computer_set_enabled", v)
			end),
			capability("bolt", "Notifications", "Tell you when an agent finishes or waits, while Kite is in the background", function()
				return H.notifications:get()
			end, function(v: boolean)
				H.act("set_notifications", v)
			end),
		}),
		K.label("Knowing you"),
		K.card({
			capability("brain", "Memory", "Remember what you tell agents across chats", function()
				return H.memory:get().enabled
			end, function(v: boolean)
				H.act("set_memory_enabled", v)
			end),
			capability("eye", "Context awareness", "Keep what's on screen so agents can find it later", function()
				return H.awareness:get().enabled
			end, function(v: boolean)
				H.act("set_awareness", v)
			end),
		}),
		K.label("Working together"),
		K.card({
			cap("subagents", "layers", "Subagents", "Split big tasks across agents that work in parallel"),
		})
	)
end

return A
