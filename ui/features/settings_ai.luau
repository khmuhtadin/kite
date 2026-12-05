--!strict
-- Settings › Automations (prompts an agent runs on a schedule; agents' proposals wait for a yes), Skills (enable or
-- disable) and Memory (what agents remember about you: search, add, edit, delete).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Field = require("../kit/field")
local Toggle = require("../kit/toggle")
local Toast = require("../kit/toast")
local Icons = require("../kit/icons")
local H = require("../host")
local Names = require("./agent/names")
local K = require("./settings_kit")

local C, M = T.color, T.motion
local P = {}

-- Set by Settings: closes the dialog (opening a run's chat).
P.close = function() end

-- ── Automations ─────────────────────────────────────────────────────────────────────────────────────────────────
local SCHEDULES = { "every 30 min", "hourly", "daily 08:00", "weekdays 09:30", "mon 10:00" }

local draft = {
	editing = ui.state("auto_editing", nil :: any), -- nil: closed; 0: a new one; else the automation's id
	name = ui.state("auto_name", ""),
	prompt = ui.state("auto_prompt", ""),
	schedule = ui.state("auto_schedule", "daily 08:00"),
	agent = ui.state("auto_agent", "claude-code"),
	cwd = ui.state("auto_cwd", nil :: string?),
	-- "none" | "page_change" | "check"
	trigger = ui.state("auto_trigger", "none"),
	url = ui.state("auto_url", ""),
	selector = ui.state("auto_selector", ""),
	login = ui.state("auto_login", false),
	question = ui.state("auto_question", ""),
}

local function edit(a: any?)
	draft.editing:set(if a then a.id else 0)
	draft.name:set(if a then a.name else "")
	draft.prompt:set(if a then a.prompt else "")
	draft.schedule:set(if a then a.schedule else "daily 08:00")
	draft.agent:set(if a then a.agent else "claude-code")
	draft.cwd:set(if a then a.cwd else nil)
	local t = if a then a.trigger else nil
	draft.trigger:set(if t then t.kind else "none")
	draft.url:set(if t and t.url then t.url else "")
	draft.selector:set(if t and t.selector then t.selector else "")
	draft.login:set(if t and t.login then true else false)
	draft.question:set(if t and t.prompt then t.prompt else "")
end

-- The trigger to save: a table, or false to clear.
local function trigger(): any
	local kind = draft.trigger:peek()
	if kind == "page_change" then
		local sel = draft.selector:peek()
		return { kind = kind, url = draft.url:peek(), selector = if sel == "" then nil else sel, login = draft.login:peek() }
	elseif kind == "check" then
		return { kind = kind, prompt = draft.question:peek() }
	end
	return false
end

local function chip(label: string, on: () -> boolean, pick: () -> (), lead: any?): any
	local active = ui.computed(on)
	return B.pressable {
		press_scale = 0.97,
		h = 28,
		pl = if lead then 4 else 10,
		pr = 10,
		gap = 6,
		rounded = T.radius.pill,
		border = 1,
		border_color = ui.tween(active, { from = C.line_subtle, to = C.accent_line, duration = M.fast }),
		bg = ui.tween(active, { from = C.clear, to = C.accent_wash, duration = M.fast }),
		color = ui.tween(active, { from = C.text_secondary, to = C.accent_text, duration = M.fast }),
		text_size = T.type.small.size,
		weight = 500,
		role = "radio",
		checked = active,
		label = label,
		on_click = pick,
		lead,
		ui.text { label },
	}
end

local function caption(text: string): any
	return ui.text { text, color = C.text_secondary, text_size = T.type.label.size, weight = T.type.label.weight }
end

local function editor(): any
	local schedules = {}
	for _, s in SCHEDULES do
		table.insert(schedules, chip(s, function()
			return draft.schedule:get() == s
		end, function()
			draft.schedule:set(s)
		end))
	end
	return K.card({
		ui.column {
			px = 16,
			py = 16,
			gap = 16,
			ui.text {
				function()
					return if draft.editing:get() == 0 then "New automation" else "Edit automation"
				end,
				font = T.font.display,
				text_size = T.type.title.size + 2,
			},
			Field { label = "Name", value = draft.name, placeholder = "Morning news" },
			ui.column {
				gap = 7,
				caption("Prompt"),
				K.textarea { label = "Prompt", value = draft.prompt, placeholder = "What the agent does each time", h = 84 },
			},
			ui.column {
				gap = 7,
				Field { label = "Schedule", value = draft.schedule, placeholder = "daily 08:00, every 2 hours, or cron 0 8 * * 1-5", mono = true },
				ui.row { gap = 6, flex_wrap = "wrap", table.unpack(schedules) },
			},
			ui.column {
				gap = 7,
				caption("Run when"),
				ui.row {
					gap = 6,
					flex_wrap = "wrap",
					chip("Every time", function()
						return draft.trigger:get() == "none"
					end, function()
						draft.trigger:set("none")
					end),
					chip("A page changes", function()
						return draft.trigger:get() == "page_change"
					end, function()
						draft.trigger:set("page_change")
					end),
					chip("A check says yes", function()
						return draft.trigger:get() == "check"
					end, function()
						draft.trigger:set("check")
					end),
				},
				ui.show(function()
					return draft.trigger:get() == "page_change"
				end, function()
					return ui.column {
						gap = 8,
						Field { label = "Page", value = draft.url, placeholder = "https://shop.example.com/item", mono = true },
						Field { label = "Part of the page (optional)", value = draft.selector, placeholder = "CSS selector, e.g. .price", mono = true },
						ui.row {
							gap = 8,
							items = "center",
							Toggle { label = "Needs sign-in", on = draft.login, on_change = function(v: boolean)
								draft.login:set(v)
							end },
							ui.text { "Needs sign-in: read with your session, in a tab", color = C.text_muted, text_size = T.type.small.size },
						},
					}
				end),
				ui.show(function()
					return draft.trigger:get() == "check"
				end, function()
					return Field { label = "Yes/no question", value = draft.question, placeholder = "Is it Friday after 17:00?" }
				end),
				ui.text { "With a trigger the schedule is how often Kite checks.", color = C.text_faint, text_size = 11.5 },
			},
			ui.column {
				gap = 7,
				caption("Agent"),
				ui.row {
					gap = 6,
					flex_wrap = "wrap",
					ui.each(H.agents, function(a: any)
						return chip(Names.name(a), function()
							return draft.agent:get() == a.id
						end, function()
							draft.agent:set(a.id)
						end, Names.chip(a, 20, C.card))
					end, { key = function(a: any)
						return a.id
					end }),
				},
			},
			ui.column {
				gap = 7,
				caption("Project"),
				ui.row {
					gap = 6,
					flex_wrap = "wrap",
					chip("None (~/Kite)", function()
						return draft.cwd:get() == nil
					end, function()
						draft.cwd:set(nil)
					end),
					ui.each(H.projects, function(p: any)
						return chip(p.name, function()
							return draft.cwd:get() == p.folder
						end, function()
							draft.cwd:set(p.folder)
						end)
					end, { key = function(p: any)
						return p.id
					end }),
				},
			},
		},
		ui.row {
			px = 16,
			py = 12,
			gap = 8,
			justify = "end",
			bg = C.window,
			B.button { "Cancel", tone = "ghost", on_click = function()
				draft.editing:set(nil)
			end },
			B.button { "Save", tone = "primary", on_click = function()
				if draft.name:peek() == "" or draft.prompt:peek() == "" or draft.schedule:peek() == "" then
					Toast.show("Give it a name, a prompt and a schedule", { kind = "error" })
					return
				end
				local arg = {
					name = draft.name:peek(),
					prompt = draft.prompt:peek(),
					schedule = draft.schedule:peek(),
					agent = draft.agent:peek(),
					cwd = draft.cwd:peek(),
					trigger = trigger(),
				}
				local id = draft.editing:peek()
				if id == 0 then
					H.act("create_automation", arg)
				else
					(arg :: any).id = id
					H.act("update_automation", arg)
				end
				draft.editing:set(nil)
				Toast.show("Saved " .. arg.name, { kind = "success" })
			end },
		},
	})
end

local function statusLine(a: any): string
	local parts = {}
	if a.trigger then
		table.insert(parts, if a.trigger.kind == "check" then "When: " .. (a.trigger.prompt or "") else "When " .. (a.trigger.url or "") .. " changes")
	end
	if a.last_status == "running" then
		table.insert(parts, "Running now")
	elseif a.last_run then
		table.insert(parts, "Last run " .. K.ago(a.last_run) .. (if a.last_status == "error" then " (failed)" else ""))
	end
	if a.enabled and a.next_run then
		table.insert(parts, "next " .. K.ago(a.next_run))
	elseif not a.enabled then
		table.insert(parts, "paused")
	end
	return table.concat(parts, "  ·  ")
end

local function automationRow(a: any): any
	local agent = H.agent(a.agent) or { id = a.agent, name = a.agent, kind = "acp", models = {} }
	return ui.row {
		px = 16,
		py = 13,
		gap = 14,
		items = "center",
		opacity = if a.enabled then 1 else 0.7,
		Names.chip(agent, 34, C.card),
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 4,
			ui.row {
				gap = 8,
				items = "center",
				ui.text { a.name, weight = 500, text_size = T.type.label.size + 0.5, truncate = true },
				ui.text {
					a.schedule,
					px = 7,
					h = 20,
					rounded = T.radius.xs,
					bg = C.inset,
					font = T.font.mono,
					text_size = 11,
					color = C.text_secondary,
					shrink = 0,
				},
				if a.last_status == "running" then K.pill("Running", C.working, C.orb_working) else nil,
				if a.last_status == "error" then K.pill("Failed", C.danger_text, C.danger_wash) else nil,
			},
			ui.text { a.prompt, color = C.text_muted, text_size = T.type.small.size, truncate = true },
			ui.text { statusLine(a), color = C.text_faint, text_size = 11.5 },
		},
		if a.last_chat
			then B.icon { icon = "board", tooltip = "Open the last run's chat", size = 15, on_click = function()
				H.act("open_chat", a.last_chat)
				P.close()
			end }
			else nil,
		B.icon { icon = "play", tooltip = "Run now", size = 15, on_click = function()
			H.act("run_automation_now", a.id)
		end },
		B.icon { icon = "pencil", tooltip = "Edit", size = 15, on_click = function()
			edit(a)
		end },
		B.icon { icon = "trash", tooltip = "Delete", size = 15, on_click = function()
			H.act("delete_automation", a.id)
			Toast.show("Deleted " .. a.name)
		end },
		Toggle {
			label = "Enabled",
			on = function()
				return a.enabled
			end,
			on_change = function(on: boolean)
				H.act("pause_automation", { id = a.id, paused = not on })
			end,
		},
	}
