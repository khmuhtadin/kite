--!strict
-- Subagents' data and blocks: the open chat's subagents (flat, with their status marks, timers and counts, which the
-- run's subagents step shows: agent/run), the block a finished subagent leaves in its parent chat (its result, folded
-- to a few lines), and Claude Code's own subagent tool call with the calls it made inside.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Orb = require("../kit/orb")
local elapsed = require("../kit/elapsed")
local H = require("../host")
local Names = require("./agent/names")
local contract = require("../host/contract")
type Message = contract.Message

local C, M = T.color, T.motion
local Sub = {}

local function agentName(id: string): string
	local a = H.agent(id)
	return if a then Names.name(a) else id
end

-- The open chat's subagents and theirs, in order, each with its depth: { { child, depth } }.
function Sub.flat(): { { c: any, depth: number } }
	local out = {}
	local function walk(list: { any }, depth: number)
		for _, c in list do
			table.insert(out, { c = c, depth = depth })
			walk(c.children or {}, depth + 1)
		end
	end
	local chat = H.chat:get() :: any
	walk(if chat then chat.children or {} else {}, 0)
	return out
end

-- The clock the timers read (the text updates, nothing rebuilds), ticked by Sub.tick.
Sub.clock = ui.state("subagents_clock", 0)

-- The strip over the composer bumps `jump` to bring the run's subagents step into view; `anchor` is that step's ref.
Sub.jump = ui.state("subagents_jump", 0)
Sub.anchor = nil :: any

local function live(st: string): boolean
	return st == "working" or st == "waiting"
end

-- Ticks the clock every second while one runs; call it in the view that shows the timers.
function Sub.tick()
	Sub.clock:set(ui.now())
	ui.every(1000, function()
		for _, it in Sub.flat() do
			if live(it.c.status) then
				Sub.clock:set(ui.now())
				return
			end
		end
	end)
end

-- The subagent `c` as it is now (step, status and times change without a rebuild).
function Sub.current(c: any): any
	for _, it in Sub.flat() do
		if it.c.id == c.id then
			return it.c
		end
	end
	return c
end

-- How long `c` ran: live while it runs, frozen once it ended.
function Sub.ran(c: any): string
	if not c.started_at then
		return ""
	end
	local stop = if live(c.status) then math.max(Sub.clock:get(), c.started_at) else c.ended_at or c.started_at
	return elapsed(stop - c.started_at)
end

-- "open https://n8n.io/pricing/" → "Opened n8n.io/pricing/": the step's tool as a past-tense verb.
local VERB: { [string]: string } = {
	open = "Opened", navigate = "Opened", click = "Clicked", type = "Typed", fill = "Filled", scroll = "Scrolled",
	bash = "Ran", web_search = "Searched", websearch = "Searched", grep = "Searched", glob = "Searched",
	web_read = "Read", text = "Read the page", webfetch = "Fetched", read = "Read", write = "Wrote", edit = "Edited", screenshot = "Took a screenshot",
	commandexecution = "Ran", filechange = "Edited",
}
-- Steps read as one fixed line, whatever their arguments.
local WHOLE: { [string]: string } = {
	toolsearch = "Loaded tools", agents_available = "Checked the agents", agents_start = "Started a subagent",
	agents_wait = "Waiting for subagents", agents_list = "Checked the subagents", agents_result = "Read a subagent's result",
	agents_send = "Messaged a subagent", agents_cancel = "Stopped a subagent",
}
-- A step's verb and what it acted on: "bash /bin/zsh -lc 'ls'" → "Ran", "ls"; "mcp__kite__open x.com" → "Opened", "x.com".
function Sub.parts(s: string): (string, string)
	local tool, rest = string.match(s, "^(%S+)%s*(.*)$")
	if not tool then
		return s, ""
	end
	tool = string.match(tool, "^mcp__.-__(.+)$") or tool
	local key = string.lower(tool)
	if WHOLE[key] then
		return WHOLE[key], ""
	end
	rest = string.gsub(string.gsub(rest, "https?://", ""), "^www%.", "")
	-- Codex runs every command as `/bin/zsh -lc 'cat x'`: show `cat x`.
	rest = string.match(rest, "^%S*sh %-l?c '(.*)'$") or string.match(rest, '^%S*sh %-l?c "(.*)"$') or rest
	if string.lower(rest) == key then
		rest = ""
	end
	return VERB[key] or string.upper(string.sub(tool, 1, 1)) .. string.sub(tool, 2), rest
