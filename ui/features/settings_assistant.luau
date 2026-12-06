--!strict
-- Settings › Assistant, laid out as Ask's: the AI switch, then what it governs (the side panel, how chats answer,
-- the instructions every agent hears first, what new chats start with, automations). AI off dims the rest.
-- Settings › Capabilities: what agents may use at all. Contract: "Assistant and capabilities".
--   A.assistant()     the Assistant page
--   A.capabilities()  the Capabilities page
local T = require("../kit/tokens")
local B = require("../kit/button")
local Toast = require("../kit/toast")
local H = require("../host")
local Names = require("./agent/names")
local General = require("./settings_general")
local K = require("./settings_kit")

local C, M = T.color, T.motion
local A = {}

local TONES = {
	{ "balanced", "Balanced", "Plain and complete." },
	{ "concise", "Concise", "Short answers, no preamble." },
	{ "friendly", "Friendly", "Warm and conversational." },
	{ "formal", "Formal", "Professional and precise." },
}

local function toneAbout(): string
	local v = H.assistant:get().tone
	for _, t in TONES do
		if t[1] == v then
			return "How replies read. " .. t[3]
		end
	end
	return "How replies read."
end

local function defaultLoadout(): any
	for _, l in H.loadouts:get() do
		if (l :: any).default then
			return l
		end
	end
	return nil
end