end

local function proposalRow(a: any): any
	return ui.column {
		px = 16,
		py = 14,
		gap = 10,
		ui.row {
			gap = 12,
			items = "center",
			K.iconTile("sparkle", C.warning, C.warning_wash),
			ui.column {
				grow = 1,
				min_w = 0,
				gap = 3,
				ui.text { a.name, weight = 500, text_size = T.type.label.size + 0.5 },
				ui.text { "Proposed by " .. Names.name(H.agent(a.agent)) .. "  ·  " .. a.schedule, color = C.text_muted, text_size = T.type.small.size },
			},
			B.button { "Dismiss", tone = "ghost", size = "sm", on_click = function()
				H.act("delete_automation", a.id)
			end },
			B.button { "Confirm", tone = "primary", size = "sm", icon = "check", on_click = function()
				H.act("confirm_automation", a.id)
				Toast.show(a.name .. " starts on its schedule", { kind = "success" })
			end },
		},
		ui.text { a.prompt, ml = 48, color = C.text_secondary, text_size = T.type.small.size, wrap = true, line_height = 18 },
	}
end

local function filtered(proposed: boolean): any
	return ui.computed(function()
		local list = {}
		for _, a in H.automations:get() do
			if a.proposed == proposed then
				table.insert(list, a)
			end
		end
		return list
	end)
