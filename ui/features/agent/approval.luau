--!strict
-- The approval card, inline above the composer while the agent waits: what it wants, where it will click (a picture
-- of the page with the element outlined, and its label), the exact values (path, command, amount; some editable
-- before allowing), and Allow once / Deny, Move to Bin instead for a plain rm, and Allow for session / project where
-- kite-perm lets it be remembered. The card wears the accent line and glow; the destructive categories
-- (categories.luau: pay, send, destructive shell, config writes, computer use) wear a solid red line and no glow.
-- It takes focus as it appears: Enter allows once (not on a red card), Escape denies.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local H = require("../../host")
local Sh = require("../../kit/shaders")
local Cat = require("./categories")
local contract = require("../../host/contract")
type Approval = contract.Approval

local C, M = T.color, T.motion
local Card = {}

-- Why a card offers no "allow for session" (kite-perm: never rememberable; "tasks": always kept for the session).
local NEVER_REMEMBERED: { [string]: string } = {
	pay = "Payments always ask: this can't be remembered.",
	send = "Sending always asks: this can't be remembered.",
	shell_destructive = "Destructive commands always ask.",
	write_config = "Config changes always ask.",
	kite_settings = "Changes to Kite always ask.",
	tasks = "Your yes lasts until Kite quits.",
}

-- Values the user typed into editable rows (row key -> state), for the card on screen.
local edits: { [string]: any } = {}

local function answer(a: Approval, allow: boolean, remember: string?, to_bin: boolean?)
	local changed: { [string]: string } = {}
	for _, r in a.rows do
		local st = if r.key then edits[r.key] else nil
		if st and st:peek() ~= r.value then
			changed[r.key :: string] = st:peek()
		end
	end
	H.act("answer_approval", { id = a.id, allow = allow, remember = remember, edits = changed, to_bin = to_bin })
end

