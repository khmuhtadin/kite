--!strict
-- The agent's run in the transcript, as one line: its status mark, what it does now and for how long ("Opened
-- google.com 44s"); open, its steps one per line with an icon by kind ("Asked you" for a question), each opening to its input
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
local indexRuns = require("./run_index")

local C, M = T.color, T.motion
local Run = {}

local ICON: { [string]: string } = {
	read = "reader", search = "search", browse = "globe", code = "code", edit = "pencil", question = "question",
	subagents = "branch", other = "bolt",
}

local function kind(m: any): string
	return m.kind or "other"
end

-- The host publishes read-only snapshots. Reuse the same index across the rows' reactive props.
local previous: { any }? = nil
local cached = indexRuns({})
local function index(): indexRuns.Index
	local chat = H.chat:get()
	local list = if chat then chat.messages else nil
	if previous ~= list then
		previous = list
		cached = indexRuns(list or {})
	end
	return cached
end

Run.ids = ui.computed(function()
	return index().rows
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

local function reveal(child: any): any
	local ref = ui.ref()
	return ui.column {
		ref = ref,
		on_mount = function()
			if not M.reduced then
				anime.animate(ref, { opacity = { 0, 1 }, duration = M.base, ease = M.ease.out })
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
	local function title(): string
		local item = index().byId[m.id]
		return if asked then "Asked you" elseif item then Sub.step((item.tool or "") .. " " .. item.text) else ""
	end
	return ui.column {
		B.pressable {
			press_scale = 1,
			h = 26,
			px = 6,
			mx = -6,
			gap = 10,
			rounded = T.radius.sm,
			color = if asked then C.accent else C.text_muted,
			hover = { bg = C.raised },
			role = "button",
			label = title,
			focusable = true,
			focus = { bg = C.raised },
			expanded = open,
			on_click = function()
				open:set(not open:peek())
			end,
			Icons.icon(ICON[k] or "bolt", 12),
			ui.text {
				title,
				shrink = 1,
				min_w = 0,
				truncate = true,
				text_size = T.type.body.size,
				weight = if asked then T.type.label.weight else nil,
				color = if asked then C.text else nil,
			},
		},
		ui.show(open, function()
			return reveal(ui.column {
				ml = 22,
				mt = 2,
				mb = 6,
				px = 12,
				py = 10,
				rounded = T.radius.md,
				bg = C.inset,
				selectable = true,
				ui.text {
					function()
						local x = index().byId[m.id]
						return if x then x.detail or "(no detail)" else ""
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

-- What the agent said between two steps: plain text.
local function said(m: any): any
	return ui.markdown_view {
		m.text,
		py = 6,
		gap = 9,
		text_size = T.type.body.size,
		line_height = 20,
		color = C.text,
		breaks = false,
	}
end

local function live(c: any): boolean
	return c.status == "working" or c.status == "waiting"
end

-- One subagent under the step that started it: its provider's logo, title and status square (a click opens its chat), the step it is
-- on (or how it ended) under them, and on the right how long it ran (live while it runs).
local function child(c: any, depth: number): any
	return B.pressable {
		press_scale = 1,
		pl = 10 + depth * 14,
		pr = 6,
		mx = -6,
		py = 4,
		gap = 8,
		items = "start",
		rounded = T.radius.sm,
		hover = { bg = C.raised },
		role = "button",
		focusable = true,
		focus = { bg = C.raised },
		label = "Open " .. c.title .. " (" .. (if c.status == "waiting" then "needs you" elseif c.status == "error" then "failed" else c.status) .. ")",
		on_click = function()
			H.act("open_chat", c.id)
		end,
		ui.column {
			grow = 1,
			basis = 0,
			min_w = 0,
			gap = 2,
			ui.row {
				gap = 10,
				items = "center",
				min_w = 0,
				Logos.mark(c.agent, 16),
				ui.text { c.title, shrink = 1, min_w = 0, truncate = true, text_size = T.type.label.size, weight = T.type.label.weight, color = C.text },
				Sub.mark(c.status),
			},
			ui.row {
				min_w = 0,
				color = if c.status == "error" then C.danger elseif c.status == "waiting" then C.text else C.text_muted,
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
					text_size = 13,
				},
			},
		},
		ui.text {
			function()
				return Sub.ran(Sub.current(c))
			end,
			shrink = 0,
			tabular = true,
			text_size = 13,
			color = C.text_muted,
		},
	}
end

-- The step that started subagents: "Running 3 subagents  0 of 3 done" and their run time; open, each one's line.
-- The strip over the composer jumps here (Sub.jump): it opens and scrolls into view.
local function subagents(): any
	local open = ui.use_state(true)
	local ref = ui.ref()
	Sub.anchor = ref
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
		Sub.ticker(),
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
					gap = 10,
					rounded = T.radius.sm,
					hover = { bg = C.raised },
					role = "button",
					label = "Subagents",
					focusable = true,
					focus = { bg = C.raised },
					expanded = open,
					on_click = function()
						open:set(not open:peek())
					end,
					ui.div { w = 8, h = 8, shrink = 0, bg = if running then C.working else C.idle },
					ui.text {
						(if running then "Running " else "Ran ") .. #items .. (if #items == 1 then " subagent" else " subagents"),
						shrink = 0,
						text_size = T.type.label.size,
						weight = T.type.label.weight,
						color = C.text,
					},
					ui.text { done .. " of " .. #items .. " done", shrink = 0, tabular = true, color = C.text_muted, text_size = 13 },
					ui.div { grow = 1 },
					ui.text { Sub.total, shrink = 0, tabular = true, color = C.text_muted, text_size = 13 },
				},
				ui.show(open, function()
					return reveal(ui.column { gap = 1, table.unpack(rows) })
				end),
			}
		end),
	}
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
			return if m.id == index().start and chat and chat.children and #chat.children > 0 then "group" else "step"
		end, { group = subagents }, function()
			return step(m)
		end)
	end
	return step(m)
end

-- A completed turn folds once its reply is ready, including on a history revisit. A stopped
-- turn without a result, errors, and a group still responsible for live children stay visible.
local function phase(first: number): string
	local data = index()
	local group = data.runs[first]
	local chat = H.chat:get() :: any
	if not group or not chat then
		return "done"
	end
	if first == data.current then
		if chat.question or chat.pending or chat.status == "waiting" then
			return "waiting"
		elseif chat.status == "working" then
			return "working"
		elseif chat.status == "error" then
			return "error"
		end
	end
	if first == data.owner then
		for _, it in Sub.flat() do
			if live(it.c) or it.c.status == "error" then
				return "children"
			end
		end
	end
	if group.turn.failed then
		return "error"
	end
	return if group.turn.answer then "done" else "unfinished"
end

local function run(first: number): any
	local state = ui.computed(function() return phase(first) end)
	local prior = state:peek()
	local open = ui.use_state(prior ~= "done")
	local seen = Sub.jump:peek()
	ui.effect(function()
		local now = state:get()
		-- React to a transition, not every text/status update. Reopening a completed run sticks.
		if now ~= prior then
			if now == "done" or prior == "done" or now == "waiting" or now == "error" then
				open:set(now ~= "done")
			end
			prior = now
		end
		local j = Sub.jump:get()
		if j ~= seen then
			seen = j
			if first == index().owner then
				open:set(true)
			end
		end
	end)
	local function active(): boolean
		return state:get() == "working" or state:get() == "waiting"
	end
	local function headline(): string
		local chat = H.chat:get() :: any
		local data = index()
		local group = data.runs[first]
		if not group then
			return ""
		end
		if active() and chat then
			if chat.question then
				return if chat.question.secure then "Private input" else "Question for you"
			elseif chat.pending then
				return "Waiting for approval"
			end
			local now = chat.run and chat.run.activity or ""
			if now == "" then
				local m = data.byId[group.ids[#group.ids]]
				now = if m and m.role == "tool" then (m.tool or "") .. " " .. m.text else "Thinking"
			end
			return Sub.step(now)
		end
		local n = group.steps
		return if n == 1 then "1 step" else n .. " steps"
	end
	local function took(): string
		local chat = H.chat:get() :: any
		local r = chat and chat.run
		if not r or first ~= index().current then
			return ""
		end
		local stop = if active() then math.max(clock:get(), r.started_at) else r.ended_at or r.started_at
		return elapsed(stop - r.started_at)
	end
	return ui.column {
		-- The clock ticks only while the run is live: the timer goes with this node when the run ends.
		ui.show(active, function()
			ui.every(1000, function()
				clock:set(ui.now())
			end)
			return ui.div { absolute = true }
		end),
		B.pressable {
			press_scale = 1,
			h = 28,
			px = 6,
			mx = -6,
			gap = 10,
			rounded = T.radius.sm,
			hover = { bg = C.raised },
			role = "button",
			label = headline,
			focusable = true,
			focus = { outline = 2, outline_color = C.accent },
			expanded = open,
			on_click = function()
				open:set(not open:peek())
			end,
			Orb {
				status = function()
					local chat = H.chat:get() :: any
					return if not active() then "idle" elseif chat and chat.question then "question" else "working"
				end,
				size = 14,
			},
			ui.text { headline, shrink = 1, min_w = 0, truncate = true, text_size = T.type.label.size, weight = T.type.label.weight, color = C.text },
			ui.text { took, shrink = 0, tabular = true, text_size = T.type.small.size, color = C.text_muted },
			ui.div {
				shrink = 0,
				color = C.text_muted,
				rotate = if M.reduced then function() return if open:get() then 90 else 0 end
					else ui.tween(open, { from = 0, to = 90, duration = M.base, ease = M.ease.out }),
				Icons.icon("chevron_right", 12),
			},
		},
		ui.show(open, function()
			return reveal(ui.each(ui.computed(function(): { number }
				local group = index().runs[first]
				return if group then group.ids else {}
			end), function(id: number)
				local m = index().byId[id]
				return if m then line(m) else ui.div {}
			end, {
				key = function(id: number)
					return id
				end,
				gap = 0,
				enter = if M.reduced then nil else { opacity = { 0, 1 }, duration = M.fast, ease = M.ease.out },
			}))
		end),
	}
end

function Run.view(key: string): any
	if key == "day" then
		return ui.text { day, w_full = true, align = "center", color = C.text_muted, text_size = 13 }
	end
	return run(tonumber(string.sub(key, 2)) :: number)
end

return Run