end

function P.automations(): any
	local proposals = filtered(true)
	local active = filtered(false)
	return K.page(
		"Automations",
		"Prompts an agent runs on a schedule, in the background. Each run is a chat you can open. Agents can propose one; it waits for your yes.",
		ui.show(function()
			return #proposals:get() > 0
		end, function()
			return ui.column {
				gap = 22,
				K.label("Waiting for you"),
				ui.column {
					rounded = T.radius.lg,
					border = 1,
					border_color = C.warning_line,
					bg = C.card,
					overflow = "hidden",
					ui.each(proposals, proposalRow, { key = function(a: any)
						return a.id
					end }),
				},
			}
		end),
		K.label("Scheduled", ui.show(function()
			return draft.editing:get() == nil
		end, function()
			return B.button { "New automation", tone = "ghost", size = "sm", icon = "plus", on_click = function()
				edit(nil)
			end }
		end)),
		ui.show(function()
			return draft.editing:get() ~= nil
		end, editor),
		ui.show(function()
			return #active:get() > 0
		end, function()
			return K.listCard(active, automationRow, function(a: any)
				return a.id .. tostring(a.enabled) .. tostring(a.last_status) .. a.name .. a.schedule
			end)
		end, function()
			return K.emptyNote("Nothing scheduled", "Make one with New automation, or ask an agent: \"every morning, summarize my inbox\".")
		end)
	)
end

-- ── Skills ──────────────────────────────────────────────────────────────────────────────────────────────────────
local function skillRow(s: { name: string, description: string, enabled: boolean, builtin: boolean }): any
	return K.row {
		lead = K.iconTile("book", if s.enabled then C.accent_text else nil, if s.enabled then C.accent_wash else nil),
		title = s.name,
		note = s.description,
		control = ui.row {
			gap = 10,
			items = "center",
			if s.builtin then K.pill("Built in", C.text_muted, C.raised) else nil,
			Toggle {
				label = s.name,
				on = function()
					return s.enabled
				end,
				on_change = function(on: boolean)
					H.act("set_skill_enabled", { name = s.name, enabled = on })
				end,
			},
		},
	}
end

