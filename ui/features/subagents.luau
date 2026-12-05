--!strict
-- Subagents as the conversation shows them: the live list of what the open chat's agent started (status, task, the
-- step each is on, its tabs), the block a finished subagent leaves in its parent chat (its result, folded to a few
-- lines), and Claude Code's own subagent tool call with the calls it made inside.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Orb = require("../kit/orb")
local H = require("../host")
local Names = require("./agent/names")
local contract = require("../host/contract")
type Message = contract.Message

local C, M = T.color, T.motion
local Sub = {}

local ORB: { [string]: string } = { working = "working", done = "done", error = "error", cancelled = "idle", waiting = "waiting" }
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

-- One subagent: orb, task, agent and the step it is on (or how it ended), its tabs, Open.
local function row(item: { c: any, depth: number }, onPick: (() -> ())?): any
	local c = item.c
	local tabs = {}
	for _, id in c.tabs or {} do
		table.insert(tabs, Sub.tabChip(id, onPick))
	end
	-- The step changes without a rebuild (the list keeps its scroll).
	local function now(): any
		for _, it in Sub.flat() do
			if it.c.id == c.id then
				return it.c
			end
		end
		return c
	end
	local function line(): string
		local cur = now()
		return if cur.status == "working" and cur.step then cur.step else WORD[cur.status] or cur.status
	end
	return ui.row {
		pl = 10 + item.depth * 20,
		pr = 8,
		py = 10,
		gap = 10,
		items = "start",
		rounded = T.radius.md,
		Orb { status = ORB[c.status] or "idle", size = 16 },
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 3,
			ui.text { c.title, truncate = true, text_size = T.type.label.size, weight = 500 },
			ui.row {
				gap = 6,
				min_w = 0,
				ui.text { agentName(c.agent), shrink = 0, text_size = T.type.small.size, color = C.text_muted },
				ui.text { "·", shrink = 0, text_size = T.type.small.size, color = C.text_faint },
				ui.text {
					line,
					truncate = true,
					min_w = 0,
					font = if c.status == "working" then T.font.mono else nil,
					text_size = T.type.small.size,
					color = if c.status == "error" then C.danger_text elseif c.status == "working" then C.accent_text else C.text_muted,
				},
			},
			if #tabs > 0 then ui.row { gap = 4, pt = 4, flex_wrap = "wrap", table.unpack(tabs) } else nil,
		},
		if c.status == "working"
			then B.icon { icon = "square", size = 11, tooltip = "Cancel this subagent", on_click = function()
				H.act("cancel_subagent", { chat = c.id })
			end }
			else nil,
		B.button { "Open", size = "sm", on_click = function()
			H.act("open_chat", c.id)
		end },
	}
end

-- What the list shows (ids, statuses, steps, tabs), so it rebuilds when one changes.
local function signature(): string
	local out = ""
	for _, item in Sub.flat() do
		local c = item.c
		out ..= c.id .. c.status .. table.concat(c.tabs or {}, ",") .. ";"
	end
	return out
end

-- The live list of the open chat's subagents. `onPick` runs after a tab chip selects its tab.
function Sub.list(onPick: (() -> ())?): any
	return ui.switch(signature, {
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
		local rows = {}
		for i, item in Sub.flat() do
			if i > 1 then
				table.insert(rows, ui.div { h = 1, mx = 10, bg = C.line_subtle })
			end
			table.insert(rows, row(item, onPick))
		end
		return ui.scroll { grow = 1, ui.column { p = 6, gap = 2, table.unpack(rows) } }
	end)
end

-- A chevron that turns a quarter as `open` changes.
local function chevron(open: any): any
	local ref = ui.ref()
	ui.effect(function()
		local o = open:get()
		if ref:get() then
			anime.animate(ref, { rotate = if o then 90 else 0, duration = M.base, ease = M.ease.out })
		end
	end)
	return ui.div { ref = ref, color = C.text_faint, Icons.icon("chevron_right", 13) }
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
