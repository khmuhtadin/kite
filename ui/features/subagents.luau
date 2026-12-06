--!strict
-- Subagents as the conversation shows them: the group of what the open chat's agent started (their avatars, counts
-- and run time over a card with a row each: logo and status, title, the step it is on, a live timer; its tabs in the
-- full-screen pane), the block a finished subagent leaves in its parent chat (its result, folded to a few lines), and
-- Claude Code's own subagent tool call with the calls it made inside.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Orb = require("../kit/orb")
local Logos = require("../kit/logos")
local Tip = require("../kit/tooltip")
local elapsed = require("../kit/elapsed")
local H = require("../host")
local Names = require("./agent/names")
local contract = require("../host/contract")
type Message = contract.Message

local C, M = T.color, T.motion
local Sub = {}

local WORD: { [string]: string } = { working = "Working", done = "Done", error = "Failed", cancelled = "Cancelled", waiting = "Needs you" }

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

-- A small chip for an agent tab: its title; lit when it is the active tab.
function Sub.tabChip(id: number, onPick: (() -> ())?): any
	return B.pressable {
		press_scale = 1,
		h = 24,
		px = 8,
		gap = 6,
		max_w = 200,
		rounded = T.radius.pill,
		bg = function()
			local t = H.tab(id)
			return if t and t.active then C.selected else C.inset
		end,
		border = 1,
		border_color = C.line_subtle,
		color = C.text_secondary,
		hover = { bg = C.raised },
		role = "button",
		label = function()
			local t = H.tab(id)
			return "Show " .. (if t then t.title else "tab")
		end,
		on_click = function()
			H.act("select_tab", id)
			if onPick then
				onPick()
			end
		end,
		Icons.icon("globe", 11),
		ui.text {
			function()
				local t = H.tab(id)
				return if t then t.title else "Tab " .. id
			end,
			truncate = true,
			min_w = 0,
			text_size = 11.5,
		},
	}
end

-- The clock the timers read, ticked every second by the group while one runs (the text updates, nothing rebuilds).
local clock = ui.state("subagents_clock", 0)

-- Which chats have their subagents folded away (chat id → true). UI state only.
Sub.collapsed = ui.state("subagents_collapsed", {} :: { [string]: boolean })

local function live(st: string): boolean
	return st == "working" or st == "waiting"
end

-- The subagent `c` as it is now (step, status and times change without a rebuild).
local function current(c: any): any
	for _, it in Sub.flat() do
		if it.c.id == c.id then
			return it.c
		end
	end
	return c
end

-- How long `c` ran: live while it runs, frozen once it ended.
local function ran(c: any): string
	if not c.started_at then
		return ""
	end
	local stop = if live(c.status) then math.max(clock:get(), c.started_at) else c.ended_at or c.started_at
	return elapsed(stop - c.started_at)
end

-- "open https://n8n.io/pricing/" → "Opened n8n.io/pricing/": the step's tool as a past-tense verb.
local VERB: { [string]: string } = {
	open = "Opened", navigate = "Opened", click = "Clicked", type = "Typed", fill = "Filled", scroll = "Scrolled",
	bash = "Ran", web_search = "Searched", websearch = "Searched", grep = "Searched", glob = "Searched",
	web_read = "Read", text = "Read the page", webfetch = "Fetched", read = "Read", write = "Wrote", edit = "Edited", screenshot = "Took a screenshot",
}
-- Steps read as one fixed line, whatever their arguments.
local WHOLE: { [string]: string } = {
	toolsearch = "Loaded tools", agents_available = "Checked the agents", agents_start = "Started a subagent",
	agents_wait = "Waiting for subagents", agents_list = "Checked the subagents", agents_result = "Read a subagent's result",
	agents_send = "Messaged a subagent", agents_cancel = "Stopped a subagent",
}
function Sub.step(s: string): string
	local tool, rest = string.match(s, "^(%S+)%s*(.*)$")
	if not tool then
		return s
	end
	if WHOLE[string.lower(tool)] then
		return WHOLE[string.lower(tool)]
	end
	rest = string.gsub(string.gsub(rest, "https?://", ""), "^www%.", "")
	local verb = VERB[string.lower(tool)]
	if verb then
		return if rest == "" then verb else verb .. " " .. rest
	end
	return string.upper(string.sub(s, 1, 1)) .. string.sub(s, 2)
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

local function statusColor(st: string): any
	return if st == "done" then C.done_text elseif st == "waiting" then C.waiting elseif st == "error" then C.error else C.text_faint
end