end

-- A step as one line: "Ran ls", "Opened x.com".
function Sub.step(s: string): string
	local verb, rest = Sub.parts(s)
	return if rest == "" then verb else verb .. " " .. rest
end

local RING = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="3" '
	.. 'stroke-linecap="round"><circle cx="12" cy="12" r="9" stroke-opacity=".25"/><path d="M12 3a9 9 0 0 1 9 9"/></svg>'

-- A ring that spins (static under reduce motion).
local function ring(size: number, color: any): any
	return ui.svg {
		code = RING,
		w = size,
		h = size,
		shrink = 0,
		color = color,
		tint = "currentColor",
		rotate = if M.reduced then nil else ui.loop { from = 0, to = 360, duration = 900, yoyo = false, ease = "linear" },
	}
end

local function dot(size: number, color: any): any
	return ui.div { w = size, h = size, shrink = 0, rounded = T.radius.pill, bg = color }
end

-- How a subagent is doing, as a small mark: a spinning ring while it works, a check once done, a gold dot while it
-- waits for you, a red one when it failed or was cancelled.
function Sub.mark(st: string): any
	if st == "working" then
		return ring(12, C.text_muted)
	elseif st == "done" then
		return ui.div { shrink = 0, color = C.done_text, Icons.icon("check", 12) }
	end
	return ui.div { w = 12, h = 12, shrink = 0, items = "center", justify = "center", dot(7, if st == "waiting" then C.waiting else C.error) }
end

-- "2 working · 1 needs you · 1 done · 1 failed" over the open chat's subagents; `brief`: only those still running
-- while any runs ("2 working · 1 needs you").
function Sub.summary(brief: boolean?): string
	local n = { working = 0, waiting = 0, done = 0, error = 0, cancelled = 0 }
	for _, item in Sub.flat() do
		local st = item.c.status
		n[st] = (n[st] or 0) + 1
	end
	local parts = {}
	local keys = if brief and n.working + n.waiting > 0 then { "working", "waiting" } else { "working", "waiting", "done", "error", "cancelled" }
	for _, k in keys do
		if n[k] > 0 then
			table.insert(parts, n[k] .. " " .. (if k == "waiting" then "needs you" elseif k == "error" then "failed" else k))
		end
	end
	return table.concat(parts, " · ")
end

-- How long the whole group ran: from the first start to the last end (now while one runs).
function Sub.total(): string
	local from, to, any = math.huge, 0, false
	for _, item in Sub.flat() do
		local c = item.c
		if c.started_at then
			from = math.min(from, c.started_at)
			if live(c.status) then
				any = true
			else
				to = math.max(to, c.ended_at or c.started_at)
			end
		end
	end
	if from == math.huge then
		return ""
	end
	if any then
		to = math.max(to, Sub.clock:get())
	end
	return elapsed(math.max(0, to - from))
end

-- A chevron that turns a quarter as `open` changes.
local function chevron(open: any, closed: number?, opened: number?): any
	local ref = ui.ref()
	ui.effect(function()
		local o = open:get()
		if ref:get() then
			anime.animate(ref, { rotate = if o then opened or 90 else closed or 0, duration = M.base, ease = M.ease.out })
		end
	end)
	return ui.div { ref = ref, shrink = 0, color = C.text_faint, Icons.icon("chevron_right", 13) }
end

-- What the group shows (ids, statuses, tabs), so it rebuilds when one changes.
function Sub.signature(): string
	local out = ""
	for _, item in Sub.flat() do
		local c = item.c
		out ..= c.id .. c.status .. table.concat(c.tabs or {}, ",") .. ";"
	end
	return out
end

