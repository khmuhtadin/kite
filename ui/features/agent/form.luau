--!strict
-- The agent's form (`kite.chat.question.form`, its `ask_form` call waits on it), docked above the composer like a
-- question: the title and "Shared with your agent", one field per detail (pairs like first/last name side by side),
-- "Save to Kite Vault" (on: next time the same kind comes pre-filled), Cancel and Send. Values a vault save left come
-- pre-filled. Answered with answer_question { id, answers: one per field, save }; Cancel sends no answers.
-- A `private` form (kite-mcp `card_add`) goes to Kite's vault only: it says the agent never sees it, has no save
-- switch (it is always kept) and hides `secure` fields as they are typed.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Field = require("../../kit/field")
local Toggle = require("../../kit/toggle")
local Icons = require("../../kit/icons")
local H = require("../../host")

local C, M = T.color, T.motion
local Form = {}

-- Keys shown beside the one before them.
local PAIR = { last_name = true, region = true, country = true, cvc = true }

local function filled(form: any, values: { any }): boolean
	for i, f in form.fields do
		if not f.optional and string.match(values[i]:get(), "^%s*$") then
			return false
		end
	end
	return true
end

function Form.card(q: any): any
	local form = q.form
	local values = {}
	for i, f in form.fields do
		values[i] = ui.use_state(f.value or "")
	end
	local private = form.private == true
	local save = ui.use_state(true)
	local ref = ui.ref()

	local function send()
		if not filled(form, values) then
			return
		end
		local list = {}
		for i in form.fields do
			local v = values[i]:peek()
			table.insert(list, if string.match(v, "^%s*$") then false else v)
		end
		H.act("answer_question", { id = q.id, answers = list, save = save:peek() })
	end

	local rows = {}
	for i, f in form.fields do
		local field = Field {
			label = if f.optional then f.label .. " (optional)" else f.label,
			value = values[i],
			secure = f.secure == true,
			mono = f.key == "number",
			grow = 1,
			on_enter = send,
		}
		local prev = rows[#rows]
		if PAIR[f.key] and prev and prev.single then
			rows[#rows] = { single = false, node = ui.row { gap = 12, prev.field, field } }
		else
			table.insert(rows, { single = true, field = field, node = ui.row { field } })
		end
	end
	local nodes = {}
	for _, r in rows do
		table.insert(nodes, r.node)
	end

	return ui.column {
		ref = ref,
		mx = 8,
		mb = 12,
		px = 16,
		pt = 14,
		pb = 14,
		gap = 14,
		rounded = T.radius.xl,
		bg = C.elevated,
		border = 1.5,
		border_color = C.accent,
		shadow = T.shadow.glow,
		role = "dialog",
		label = form.title,
		on_mount = function()
			if not M.reduced then
				anime.animate(ref, { opacity = { 0, 1 }, y = { 8, 0 }, duration = M.medium, ease = M.ease.enter })
			end
		end,
		ui.row {
			gap = 10,
			items = "center",
			ui.div {
				w = 32,
				h = 32,
				shrink = 0,
				rounded = T.radius.sm,
				bg = C.raised,
				justify = "center",
				items = "center",
				color = C.accent_text,
				Icons.icon(if form.kind == "card" then "card" else "lock", 16),
			},
			ui.column {
				gap = 2,
				grow = 1,
				min_w = 0,
				ui.text { form.title, wrap = true, text_size = T.type.body.size, weight = 600, color = C.text },
				ui.text {
					(if form.site ~= "" then "For " .. form.site .. " · " else "")
						.. (if private then "kept in Kite Vault, your agent never sees it" else "shared with your agent. Never enter passwords, keys or codes."),
					wrap = true,
					text_size = 12,
					color = C.text_muted,
				},
			},
		},
		ui.column { gap = 12, table.unpack(nodes) },
		if private then nil else ui.row {
			gap = 12,
			px = 12,
			py = 10,
			items = "center",
			rounded = T.radius.md,
			bg = C.raised,
			ui.column {
				gap = 2,
				grow = 1,
				min_w = 0,
				ui.text { "Save to Kite Vault", text_size = T.type.body.size, color = C.text },
				ui.text { "Next time, Kite fills these in for you", text_size = 12, color = C.text_muted },
			},
			Toggle { label = "Save to Kite Vault", on = save, on_change = function(v: boolean)
				save:set(v)
			end },
		},
		ui.row {
			gap = 8,
			justify = "end",
			B.button { "Cancel", tone = "ghost", on_click = function()
				H.act("answer_question", { id = q.id, answers = {}, save = false })
			end },
			B.button { if private then "Save card" else "Send", tone = "primary", disabled = function()
				return not filled(form, values)
			end, on_click = send },
		},
	}
end

return Form