-- The agent's logo on a round chip, how the subagent is doing on its corner: a spinning ring while it works, a dot
-- (green done, gold waiting, red failed) otherwise. `edge` is the ground it sits on (the badge's cut-out).
local function avatar(c: any, size: number, edge: any): any
	local b = math.floor(size * 0.42)
	return ui.div {
		w = size,
		h = size,
		shrink = 0,
		relative = true,
		ui.div {
			w = size,
			h = size,
			rounded = T.radius.pill,
			items = "center",
			justify = "center",
			bg = C.selected,
			border = 2,
			border_color = edge,
			Logos.mark(c.agent, math.floor(size * 0.5)),
		},
		ui.div {
			absolute = true,
			right = -2,
			bottom = -2,
			w = b,
			h = b,
			rounded = T.radius.pill,
			items = "center",
			justify = "center",
			bg = edge,
			if c.status == "working" then ring(b - 3, C.text_muted) else dot(b - 5, statusColor(c.status)),
		},
	}
end

-- The status on a row's right: "✓ Done", "◌ Working", "● Needs you", "Failed", "Cancelled".
local function status(st: string): any
	local icon = if st == "done" then Icons.icon("check", 12)
		elseif st == "working" then ring(12, C.text_muted)
		elseif st == "waiting" then dot(7, C.waiting)
		else nil
	local word = WORD[st] or st
	return ui.row {
		w = 78,
		min_w = 14,
		overflow = "hidden",
		justify = "end",
		gap = 5,
		items = "center",
		color = if st == "done" then C.done_text elseif st == "waiting" then C.waiting elseif st == "error" then C.danger_text else C.text_muted,
		icon,
		ui.text { word, truncate = true, min_w = 0, text_size = T.type.small.size },
	}
end

-- One subagent: its avatar, title, the step it is on (or the first line of its result), its status, how long it ran
-- (live while it runs) and with `tabs` its tab chips. Its model is in the tooltip. A click opens its chat.
function Sub.row(c: any, depth: number, tabs: boolean?, onPick: (() -> ())?): any
	local chips = {}
	for _, id in if tabs then c.tabs or {} else {} do
		table.insert(chips, Sub.tabChip(id, onPick))
	end
	local main = B.pressable(Tip.add({
		press_scale = 1,
		w_full = true,
		pl = 8 + depth * 20,
		pr = 8,
		py = 8,
		gap = 10,
		items = "center",
		rounded = T.radius.md,
		hover = { bg = C.raised },
		role = "button",
		on_click = function()
			H.act("open_chat", c.id)
		end,
		avatar(c, 32, C.card),
		ui.column {
			grow = 1,
			basis = 0,
			min_w = 72,
			gap = 2,
			ui.text { c.title, truncate = true, text_size = T.type.label.size, weight = 500, color = C.text },
			ui.text {
				function()
					local cur = current(c)
					return if cur.status == "working" then (if cur.step then Sub.step(cur.step) else "Starting…")
						elseif cur.status == "waiting" then "Waiting for your approval"
						elseif cur.status == "cancelled" then "Cancelled"
						else cur.summary or (if cur.step then Sub.step(cur.step) else "")
				end,
				truncate = true,
				min_w = 0,
				text_size = T.type.small.size,
				color = C.text_muted,
			},
		},
		status(c.status),
		ui.row {
			shrink = 0,
			min_w = 40,
			justify = "end",
			ui.text {
				function()
					return ran(current(c))
				end,
				tabular = true,
				text_size = T.type.small.size,
				color = C.text_muted,
			},
		},
		ui.div { shrink = 0, color = C.text_faint, Icons.icon("chevron_right", 13) },
	}, c.title .. (if c.model then "  ·  " .. c.model else "  ·  " .. agentName(c.agent))))
	if #chips == 0 then
		return main
	end
	return ui.column { main, ui.row { pl = 52 + depth * 20, pr = 8, pb = 6, gap = 4, flex_wrap = "wrap", table.unpack(chips) } }
end

-- "2 working · 1 needs you · 1 done · 1 failed" over the open chat's subagents.
function Sub.summary(): string
	local n = { working = 0, waiting = 0, done = 0, error = 0, cancelled = 0 }
	for _, item in Sub.flat() do
		local st = item.c.status
		n[st] = (n[st] or 0) + 1
	end
	local parts = {}
	for _, k in { "working", "waiting", "done", "error", "cancelled" } do
		if n[k] > 0 then
			table.insert(parts, n[k] .. " " .. (if k == "waiting" then "needs you" elseif k == "error" then "failed" else k))
		end
	end
	return table.concat(parts, " · ")
end

-- How long the whole group ran: from the first start to the last end (now while one runs).
local function total(): string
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
		to = math.max(to, clock:get())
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

local AVATARS = 4

-- The open chat's subagents as one group, the same in the conversation and the full-screen pane: a header (their
-- avatars stacked, "3 subagents", "2 working · 1 done", the group's run time, a chevron that folds it) over a card
-- of their rows. With `tabs` the rows show their tab chips; `onPick` runs after one selects its tab.
function Sub.group(tabs: boolean?, onPick: (() -> ())?): any
	local chat = H.chat:peek() :: any
	local key = tostring(if chat then chat.id else 0)
	local items = Sub.flat()
	local open = ui.computed(function()
		return not Sub.collapsed:get()[key]
	end)
	clock:set(ui.now())
	ui.every(1000, function()
		for _, it in Sub.flat() do
			if live(it.c.status) then
				clock:set(ui.now())
				return
			end
		end
	end)

	local stack = {}
	for i, item in items do
		if i > AVATARS then
			break
		end
		table.insert(stack, ui.div { ml = if i > 1 then -11 else 0, avatar(item.c, 28, C.window) })
	end
	if #items > AVATARS then
		table.insert(stack, ui.div {
			ml = -11,
			w = 28,
			h = 28,
			rounded = T.radius.pill,
			items = "center",
			justify = "center",
			bg = C.selected,
			border = 2,
			border_color = C.window,
			ui.text { "+" .. (#items - AVATARS), text_size = 11, weight = 600, tabular = true, color = C.text_secondary },
		})
	end

	local rows = {}
	for _, item in items do
		table.insert(rows, Sub.row(item.c, item.depth, tabs, onPick))
	end

	return ui.column {
		gap = 6,
		B.pressable {
			press_scale = 1,
			pl = 6,
			pr = 12,
			py = 6,
			gap = 12,
			rounded = T.radius.md,
			hover = { bg = C.raised },
			role = "button",
			label = function()
				return if open:get() then "Hide subagents" else "Show subagents"
			end,
			on_click = function()
				local m = table.clone(Sub.collapsed:peek())
				m[key] = not m[key] or nil
				Sub.collapsed:set(m)
			end,
			ui.row { shrink = 0, items = "center", table.unpack(stack) },
			ui.column {
				grow = 1,
				basis = 0,
				min_w = 0,
				gap = 1,
				ui.text {
					if #items == 1 then "1 subagent" else #items .. " subagents",
					truncate = true,
					text_size = T.type.label.size,
					weight = 600,
					color = C.text,
				},
				ui.text { Sub.summary, truncate = true, text_size = T.type.small.size, color = C.text_muted },
			},
			ui.text { total, shrink = 0, tabular = true, text_size = T.type.small.size, color = C.text_muted },
			chevron(open, 0, 90),
		},
		ui.show(open, function()
			local ref = ui.ref()
			return ui.column {
				ref = ref,
				p = 5,
				gap = 2,
				rounded = T.radius.card,
				bg = C.card,
				border = 1,
				border_color = C.line_subtle,
				on_mount = function()
					if not M.reduced then
						anime.animate(ref, { opacity = { 0, 1 }, y = { -4, 0 }, duration = M.medium, ease = M.ease.enter })
					end
				end,
				table.unpack(rows),
			}
		end),
	}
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

-- The full-screen pane's Subagents tab: the group, or what shows before there is one. `onPick` runs after a tab
-- chip selects its tab.
function Sub.list(onPick: (() -> ())?): any
	return ui.switch(Sub.signature, {
		[""] = function()
			return ui.column {
				grow = 1,
				items = "center",
				justify = "center",
				gap = 8,
				p = 24,
				color = C.text_faint,
				Icons.icon("branch", 20),
				ui.text { "No subagents yet", weight = 500, color = C.text_secondary },
				ui.text {
					"Ask for several agents and each one shows here with its tabs.",
					wrap = true,
					align = "center",
					max_w = 260,
					color = C.text_muted,
					text_size = T.type.small.size,
				},
			}
		end,
	}, function()
		return ui.scroll { grow = 1, ui.column { p = 6, Sub.group(true, onPick) } }
	end)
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
			table.insert(calls, ui.row {
				gap = 10,
				min_w = 0,
				ui.text { call.tool, shrink = 0, w = 84, truncate = true, weight = 500, text_size = T.type.small.size, color = C.text_secondary },
				ui.text { call.text, truncate = true, min_w = 0, font = T.font.mono, text_size = T.type.mono.size, color = C.text_muted },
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
