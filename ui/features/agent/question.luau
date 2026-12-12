--!strict
-- The agent's question (`kite.chat.question`, its `ask_user` call waits on it), docked above the composer: "Question
-- · 1/2 ‹ ›  Skip", the question, its options numbered (a click or the key 1–9 answers), and "Or type a different
-- answer…". Several questions go one at a time; the last answer sends them all.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local H = require("../../host")
local Form = require("./form")

local C, M = T.color, T.motion
local Question = {}

local function current(): any?
	local chat = H.chat:get() :: any
	return chat and chat.question
end

-- Answer the shown question (`a` false: skip it): on to the next, or send them all after the last.
-- `st`: the card's own { page, answers, typed } states.
local function choose(st: any, q: any, a: string | boolean)
	local i = st.page:peek()
	local all = table.clone(st.answers:peek())
	all[i] = a
	st.answers:set(all)
	st.typed:set("")
	if i < #q.questions then
		st.page:set(i + 1)
		return
	end
	local list = {}
	for n = 1, #q.questions do
		table.insert(list, all[n] or false)
	end
	H.act("answer_question", { id = q.id, answers = list })
end

local function option(st: any, q: any, n: number, text: string): any
	return B.pressable {
		press_scale = 1,
		w_full = true,
		min_h = 32,
		px = 6,
		py = 4,
		gap = 12,
		items = "center",
		rounded = T.radius.sm,
		role = "button",
		label = text,
		focusable = true,
		hover = { bg = C.raised },
		focus = { bg = C.raised },
		on_click = function()
			choose(st, q, text)
		end,
		ui.text {
			tostring(n),
			w = 22,
			h = 22,
			shrink = 0,
			rounded = T.radius.xs,
			border = 1,
			border_color = C.line_strong,
			align = "center",
			line_height = 21,
			tabular = true,
			text_size = 11,
			color = C.text_muted,
		},
		ui.text { text, grow = 1, basis = 0, min_w = 0, wrap = true, text_size = T.type.body.size, color = C.text },
	}
end

local function pager(st: any, q: any): any
	local n = #q.questions
	local function step(by: number)
		st.page:set(math.clamp(st.page:peek() + by, 1, n))
	end
	return ui.row {
		gap = 2,
		items = "center",
		color = C.text_muted,
		B.pressable { press_scale = 1, w = 18, h = 18, rounded = T.radius.xs, justify = "center", items = "center", hover = { bg = C.raised },
			role = "button", label = "Previous question", on_click = function()
				step(-1)
			end, Icons.icon("back", 11) },
		ui.text { function()
			return st.page:get() .. "/" .. n
		end, tabular = true, text_size = 13 },
		B.pressable { press_scale = 1, w = 18, h = 18, rounded = T.radius.xs, justify = "center", items = "center", hover = { bg = C.raised },
			role = "button", label = "Next question", on_click = function()
				step(1)
			end, Icons.icon("forward", 11) },
	}
end

-- A control surface only. No editable widget, answer list, destination text or value
-- is accepted here. The user reviews the real destination in a trusted native dialog.
local function secure(q: any): any
	local state = q.secure.state
	local ready = state == "ready"
	local copy: { [string]: string } = {
		preparing = "Checking the destination…",
		ready = "Review the destination in Kite’s private window. Never send passwords, keys or codes in chat.",
		working = "Finish in Kite’s private window. Your agent receives only the status.",
		selecting = "In the protected Gmail tab, select the code and right-click it. Confirm the destination in Kite.",
		committing = "Finishing your approved action…",
	}
	local function act(action: string)
		H.act("secure_input_action", { id = q.id, action = action })
	end
	return ui.column {
		mx = 8, mb = 12, p = 14, gap = 10,
		rounded = T.radius.xl, bg = C.elevated, border = 1.5, border_color = C.accent,
		role = "dialog", label = "Private input",
		ui.row {
			gap = 8, items = "center", color = C.accent_text,
			Icons.icon("lock", 16),
			ui.text { "Private input", weight = 600, text_size = T.type.body.size, color = C.text },
		},
		ui.text { copy[state] or "Private input unavailable.", wrap = true, text_size = T.type.body.size, color = C.text_muted },
		if state == "committing" then nil else ui.row {
			justify = "end", gap = 8,
			B.button { "Cancel", tone = "ghost", on_click = function()
				act("cancel")
			end },
			if ready then B.button { "Review privately", tone = "primary", on_click = function()
				act("open")
			end } else nil,
		},
	}
