--!strict
-- The approval card, inline above the composer while the agent waits: what it wants, the exact values (path,
-- command, amount), and Allow once / Allow for session / Allow for project / Deny. Pay, destructive shell and
-- config writes are tinted red, send and page scripts amber. It takes focus as it appears: Enter allows once, Escape denies.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local H = require("../../host")
local contract = require("../../host/contract")
type Approval = contract.Approval

local C, M = T.color, T.motion
local Card = {}

local CATEGORIES: { [string]: { label: string, icon: string, tint: string? } } = {
	read = { label = "Read", icon = "eye" },
	read_outside = { label = "Read · outside project", icon = "eye" },
	write_in_project = { label = "Write · project", icon = "pencil" },
	write_outside = { label = "Write · outside project", icon = "pencil" },
	write_config = { label = "Settings", icon = "warning", tint = "danger" },
	shell = { label = "Shell", icon = "terminal" },
	shell_destructive = { label = "Destructive", icon = "warning", tint = "danger" },
	send = { label = "Send", icon = "mail", tint = "warning" },
	pay = { label = "Payment", icon = "card", tint = "danger" },
	signin = { label = "Sign in", icon = "key" },
	browse = { label = "Browse", icon = "globe" },
	script = { label = "Script", icon = "terminal", tint = "warning" },
}

local TINTS = {
	danger = { ink = C.danger, wash = C.danger_wash, line = C.danger_line, surface = C.danger_surface },
	warning = { ink = C.warning, wash = C.warning_wash, line = C.warning_line, surface = C.warning_surface },
	none = { ink = C.accent_text, wash = C.accent_wash, line = C.line, surface = C.elevated },
}

local function answer(a: Approval, allow: boolean, remember: string?)
	H.act("answer_approval", { id = a.id, allow = allow, remember = remember })
end

local function keyHint(text: string, dark: boolean): any
	return ui.text {
		text,
		text_size = 11,
		font = T.font.mono,
		color = if dark then C.on_accent else C.text_muted,
		opacity = 0.6,
	}
end

function Card.card(a: Approval): any
	local cat = CATEGORIES[a.category] or { label = a.category, icon = "shield" }
	local tint = TINTS[cat.tint or "none"]
	local ref = ui.ref()
	local rows = {}
	for _, r in a.rows do
		table.insert(rows, ui.row {
			gap = 12,
			items = "start",
			ui.text { r.label, w = 68, shrink = 0, color = C.text_muted, text_size = T.type.small.size, mt = 1 },
			ui.text {
				r.value,
				grow = 1,
				basis = 0,
				wrap = true,
				font = T.font.mono,
				text_size = T.type.mono.size,
				line_height = 19,
				color = C.text,
			},
		})
	end
	return ui.column {
		ref = ref,
		mx = 12,
		mb = 10,
		p = 14,
		gap = 14,
		rounded = T.radius.xl,
		bg = tint.surface,
		border = 1,
		border_color = tint.line,
		shadow = T.shadow.raised,
		role = "dialog",
		label = a.headline,
		focusable = true,
		focus = { outline = 0 },
		on_mount = function(el: any)
			el:focus()
		end,
		on_key = function(e: any)
			if e.key == "Enter" and not e.editing then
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
			gap = 10,
			items = "center",
			ui.div {
				w = 34,
				h = 34,
				shrink = 0,
				rounded = T.radius.md,
				bg = tint.wash,
				border = 1,
				border_color = tint.line,
				color = tint.ink,
				items = "center",
				justify = "center",
				Icons.icon(cat.icon, 16),
			},
			ui.column {
				grow = 1,
				gap = 3,
				ui.text {
					string.upper(cat.label),
					text_size = T.type.caps.size,
					weight = T.type.caps.weight,
					letter_spacing = 0.8,
					color = tint.ink,
				},
				ui.text { a.headline, weight = 600, text_size = T.type.title.size - 0.5, truncate = true },
			},
		},
		-- The exact values.
		ui.column {
			gap = 8,
			px = 12,
			py = 11,
			rounded = T.radius.md,
			bg = C.inset,
			border = 1,
			border_color = C.line_subtle,
			selectable = true,
			table.unpack(rows),
		},
		-- The answers.
		ui.column {
			gap = 6,
			ui.row {
				gap = 6,
				B.button {
					tone = if cat.tint == "danger" then "danger" else "primary",
					grow = 1,
					basis = 0,
					on_click = function()
						answer(a, true, nil)
					end,
					ui.text { "Allow once" },
					keyHint("↵", cat.tint ~= "danger"),
				},
				B.button {
					tone = "secondary",
					grow = 1,
					basis = 0,
					on_click = function()
						answer(a, false, nil)
					end,
					ui.text { "Deny" },
					keyHint("esc", false),
				},
			},
			if a.rememberable
				then ui.row {
					gap = 6,
					B.button { "Allow for session", tone = "ghost", size = "sm", grow = 1, basis = 0, on_click = function()
						answer(a, true, "session")
					end },
					B.button { "Allow for project", tone = "ghost", size = "sm", grow = 1, basis = 0, on_click = function()
						answer(a, true, "project")
					end },
				}
				else ui.text {
					"Payments always ask: this can't be remembered.",
					align = "center",
					text_size = T.type.small.size,
					color = C.text_muted,
					pt = 2,
				},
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