-- The shell both subagent blocks share: a header that folds the body open and shut.
local function folding(head: { any }, body: () -> any, label: string): any
	local open = ui.use_state(false)
	local headProps: { [any]: any } = {
		press_scale = 1,
		h = 40,
		px = 10,
		gap = 10,
		rounded = T.radius.md,
		hover = { bg = C.raised },
		role = "button",
		label = label,
		on_click = function()
			open:set(not open:peek())
		end,
	}
	for _, h in head do
		table.insert(headProps, h)
	end
	table.insert(headProps, chevron(open))
	return ui.column {
		rounded = T.radius.lg,
		bg = C.card,
		border = 1,
		border_color = C.line_subtle,
		p = 3,
		B.pressable(headProps),
		ui.show(open, function()
			local ref = ui.ref()
			return ui.column {
				ref = ref,
				px = 12,
				pt = 4,
				pb = 10,
				gap = 10,
				on_mount = function()
					if not M.reduced then
						anime.animate(ref, { opacity = { 0, 1 }, y = { -4, 0 }, duration = M.medium, ease = M.ease.enter })
					end
				end,
				body(),
			}
		end),
	}
end

-- A finished subagent in its parent's chat (block kind "subagent"): task, agent, how it ended; open: its result.
function Sub.result(d: any): any
	local failed = d.status == "error"
	return folding({
		Orb { status = if failed then "error" else "done", size = 16 },
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 1,
			ui.text { d.title, truncate = true, text_size = T.type.label.size, weight = 500 },
			ui.text {
				"Subagent  ·  " .. agentName(d.agent) .. "  ·  " .. (if failed then "Failed" else "Finished"),
				text_size = T.type.small.size,
				color = if failed then C.danger_text else C.text_muted,
			},
		},
	}, function()
		return ui.column {
			gap = 10,
			ui.markdown_view {
				d.result ~= "" and d.result or "(no result)",
				gap = 10,
				text_size = T.type.body.size,
				line_height = 22,
				color = C.text,
				selectable = true,
			},
			ui.row { B.button { "Open its chat", size = "sm", icon = "branch", on_click = function()
				H.act("open_chat", d.id)
			end } },
		}
	end, "Subagent result: " .. d.title)
end

-- Claude Code's own subagent tool (`Agent` / `Task`): what it was asked, its calls inside, open: their list and its
-- result.
function Sub.native(id: number): any
	local function msg(): Message?
		return H.message(id)
	end
	return folding({
		ui.div {
			w = 24,
			h = 24,
			shrink = 0,
			rounded = T.radius.sm,
			items = "center",
			justify = "center",
			bg = C.inset,
			border = 1,
			border_color = C.line_subtle,
			color = C.accent_text,
			Icons.icon("branch", 13),
		},
		ui.text { "Subagent", shrink = 0, color = C.text_secondary, weight = T.type.label.weight, text_size = T.type.label.size },
		ui.text {
			function()
				local m = msg()
				return if m then m.text else ""
			end,
			grow = 1,
			truncate = true,
			min_w = 0,
			color = C.text_muted,
			text_size = T.type.label.size,
		},
		ui.text {
			function()
				local m = msg() :: any
				local n = if m and m.calls then #m.calls else 0
				return if n == 1 then "1 step" else n .. " steps"
			end,
			shrink = 0,
			tabular = true,
			color = C.text_faint,
			text_size = T.type.small.size,
		},
	}, function()
		local m = msg() :: any
		local calls = {}
		for _, call in if m then m.calls or {} else {} do
			local verb, rest = Sub.parts(call.tool .. " " .. call.text)
			table.insert(calls, ui.row {
				gap = 10,
				min_w = 0,
				ui.text { verb, shrink = 0, w = 84, truncate = true, weight = 500, text_size = T.type.small.size, color = C.text_secondary },
				ui.text { rest, truncate = true, min_w = 0, font = T.font.mono, text_size = T.type.mono.size, color = C.text_muted },
			})
		end
		return ui.column {
			gap = 10,
			if #calls > 0 then ui.column { gap = 6, table.unpack(calls) } else nil,
			ui.column {
				bg = C.inset,
				rounded = T.radius.md,
				border = 1,
				border_color = C.line_subtle,
				px = 12,
				py = 10,
				selectable = true,
				ui.text {
					function()
						local mm = msg()
						return if mm then mm.detail or "(no detail)" else ""
					end,
					wrap = true,
					font = T.font.mono,
					text_size = T.type.mono.size,
					line_height = 19,
					color = C.text_secondary,
				},
			},
		}
	end, "Subagent")
end

return Sub