end

local function card(): any
	local q = current() :: any
	if q.secure then
		return secure(q)
	end
	if q.form then
		return Form.card(q)
	end
	-- The question shown (1-based) and the answers so far (index -> text, or false: skipped): this card's own.
	local st = { page = ui.use_state(1), answers = ui.use_state({} :: { [number]: string | boolean }), typed = ui.use_state("") }
	local ref = ui.ref()
	return ui.column {
		ref = ref,
		mx = 8,
		mb = 12,
		px = 14,
		pt = 10,
		pb = 14,
		gap = 8,
		rounded = T.radius.xl,
		bg = C.elevated,
		border = 1.5,
		border_color = C.accent,
		shadow = T.shadow.glow,
		role = "dialog",
		label = "Question",
		focusable = true,
		focus = { outline = 0 },
		on_mount = function(el: any)
			el:focus()
			if not M.reduced then
				anime.animate(ref, { opacity = { 0, 1 }, y = { 8, 0 }, duration = M.medium, ease = M.ease.enter })
			end
		end,
		on_key = function(e: any)
			if e.editing then
				return false
			end
			local n = tonumber(e.key)
			local opts = q.questions[st.page:peek()].options or {}
			if n and opts[n] then
				choose(st, q, opts[n])
				return true
			end
			return false
		end,
		ui.row {
			gap = 8,
			items = "center",
			ui.div { w = 8, h = 8, shrink = 0, bg = C.question },
			ui.text {
				"QUESTION",
				text_size = T.type.caps.size,
				weight = T.type.caps.weight,
				letter_spacing = T.type.caps.size * 0.08,
				color = C.text,
			},
			ui.div { grow = 1 },
			if #q.questions > 1 then pager(st, q) else nil,
			B.button { "Skip", size = "sm", tone = "ghost", text_size = 13, px = 6, on_click = function()
				choose(st, q, false)
			end },
		},
		ui.switch(function()
			return tostring(st.page:get())
		end, {}, function()
			local item = q.questions[st.page:peek()]
			local opts = {}
			for n, o in item.options or {} do
				table.insert(opts, option(st, q, n, o))
			end
			return ui.column {
				gap = 8,
				ui.text { item.question, wrap = true, text_size = T.type.body.size, line_height = 20, color = C.text, selectable = true },
				if #opts > 0 then ui.column { gap = 1, mx = -6, table.unpack(opts) } else nil,
				if item.allow_text ~= false
					then ui.input {
						label = "Your answer",
						value = st.typed,
						placeholder = if #opts > 0 then "Or type a different answer…" else "Type your answer…",
						placeholder_color = C.text_muted,
						w_full = true,
						h = 36,
						px = 12,
						rounded = T.radius.md,
						bg = C.inset,
						border = 1,
						border_color = C.line,
						focus = { border_color = C.accent },
						text_size = 13,
						color = C.text,
						caret_color = C.accent,
						on_key = function(e: any)
							if e.key == "Enter" and not string.match(st.typed:peek(), "^%s*$") then
								choose(st, q, st.typed:peek())
								return true
							end
							return false
						end,
					}
					else nil,
			}
		end),
	}
end

function Question.view(): any
	return ui.switch(function()
		local q = current()
		return if q and q.secure then q.id .. ":" .. q.secure.state elseif q then q.id else ""
	end, {
		[""] = function()
			return ui.div {}
		end,
	}, card)
end

return Question
