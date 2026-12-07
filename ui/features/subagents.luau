--!strict
-- Subagents' data and blocks: the open chat's subagents (flat, with their status squares, timers and counts, which the
-- run's subagents step shows: agent/run), the block a finished subagent leaves in its parent chat (its result, folded
-- to a few lines), and Claude Code's own subagent tool call with the calls it made inside.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Logos = require("../kit/logos")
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

-- The clock the timers read (the text updates, nothing rebuilds), ticked by Sub.ticker.
Sub.clock = ui.state("subagents_clock", 0)

-- The strip over the composer bumps `jump` to bring the run's subagents step into view; `anchor` is that step's ref.
Sub.jump = ui.state("subagents_jump", 0)
Sub.anchor = nil :: any

local function live(st: string): boolean
	return st == "working" or st == "waiting"
end

-- Ticks the clock every second while one runs: put it in the view that shows the timers. The timer lives on a node
-- that is mounted only while a subagent works or waits, so nothing ticks when they are idle.
function Sub.ticker(): any
	return ui.show(function()
		for _, it in Sub.flat() do
			if live(it.c.status) then
				return true
			end
		end
		return false
	end, function()
		ui.every(1000, function()
			Sub.clock:set(ui.now())
		end)
		return ui.div { absolute = true }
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

-- How a subagent is doing, as a small sharp square: magenta while it works or waits for you, green once done, red
-- when it failed or was cancelled.
function Sub.mark(st: string): any
	return ui.div {
		w = 8,
		h = 8,
		shrink = 0,
		bg = if st == "working" then C.working elseif st == "waiting" then C.waiting elseif st == "done" then C.done else C.error,
	}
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
		min_h = 40,
		px = 12,
		py = 8,
		gap = 10,
		rounded = T.radius.md,
		hover = { bg = C.raised },
		role = "button",
		label = label,
		expanded = open,
		on_click = function()
			open:set(not open:peek())
		end,
	}
	for _, h in head do
		table.insert(headProps, h)
	end
	return ui.column {
		rounded = T.radius.lg,
		bg = C.elevated,
		border = 1,
		border_color = C.line,
		p = 4,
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

-- A finished subagent in its parent's chat (block kind "subagent"): its provider's logo, task, agent, how it ended;
-- open: its result.
function Sub.result(d: any): any
	local failed = d.status == "error"
	return folding({
		Logos.mark(d.agent, 16),
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 2,
			ui.text { d.title, truncate = true, text_size = T.type.label.size, weight = T.type.label.weight },
			ui.text {
				"Subagent  ·  " .. agentName(d.agent) .. "  ·  " .. (if failed then "Failed" else "Finished"),
				text_size = 13,
				color = if failed then C.danger else C.text_muted,
			},
		},
	}, function()
		return ui.column {
			gap = 10,
			ui.markdown_view {
				d.result ~= "" and d.result or "(no result)",
				gap = 9,
				text_size = T.type.body.size,
				line_height = 20,
				color = C.text,
				selectable = true,
			},
			ui.row { B.button { "Open its chat", size = "sm", icon = "branch", on_click = function()
				H.act("open_chat", d.id)
			end } },
		}
	end, "Subagent result: " .. d.title)
end

-- Claude Code's own subagent tool (`Agent` / `Task`): the chat's provider logo, what it was asked, its calls inside,
-- open: their list and its result.
function Sub.native(id: number): any
	local function msg(): Message?
		return H.message(id)
	end
	return folding({
		Logos.mark((H.chat:peek() :: any).agent, 16),
		ui.text { "Subagent", shrink = 0, color = C.text, weight = T.type.label.weight, text_size = T.type.label.size },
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
			color = C.text_muted,
			text_size = 13,
		},
	}, function()
		local m = msg() :: any
		local calls = {}
		for _, call in if m then m.calls or {} else {} do
			local verb, rest = Sub.parts(call.tool .. " " .. call.text)
			table.insert(calls, ui.row {
				gap = 10,
				min_w = 0,
				ui.text { verb, shrink = 0, w = 84, truncate = true, weight = T.type.label.weight, text_size = 13, color = C.text },
				ui.text { rest, truncate = true, min_w = 0, text_size = 13, color = C.text_muted },
			})
		end
		return ui.column {
			gap = 10,
			if #calls > 0 then ui.column { gap = 6, table.unpack(calls) } else nil,
			ui.column {
				bg = C.inset,
				rounded = T.radius.md,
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