-- An editable value: a boxed field holding the agent's value, which the user may change before allowing.
local function editable(id: string, r: contract.ApprovalRow): any
	local st = ui.state("approval_edit:" .. id .. ":" .. (r.key :: string), r.value)
	edits[r.key :: string] = st
	local multiline = string.find(r.value, "\n") ~= nil or #r.value > 34
	local _, breaks = string.gsub(r.value, "\n", "")
	local lines = math.clamp(math.ceil(#r.value / 28) + breaks, 2, 8)
	local props = {
		label = r.label,
		value = st,
		grow = 1,
		basis = 0,
		min_w = 0,
		h = if multiline then lines * 18 + 14 else 32,
		wrap = multiline,
		bg = C.elevated,
		border = 1,
		border_color = C.line,
		focus = { border_color = C.accent },
		rounded = T.radius.sm,
		px = 10,
		py = if multiline then 6 else nil,
		text_size = 13,
		line_height = if multiline then 18 else nil,
		color = C.text,
		caret_color = C.accent,
	}
	return if multiline then ui.textarea(props) else ui.input(props)
end

-- The app on a computer use card ("Mail" from "Mail (com.apple.mail)").
local function appName(a: Approval): string
	for _, r in a.rows do
		if r.label == "App" then
			return (string.gsub(r.value, " %(.*%)$", ""))
		end
	end
	return "this app"
end

local function keyHint(text: string, color: string): any
	return ui.text { text, text_size = 11, weight = 400, color = color }
end

-- Where it will click: the page with the target outlined (Rust crops it); a stand-in while there is no picture.
local function preview(a: Approval): any
	local standIn = ui.div(Sh.fill({
		w_full = true,
		h_full = true,
		bg = C.inset,
		items = "center",
		justify = "center",
		ui.div {
			px = 14,
			h = 32,
			rounded = T.radius.sm,
			border = 1.5,
			border_color = C.text,
			items = "center",
			justify = "center",
			ui.text { a.target or "Target", text_size = 13, weight = T.type.label.weight, color = C.text },
		},
	}, Sh.recipe.skeleton, C.text, 0.18))
	return ui.column {
		gap = 12,
		ui.div {
			w_full = true,
			h = 150,
			rounded = T.radius.md,
			overflow = "hidden",
			border = 1,
			border_color = C.line,
			-- Under the mock there is no picture to show: the stand-in.
			if H.live then ui.image { src = a.preview :: string, w_full = true, h_full = true, fit = "cover", fallback = standIn } else standIn,
		},
		if a.target
			then ui.row {
				gap = 8,
				items = "center",
				color = C.text_muted,
				Icons.icon("eye", 12),
				ui.text { if a.category == "computer" then "Target" else "Clicks", text_size = 13, shrink = 0 },
				ui.text { a.target, text_size = 13, weight = T.type.label.weight, color = C.text, truncate = true },
			}
			else nil,
	}
end

-- The exact values; a long list or command scrolls instead of pushing the answers off screen.
local function valuesBox(rows: { any }, a: Approval): any
	local size = 0
	for _, r in a.rows do
		size += #r.value
	end
	local column = ui.column {
		gap = 4,
		pl = 14,
		pr = 6,
		py = 10,
		rounded = T.radius.md,
		bg = C.inset,
		selectable = true,
		table.unpack(rows),
	}
	return if size > 400 or #rows > 6 then ui.scroll { max_h = 260, rounded = T.radius.md, column } else column
end

function Card.card(a: Approval): any
	local cat = Cat.info(a.category)
	local tint = Cat.tint(a.category)
	local danger = cat.tint == "danger"
	local ref = ui.ref()
	local rows = {}
	table.clear(edits)
	for _, r in a.rows do
		table.insert(rows, ui.row {
			gap = 8,
			items = if r.key then "center" else "start",
			ui.text { r.label, w = 76, shrink = 0, color = C.text_muted, text_size = 13, line_height = 18, py = if r.key then 0 else 6 },
			if r.key then editable(a.id, r) else ui.text {
				r.value,
				grow = 1,
				basis = 0,
				px = 10,
				py = 6,
				wrap = true,
				text_size = 13,
				line_height = 18,
				color = C.text,
			},
		})
	end
	local editableCount = 0
	for _, r in a.rows do
		if r.key then
			editableCount += 1
		end
	end
	return ui.column {
		ref = ref,
		mx = 8,
		mb = 12,
		p = 20,
		gap = 14,
		rounded = T.radius.xl,
		bg = tint.surface,
		border = 1,
		border_color = tint.line,
		-- The accent card carries the view's one glow; a red card sits on a plain neutral shadow.
		shadow = if danger then T.shadow.raised else T.shadow.glow,
		role = "dialog",
		label = a.headline,
		focusable = true,
		focus = { outline = 0 },
		on_mount = function(el: any)
			el:focus()
		end,
		on_key = function(e: any)
			if e.key == "Enter" and not e.editing and not danger then
				answer(a, true, nil)
				return true
			elseif e.key == "Escape" then
				answer(a, false, nil)
				return true
			end
			return false
		end,
		-- What it wants.
		ui.row {
			gap = 12,
			items = "center",
			ui.div {
				w = 40,
				h = 40,
				shrink = 0,
				rounded = T.radius.md,
				bg = tint.wash,
				color = if danger then C.danger else C.text,
				items = "center",
				justify = "center",
				Icons.icon(cat.icon, 16),
			},
			ui.column {
				grow = 1,
				min_w = 0,
				gap = 4,
				ui.text {
					string.upper(cat.label),
					text_size = T.type.caps.size,
					weight = T.type.caps.weight,
					letter_spacing = T.type.caps.size * 0.08,
					color = tint.ink,
				},
				ui.text { a.headline, weight = T.type.title.weight, text_size = T.type.title.size, wrap = true },
			},
		},
		-- Where it will click.
		if a.preview then preview(a) else nil,
		-- The exact values.
		valuesBox(rows, a),
		if editableCount > 0
			then ui.text { "The boxed values can be edited before you allow.", text_size = 12, color = C.text_muted, wrap = true }
			else nil,
		-- The answers.
		ui.row {
			gap = 8,
			B.button {
				tone = if danger then "danger" else "primary",
				grow = 1,
				basis = 0,
				on_click = function()
					answer(a, true, nil)
				end,
				ui.text { if a.category == "tasks" then "Allow" else "Allow once" },
				if danger then nil else keyHint("↵", C.on_accent),
			},
			B.button {
				tone = "secondary",
				grow = 1,
				basis = 0,
				on_click = function()
					answer(a, false, nil)
				end,
				ui.text { "Deny" },
				keyHint("esc", C.text_muted),
			},
		},
		if a.bin
			then B.button { "Move to Bin instead", tone = "secondary", icon = "trash", on_click = function()
				answer(a, true, nil, true)
			end }
			else nil,
		-- Computer use: one app, until Kite quits.
		if a.category == "computer"
			then B.button { "Allow " .. appName(a) .. " for this session", tone = "ghost", size = "sm", text_size = 13, on_click = function()
				answer(a, true, "session")
			end }
		elseif a.rememberable
			then ui.row {
				gap = 8,
				B.button { "Allow for session", tone = "ghost", size = "sm", text_size = 13, grow = 1, basis = 0, on_click = function()
					answer(a, true, "session")
				end },
				B.button { "Allow for project", tone = "ghost", size = "sm", text_size = 13, grow = 1, basis = 0, on_click = function()
					answer(a, true, "project")
				end },
			}
			else ui.row {
				gap = 8,
				justify = "center",
				items = "center",
				color = C.text_muted,
				Icons.icon("shield", 12),
				ui.text { NEVER_REMEMBERED[a.category] or "This always asks: it can't be remembered.", text_size = 12, shrink = 1, min_w = 0, wrap = true },
			},
	}
end

-- The open chat's pending approval, entering and leaving with the overlay motion.
function Card.view(): any
	return ui.presence(function()
		local chat = H.chat:get()
		return if chat and chat.pending then chat.pending.id else nil
	end, function(_id: string)
		local chat = H.chat:peek()
		return Card.card((chat :: any).pending)
	end, {
		enter = { opacity = { 0, 1 }, y = { 10, 0 }, scale = { 0.98, 1 }, duration = M.medium, ease = M.ease.enter },
		exit = { opacity = { 1, 0 }, y = { 0, 4 }, scale = { 1, 0.98 }, duration = M.exit, ease = M.ease.exit },
	})
end

return Card