-- "cmd+shift+e" → "⌘⇧E".
local function keycap(keys: string): any
	local out = ""
	for part in string.gmatch(keys, "[^+]+") do
		out ..= if part == "cmd" then "⌘" elseif part == "shift" then "⇧" elseif part == "option" or part == "alt" then "⌥"
			elseif part == "ctrl" then "⌃" else string.upper(part)
	end
	return ui.text {
		out,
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

-- Dims a section while AI is off.
local function gated(node: any): any
	return ui.column {
		w_full = true,
		opacity = ui.tween(
			ui.computed(function()
				return if H.ai_enabled:get() then 1 else 0.4
			end),
			{ duration = M.fast }
		),
		node,
	}
end

-- Name and instructions are typed: the name saves on Enter or leaving the field, the instructions on Save.
local draft = {
	name = ui.state("assistant_name", ""),
	instructions = ui.state("assistant_instructions", ""),
}

local function nameField(): any
	local function commit()
		local v = string.match(draft.name:peek(), "^%s*(.-)%s*$") or ""
		if v ~= H.assistant:peek().name then
			H.act("set_assistant", { name = v })
		end
	end
	return ui.input {
		label = "Name",
		value = draft.name,
		placeholder = "Kite",
		placeholder_color = C.text_faint,
		w = 200,
		h = 28,
		px = 10,
		rounded = T.radius.md,
		bg = C.raised,
		border = 1,
		border_color = C.clear,
		focus = { border_color = C.accent },
		color = C.text,
		caret_color = C.accent,
		text_size = T.type.small.size + 0.5,
		on_blur = commit,
		on_key = function(e: any): boolean?
			if e.key == "Enter" then
				commit()
				return true
			end
			return nil
		end,
	}
end

local function instructionsCard(): any
	local dirty = ui.computed(function()
		return draft.instructions:get() ~= H.assistant:get().instructions
	end)
	local function save()
		if not dirty:peek() then
			return
		end
		H.act("set_assistant", { instructions = draft.instructions:peek() })
		Toast.show("Saved. New chats start with it.", { kind = "success" })
	end
	return K.card({
		ui.column {
			px = 16,
			pt = 14,
			pb = 12,
			gap = 10,
			K.textarea {
				label = "Instructions for every task",
				value = draft.instructions,
				placeholder = "Prices in rupiah. I live in Jakarta. Short answers, tables for comparisons.",
				h = 110,
			},
			ui.row {
				gap = 8,
				items = "center",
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
		},
	})
end

-- The agent new chats start with; a default loadout (Settings › Models) decides it while there is one.
local function agentRow(): any
	return ui.show(function()
		return defaultLoadout() ~= nil
	end, function()
		return K.row {
			title = "Agent",
			note = function()
				local l = defaultLoadout()
				return if l then "New chats start on the default loadout, " .. l.name .. "." else ""
			end,
			control = K.action { label = "Models", on_click = function()
				General.go("models")
			end },
		}
	end, function()
		local options: { { any } } = { { "", "First one found" } }
		for _, ag in H.agents:peek() do
			table.insert(options, { ag.id, Names.name(ag) })
		end
		return K.row {
			title = "Agent",
			note = "The agent a new chat starts with. You can switch in the chat.",
			control = K.select {
				label = "Default agent",
				w = 160,
				value = function()
					return H.assistant:get().default_agent
				end,
				options = options,
				on_pick = function(v: any)
					H.act("set_assistant", { default_agent = v })
				end,
			},
		}
	end)
end

function A.assistant(): any
	local a = H.assistant:peek()
	draft.name:set(a.name)
	draft.instructions:set(a.instructions)
	local tones: { { any } } = {}
	for _, t in TONES do
		table.insert(tones, { t[1], t[2] })
	end
	local languages: { { any } } = { { "system", "Same as this Mac (" .. a.system_language .. ")" } }
	for _, l in a.languages do
		table.insert(languages, { l.code, l.name })
	end
	return K.page(
		"Assistant",
		nil,
		K.card({
			K.toggleRow {
				title = "AI features",
				note = "Off makes Kite a plain browser: no agent starts, automations wait and the MCP server stops.",
				on = function()
					return H.ai_enabled:get()
				end,
				on_change = function(v: boolean)
					H.act("set_ai_enabled", v)
				end,
			},
		}),
		gated(K.section {
			title = "Side panel",
			K.card({
				K.row {
					title = "Open or close",
					control = ui.presence(function()
						return H.shortcuts:get().keys.toggle_panel or "cmd+e"
					end, keycap),
				},
			}),
		}),
		gated(K.section {
			title = "Chats",
			K.card({
				K.row { title = "Name", note = "What agents call themselves.", control = nameField() },
				K.row {
					title = "Writing style",
					note = toneAbout,
					control = K.select {
						label = "Writing style",
						w = 160,
						value = function()
							return H.assistant:get().tone
						end,
						options = tones,
						on_pick = function(v: any)
							H.act("set_assistant", { tone = v })
						end,
					},
				},
				K.row {
					title = "Answers in",
					note = "Unless you write in another language.",
					control = K.select {
						label = "Language of answers",
						w = 200,
						value = function()
							return H.assistant:get().language
						end,
						options = languages,
						on_pick = function(v: any)
							H.act("set_assistant", { language = v })
						end,
					},
				},
			}),
		}),
		gated(K.section {
			title = "Instructions",
			action = K.hint("Chats, subagents and automations hear these first"),
			instructionsCard(),
		}),
		gated(K.section {
			title = "New chats",
			K.card({
				agentRow(),
				K.row {
					title = "Project folder",
					note = function()
						local f = H.assistant:get().default_folder
						return if f == "" then "~/Kite. Chats in a project use its folder." else f
					end,
					mono_note = true,
					control = ui.row {
						gap = 6,
						items = "center",
						ui.show(function()
							return H.assistant:get().default_folder ~= ""
						end, function()
							return K.action { label = "Reset", tone = "ghost", on_click = function()
								H.act("set_assistant", { default_folder = "" })
							end }
						end),
						K.action { label = "Choose…", on_click = function()
							H.act("pick_assistant_folder")
						end },
					},
				},
			}),
		}),
		gated(K.section {
			title = "Automations",
			K.card({
				K.row {
					title = "Automations",
					note = "Tasks that run on a schedule.",
					control = K.action { label = "Open", on_click = function()
						General.go("automations")
					end },
				},
			}),
		})
	)
end

-- ── Capabilities ────────────────────────────────────────────────────────────────────────────────────────────────

-- A capability kept in `kite.capabilities`.
local function cap(name: string, title: string, note: string): any
	return K.toggleRow {
		title = title,
		note = note,
		on = function()
			return (H.capabilities:get() :: any)[name] == true
		end,
		on_change = function(v: boolean)
			H.act("set_capability", { name = name, on = v })
		end,
	}
end

function A.capabilities(): any
	return K.page(
		"Capabilities",
		"What agents may use at all. Off, an agent doesn't see the tools; on, the usual approvals still apply.",
		K.section {
			title = "On the web",
			K.card({
				cap("browser", "Browser use", "Open tabs, read pages, click and type in Kite."),
				cap("web", "Web requests", "Call a site's API with your session and read pages without a tab."),
			}),
		},
		K.section {
			title = "On this Mac",
			K.card({
				cap("outside_files", "Files outside projects", "Read and write outside the chat's folder, asking you each time. Off, agents can't."),
				K.toggleRow {
					title = "Computer use",
					note = "Control other apps, asking you for each action.",
					on = function()
						return H.computer:get().enabled
					end,
					on_change = function(v: boolean)
						H.act("computer_set_enabled", v)
					end,
				},
				K.toggleRow {
					title = "Notifications",
					note = "Tell you when an agent finishes or waits, while Kite is in the background.",
					on = function()
						return H.notifications:get()
					end,
					on_change = function(v: boolean)
						H.act("set_notifications", v)
					end,
				},
			}),
		},
		K.section {
			title = "Knowing you",
			K.card({
				K.toggleRow {
					title = "Memory",
					note = "Remember what you tell agents across chats.",
					on = function()
						return H.memory:get().enabled
					end,
					on_change = function(v: boolean)
						H.act("set_memory_enabled", v)
					end,
				},
				K.toggleRow {
					title = "Context awareness",
					note = "Keep what's on screen so agents can find it later.",
					on = function()
						return H.awareness:get().enabled
					end,
					on_change = function(v: boolean)
						H.act("set_awareness", v)
					end,
				},
			}),
		},
		K.section {
			title = "Working together",
			K.card({
				cap("subagents", "Subagents", "Split big tasks across agents that work in parallel."),
			}),
		}
	)
end

return A
