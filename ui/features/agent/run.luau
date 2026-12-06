--!strict
-- The agent's run in the transcript, as one line: its orb, what it does now and for how long ("Opened google.com ·
-- 44s"); open, its steps one per line with an icon by kind ("Asked you" for a question), each opening to its input
-- and output, what it said on the way, and under a subagents step the subagents it started, each with the step it is
-- on (the same data as features/subagents). A run is the tool calls in a row and the text between them; the reply
-- after the last call is a message of its own. The transcript starts with the chat's day.
--   Run.ids          the transcript's rows: "day", then message ids, a run as "r<its first message's id>"
--   Run.view(key)    the row of a string key (the day or a run)
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Orb = require("../../kit/orb")
local Logos = require("../../kit/logos")
local elapsed = require("../../kit/elapsed")
local H = require("../../host")
local Sub = require("../subagents")

local C, M = T.color, T.motion
local Run = {}

local ICON: { [string]: string } = {
	read = "reader", search = "search", browse = "globe", code = "code", edit = "pencil", question = "question",
	subagents = "branch", other = "bolt",
}

local function kind(m: any): string
	return m.kind or "other"
end

local function messages(): { any }
	local chat = H.chat:get()
	return if chat then chat.messages else {}
end

-- Text the agent said between two calls of one run (not its reply after the last one).
local function between(list: { any }, i: number): boolean
	local m = list[i]
	if m.role ~= "assistant" or m.streaming or (m.blocks and #m.blocks > 0) then
		return false
	end
	for j = i + 1, #list do
		local r = list[j].role
		if r == "tool" then
			return true
		elseif r ~= "assistant" then
			return false
		end
	end
	return false
end

local function inRun(list: { any }, i: number): boolean
	return list[i].role == "tool" or between(list, i)
end

-- The run starting at message `first`: its messages, and whether it is the chat's last run.
local function members(first: number): ({ any }, boolean)
	local list = messages()
	local out, at = {}, nil
	for i, m in list do
		if m.id == first then
			at = i
		end
	end
	if not at then
		return out, false
	end
	local i = at :: number
	while i <= #list and inRun(list, i) do
		table.insert(out, list[i])
		i += 1
	end
	for j = i, #list do
		if list[j].role == "tool" then
			return out, false
		end
	end
	return out, true
end

Run.ids = ui.computed(function(): { any }
	local list = messages()
	local ids: { any } = {}
	if #list > 0 then
		table.insert(ids, "day")
	end
	local inside = false
	for i, m in list do
		if inRun(list, i) then
			if not inside then
				table.insert(ids, "r" .. m.id)
			end
			inside = true
		else
			inside = false
			table.insert(ids, m.id)
		end
	end
	return ids
end)

-- "Sunday, 6 December": the day the chat started.
local function day(): string
	local chat = H.chat:get()
	local t = os.time()
	for _, c in H.chats:get() do
		if chat and c.id == chat.id then
			t = c.updated
		end
	end
	local text = os.date("%A, %d %B", t) :: string
	return (string.gsub(text, " 0(%d)", " %1"))
end

-- The ticking clock of live runs (the text updates; nothing rebuilds).
local clock = ui.state("run_clock", ui.now())

local function chevron(open: any): any
	local ref = ui.ref()
	ui.effect(function()
		local o = open:get()
		if ref:get() then
			anime.animate(ref, { rotate = if o then 0 else -90, duration = M.base, ease = M.ease.out })
		end
	end)
	return ui.div { ref = ref, shrink = 0, color = C.text_faint, Icons.icon("chevron_down", 13) }
end

local function reveal(child: any): any
	local ref = ui.ref()
	return ui.column {
		ref = ref,
		on_mount = function()
			if not M.reduced then
				anime.animate(ref, { opacity = { 0, 1 }, y = { -4, 0 }, duration = M.medium, ease = M.ease.enter })
			end
		end,
		child,
	}
end

-- One step: its icon and what it did; a click opens its input and output.
local function step(m: any): any
	local open = ui.use_state(false)
	local k = kind(m)
	local asked = k == "question"
	return ui.column {
		B.pressable {
			press_scale = 1,
			h = 28,
			px = 6,
			mx = -6,
			gap = 9,
			rounded = T.radius.sm,
			color = if asked then C.accent_text else C.text_muted,
			hover = { bg = C.raised, color = if asked then C.accent_hover else C.text_secondary },
			role = "button",
			label = if asked then "Asked you" else Sub.step((m.tool or "") .. " " .. m.text),
			on_click = function()
				open:set(not open:peek())
			end,
			Icons.icon(ICON[k] or "bolt", 14),
			ui.text {
				if asked then "Asked you" else Sub.step((m.tool or "") .. " " .. m.text),
				shrink = 1,
				min_w = 0,
				truncate = true,
				text_size = T.type.label.size,
			},
			ui.div { shrink = 0, color = C.text_faint, Icons.icon("chevron_right", 12) },
			ui.div { grow = 1 },
		},
		ui.show(open, function()
			return reveal(ui.column {
				ml = 23,
				mt = 2,
				mb = 6,
				px = 12,
				py = 10,
				rounded = T.radius.md,
				bg = C.inset,
				border = 1,
				border_color = C.line_subtle,
				selectable = true,
				ui.text {
					function()
						local list = messages()
						for _, x in list do
							if x.id == m.id then
								return x.detail or "(no detail)"
							end
						end
						return ""
					end,
					wrap = true,
					font = T.font.mono,
					text_size = T.type.mono.size,
					line_height = 19,
					color = C.text_secondary,
				},
			})
		end),
	}
end

-- What the agent said between two steps: a dot and the text.
local function said(m: any): any
	return ui.row {
		gap = 9,
		py = 4,
		items = "start",
		ui.div { w = 14, h = 18, shrink = 0, items = "center", justify = "center", ui.div { w = 4, h = 4, rounded = 2, bg = C.text_faint } },
		ui.markdown_view {
			m.text,
			grow = 1,
			basis = 0,
			min_w = 0,
			gap = 8,
			text_size = T.type.label.size,
			line_height = 20,
			color = C.text_secondary,
			breaks = false,
		},
	}
end

local function live(c: any): boolean
	return c.status == "working" or c.status == "waiting"
end

-- One subagent under the step that started it: its logo, title and a chevron (a click opens its chat), the step it is
-- on (or how it ended) under them, and on the right how it is doing and how long it ran (live while it runs).
local function child(c: any, depth: number): any
	return B.pressable {
		press_scale = 1,
		pl = 6 + depth * 14,
		pr = 6,
		py = 4,
		gap = 8,
		items = "start",
		rounded = T.radius.sm,
		hover = { bg = C.raised },
		role = "button",
		label = "Open " .. c.title .. " (" .. (if c.status == "waiting" then "needs you" elseif c.status == "error" then "failed" else c.status) .. ")",
		on_click = function()
			H.act("open_chat", c.id)
		end,
		ui.div { mt = 2, shrink = 0, Logos.mark(c.agent, 12) },
		ui.column {
			grow = 1,
			basis = 0,
			min_w = 0,
			gap = 2,
			ui.row {
				gap = 6,
				items = "center",
				min_w = 0,
				ui.text { c.title, shrink = 1, min_w = 0, truncate = true, text_size = T.type.small.size, color = C.text_secondary },
				ui.div { shrink = 0, color = C.text_faint, Icons.icon("chevron_right", 11) },
			},
			ui.row {
				gap = 6,
				min_w = 0,
				items = "center",
				color = if c.status == "error" then C.danger_text elseif c.status == "waiting" then C.waiting else C.text_muted,
				ui.div { shrink = 0, Icons.icon("return_arrow", 11) },
				ui.text {
					function()
						local cur = Sub.current(c)
						return if cur.status == "waiting" then "Waiting for your approval"
							elseif cur.status == "working" then (if cur.step then Sub.step(cur.step) else "Starting")
							elseif cur.status == "cancelled" then "Cancelled"
							else cur.summary or (if cur.step then Sub.step(cur.step) else "Done")
					end,
					truncate = true,
					min_w = 0,
					text_size = T.type.small.size,
				},
			},
		},
		ui.row {
			h = 18,
			shrink = 0,
			gap = 6,
			items = "center",
			Sub.mark(c.status),
			ui.text {
				function()
					return Sub.ran(Sub.current(c))
				end,
				w = 44,
				align = "right",
				tabular = true,
				text_size = T.type.small.size,
				color = C.text_faint,
			},
		},
	}
end

-- The step that started subagents: "Running 3 subagents  0 of 3 done" and their run time; open, each one's line.
-- The strip over the composer jumps here (Sub.jump): it opens and scrolls into view.
local function subagents(): any
	local open = ui.use_state(true)
	local ref = ui.ref()
	Sub.anchor = ref
	Sub.tick()
	local seen = Sub.jump:peek()
	ui.effect(function()
		local j = Sub.jump:get()
		if j ~= seen then
			seen = j
			open:set(true)
		end
	end)
	return ui.column {
		ref = ref,
		ui.switch(Sub.signature, {}, function()
			local items = Sub.flat()
			local done, running = 0, false
			for _, it in items do
				if it.c.status == "done" then
					done += 1
				end
				running = running or live(it.c)
			end
			local rows = {}
			for _, it in items do
				table.insert(rows, child(it.c, it.depth))
			end
			return ui.column {
				B.pressable {
					press_scale = 1,
					h = 28,
					px = 6,
					mx = -6,
					gap = 9,
					rounded = T.radius.sm,
					color = C.text_secondary,
					hover = { bg = C.raised, color = C.text },
					role = "button",
					label = "Subagents",
					expanded = open,
					on_click = function()
						open:set(not open:peek())
					end,
					ui.div { shrink = 0, color = C.accent_text, Icons.icon("branch", 14) },
					ui.text {
						(if running then "Running " else "Ran ") .. #items .. (if #items == 1 then " subagent" else " subagents"),
						shrink = 0,
						text_size = T.type.label.size,
						weight = 500,
					},
					ui.text { done .. " of " .. #items .. " done", shrink = 0, tabular = true, color = C.text_faint, text_size = T.type.small.size },
					chevron(open),
					ui.div { grow = 1 },
					ui.text { Sub.total, shrink = 0, tabular = true, color = C.text_muted, text_size = T.type.small.size },
				},
				ui.show(open, function()
					return reveal(ui.column { ml = 4, pl = 9, gap = 1, border_sides = { 0, 0, 0, 1 }, border_color = C.line_subtle, table.unpack(rows) })
				end),
			}
		end),
	}
end

-- The last step that started subagents (the one their lines go under).
local function lastStart(): number?
	local id = nil
	for _, m in messages() do
		if m.role == "tool" and string.match(m.tool or "", "agents_start$") then
			id = m.id
		end
	end
	return id
end

local function line(m: any): any
	if m.role == "assistant" then
		return said(m)
	elseif m.tool == "Agent" or m.tool == "Task" then
		-- Claude Code's own subagent: its calls inside (features/subagents).
		return ui.column { py = 4, Sub.native(m.id) }
	elseif string.match(m.tool or "", "agents_start$") then
		-- The last start gets its subagents' lines once they exist.
		return ui.switch(function()
			local chat = H.chat:get() :: any
			return if m.id == lastStart() and chat and chat.children and #chat.children > 0 then "group" else "step"
		end, { group = subagents }, function()
			return step(m)
		end)
	end
	return step(m)
end

-- Whether the run starting at `first` holds the last subagents step.
local function holdsStart(first: number): boolean
	local id = lastStart()
	for _, m in members(first) do
		if m.id == id then
			return true
		end
	end
	return false
end

local function run(first: number): any
	local _, last = members(first)
	-- Open: the chat's last run, or the one with the subagents step while one of them runs.
	local working = false
	for _, it in Sub.flat() do
		working = working or live(it.c)
	end
	local open = ui.use_state(last or (working and holdsStart(first)))
	local seen = Sub.jump:peek()
	ui.effect(function()
		local j = Sub.jump:get()
		if j ~= seen then
			seen = j
			if holdsStart(first) then
				open:set(true)
			end
		end
	end)
	-- Live: the chat's last run while its agent works or waits.
	local function active(): boolean
		local chat = H.chat:get() :: any
		local _, isLast = members(first)
		return isLast and chat ~= nil and (chat.status == "working" or chat.status == "waiting")
	end
	if last then
		ui.every(1000, function()
			if active() then
				clock:set(ui.now())
			end
		end)
	end
	local function headline(): string
		local chat = H.chat:get() :: any
		if active() and chat.question then
			return "Question for you"
		end
		local list = members(first)
		if active() then
			local now = chat.run and chat.run.activity or ""
			if now == "" then
				local m = list[#list]
				now = if m and m.role == "tool" then (m.tool or "") .. " " .. m.text else "Thinking"
			end
			return Sub.step(now)
		end
		local n = 0
		for _, m in list do
			if m.role == "tool" then
				n += 1
			end
		end
		return if n == 1 then "1 step" else n .. " steps"
	end
	local function took(): string
		local chat = H.chat:get() :: any
		local r = chat and chat.run
		local _, isLast = members(first)
		if not r or not isLast then
			return ""
		end
		local stop = if active() then math.max(clock:get(), r.started_at) else r.ended_at or r.started_at
		return "· " .. elapsed(stop - r.started_at)
	end
	return ui.column {
		gap = 2,
		B.pressable {
			press_scale = 1,
			h = 30,
			px = 6,
			mx = -6,
			gap = 9,
			rounded = T.radius.sm,
			hover = { bg = C.raised },
			role = "button",
			label = headline,
			expanded = open,
			on_click = function()
				open:set(not open:peek())
			end,
			Orb {
				status = function()
					local chat = H.chat:get() :: any
					return if not active() then "idle" elseif chat.question then "question" else "working"
				end,
				size = 16,
			},
			ui.text { headline, shrink = 1, min_w = 0, truncate = true, text_size = T.type.label.size, weight = 500, color = C.text },
			ui.div { grow = 1 },
			ui.text { took, shrink = 0, tabular = true, text_size = T.type.small.size, color = C.text_muted },
			chevron(open),
		},
		ui.show(open, function()
			return reveal(ui.each(ui.computed(function(): { number }
				local ids = {}
				for _, m in members(first) do
					table.insert(ids, m.id)
				end
				return ids
			end), function(id: number)
				for _, m in members(first) do
					if m.id == id then
						return line(m)
					end
				end
				return ui.div {}
			end, {
				key = function(id: number)
					return id
				end,
				gap = 0,
				enter = { opacity = { 0, 1 }, y = { -3, 0 }, duration = M.medium, ease = M.ease.enter },
			}))
		end),
	}
end

function Run.view(key: string): any
	if key == "day" then
		return ui.text { day, w_full = true, align = "center", pt = 4, color = C.text_faint, text_size = T.type.small.size }
	end
	return run(tonumber(string.sub(key, 2)) :: number)
end

return Run