function P.skills(): any
	return K.page(
		"Skills",
		"Know-how agents load when it fits: how to use Kite's tools, how a site works. They live in ~/Kite/skills as SKILL.md folders; add your own there.",
		ui.show(function()
			return #H.skills:get() > 0
		end, function()
			return K.listCard(H.skills, skillRow, function(s: any)
				return s.name .. tostring(s.enabled)
			end)
		end, function()
			return K.emptyNote("No skills", "Put a folder with a SKILL.md in ~/Kite/skills.")
		end)
	)
end

-- ── Memory ──────────────────────────────────────────────────────────────────────────────────────────────────────
local memo = {
	query = ui.state("memory_query", ""),
	text = ui.state("memory_text", ""),
	tags = ui.state("memory_tags", ""),
	editing = ui.state("memory_editing", 0),
	edit_text = ui.state("memory_edit_text", ""),
	edit_tags = ui.state("memory_edit_tags", ""),
}

local function memoryRow(m: { id: number, text: string, tags: string, created: number }): any
	return ui.show(function()
		return memo.editing:get() == m.id
	end, function()
		return ui.column {
			px = 16,
			py = 14,
			gap = 10,
			K.textarea { label = "Memory", value = memo.edit_text, h = 64 },
			ui.row {
				gap = 8,
				items = "end",
				Field { label = "Tags", value = memo.edit_tags, placeholder = "travel, files", grow = 1 },
				B.button { "Cancel", tone = "ghost", on_click = function()
					memo.editing:set(0)
				end },
				B.button { "Save", tone = "primary", on_click = function()
					H.act("memory_edit", { id = m.id, text = memo.edit_text:peek(), tags = memo.edit_tags:peek() })
					memo.editing:set(0)
				end },
			},
		}
	end, function()
		local tags = {}
		for tag in string.gmatch(m.tags, "[^,%s]+") do
			table.insert(tags, ui.text { "#" .. tag, color = C.accent_text, text_size = T.type.small.size })
		end
		return ui.row {
			px = 16,
			py = 13,
			gap = 12,
			items = "center",
			ui.column {
				grow = 1,
				min_w = 0,
				gap = 5,
				ui.text { m.text, wrap = true, line_height = 20, selectable = true },
				ui.row { gap = 8, items = "center", ui.text { K.ago(m.created), color = C.text_faint, text_size = T.type.small.size }, table.unpack(tags) },
			},
			B.icon { icon = "pencil", tooltip = "Edit", size = 15, on_click = function()
				memo.edit_text:set(m.text)
				memo.edit_tags:set(m.tags)
				memo.editing:set(m.id)
			end },
			B.icon { icon = "trash", tooltip = "Forget", size = 15, on_click = function()
				H.act("memory_delete", m.id)
			end },
		}
	end)
end

local function entries(): any
	return ui.computed(function()
		return H.memory:get().entries
	end)
end

function P.memory(): any
	H.act("memory_list", memo.query:peek())
	local list = entries()
	return K.page(
		"Memory",
		"What agents remember about you across chats, kept on this Mac. Agents add to it as they learn; you can too.",
		ui.row {
			h = 38,
			px = 12,
			gap = 8,
			items = "center",
			rounded = T.radius.md,
			bg = C.inset,
			border = 1,
			border_color = C.line,
			color = C.text_muted,
			Icons.icon("search", 15),
			ui.input {
				label = "Search memory",
				value = memo.query,
				placeholder = "Search memory",
				placeholder_color = C.text_faint,
				grow = 1,
				h_full = true,
				bg = C.clear,
				border = 0,
				color = C.text,
				caret_color = C.accent,
				on_change = function(v: string)
					H.act("memory_list", v)
				end,
			},
		},
		ui.show(function()
			return #list:get() > 0
		end, function()
			return K.listCard(list, memoryRow, function(m: any)
				return m.id .. m.text .. m.tags
			end)
		end, function()
			return K.emptyNote(
				if memo.query:peek() ~= "" then "Nothing matches" else "Nothing remembered yet",
				"Agents save what they learn about you here: where reports go, which seat you like."
			)
		end),
		K.label("Remember something"),
		K.card({
			ui.column {
				px = 16,
				py = 14,
				gap = 10,
				K.textarea { label = "New memory", value = memo.text, placeholder = "I prefer aisle seats on short flights.", h = 64 },
				ui.row {
					gap = 8,
					items = "end",
					Field { label = "Tags", value = memo.tags, placeholder = "travel", grow = 1 },
					B.button { "Add", tone = "primary", icon = "plus", on_click = function()
						if string.match(memo.text:peek(), "^%s*$") then
							return
						end
						H.act("memory_add", { text = memo.text:peek(), tags = memo.tags:peek() })
						memo.text:set("")
						memo.tags:set("")
					end },
				},
			},
		})
	)
end

return P
