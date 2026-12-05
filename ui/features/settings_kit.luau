--!strict
-- Settings building blocks: a page (serif title, a line on what it's for), tracked section labels, cards of rows
-- with hairlines between them, a row (lead, title and note, the control at the right), pills and empty notes.
local T = require("../kit/tokens")
local Icons = require("../kit/icons")

local C, M = T.color, T.motion
local K = {}

function K.page(title: string, note: string, ...: any): any
	return ui.column {
		gap = 22,
		ui.column {
			gap = 6,
			ui.text { title, font = T.font.display, text_size = T.type.heading.size + 3, weight = T.type.heading.weight },
			ui.text { note, color = C.text_muted, wrap = true, line_height = 21, max_w = 500 },
		},
		...,
	}
end

-- A small tracked label over a card.
function K.label(text: string, right: any?): any
	return ui.row {
		pl = 2,
		mb = -12,
		items = "center",
		ui.text {
			string.upper(text),
			grow = 1,
			color = C.text_muted,
			text_size = T.type.caps.size,
			weight = T.type.caps.weight,
			letter_spacing = 0.8,
		},
		right,
	}
end

local function frame(tint: string?): { [any]: any }
	return {
		rounded = T.radius.lg,
		border = 1,
		border_color = tint or C.line_subtle,
		bg = C.card,
		overflow = "hidden",
	}
end

-- Rows in a card, a hairline between each.
function K.card(rows: { any }): any
	local node = frame()
	local first = true
	for _, r in rows do
		if r then
			if not first then
				table.insert(node, ui.div { h = 1, mx = 16, bg = C.line_subtle })
			end
			first = false
			table.insert(node, r)
		end
	end
	return ui.column(node)
end

-- A list card over a shared list (`ui.each`); each row draws the hairline under itself.
function K.listCard(list: any, build: (any) -> any, key: (any) -> any): any
	local node = frame()
	table.insert(node, ui.each(list, function(item: any)
		return ui.column { build(item), ui.div { h = 1, mx = 16, mb = -1, bg = C.line_subtle } }
	end, {
		key = key,
		enter = { opacity = { 0, 1 }, duration = M.medium },
		exit = { opacity = { 1, 0 }, duration = M.exit },
	}))
	return ui.column(node)
end

-- A row: an optional lead (icon, chip), its title and note, and the control at the right.
function K.row(props: { title: any, note: any?, lead: any?, control: any?, mono_note: boolean? }): any
	return ui.row {
		px = 16,
		py = 14,
		gap = 14,
		items = "center",
		props.lead,
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 4,
			ui.text { props.title, weight = 500, text_size = T.type.label.size + 0.5, truncate = true },
			if props.note
				then ui.text {
					props.note,
					color = C.text_muted,
					text_size = T.type.small.size,
					wrap = not props.mono_note,
					truncate = props.mono_note,
					font = if props.mono_note then T.font.mono else nil,
					line_height = 18,
				}
				else nil,
		},
		props.control,
	}
end

function K.iconTile(icon: string, ink: string?, wash: string?): any
	return ui.div {
		w = 34,
		h = 34,
		shrink = 0,
		rounded = T.radius.md,
		items = "center",
		justify = "center",
		bg = wash or C.raised,
		color = ink or C.text_secondary,
		Icons.icon(icon, 17),
	}
end

-- A status pill: a dot and a word.
function K.pill(text: string, ink: string, wash: string): any
	return ui.row {
		h = 24,
		px = 9,
		gap = 6,
		shrink = 0,
		items = "center",
		rounded = T.radius.pill,
		bg = wash,
		ui.div { w = 6, h = 6, rounded = T.radius.pill, bg = ink },
		ui.text { text, color = ink, text_size = T.type.small.size, weight = 500 },
	}
end

function K.emptyNote(title: string, note: string): any
	return K.card({
		ui.column {
			px = 18,
			py = 18,
			gap = 5,
			ui.text { title, weight = 500 },
			ui.text { note, color = C.text_muted, text_size = T.type.small.size, wrap = true, line_height = 18 },
		},
	})
end

-- A callout inside or under a card: an icon and a few lines. tone "danger" | "warning" | nil (neutral).
function K.callout(text: string, tone: string?): any
	local ink = if tone == "danger" then C.danger_text elseif tone == "warning" then C.warning else C.text_secondary
	local wash = if tone == "danger" then C.danger_wash elseif tone == "warning" then C.warning_wash else C.inset
	local line = if tone == "danger" then C.danger_line elseif tone == "warning" then C.warning_line else C.line_subtle
	return ui.row {
		px = 12,
		py = 11,
		gap = 10,
		items = "start",
		rounded = T.radius.md,
		bg = wash,
		border = 1,
		border_color = line,
		color = ink,
		ui.div { mt = 2, Icons.icon(if tone then "warning" else "info", 15) },
		ui.text { text, grow = 1, wrap = true, line_height = 19, text_size = T.type.small.size },
	}
end

-- A multiline field in the settings look.
function K.textarea(props: { label: string, value: any, placeholder: string?, h: number?, mono: boolean? }): any
	return ui.textarea {
		label = props.label,
		value = props.value,
		placeholder = props.placeholder,
		placeholder_color = C.text_faint,
		wrap = true,
		w_full = true,
		h = props.h or 96,
		px = 12,
		py = 9,
		rounded = T.radius.md,
		bg = C.inset,
		border = 1,
		border_color = C.line,
		focus = { border_color = C.accent },
		color = C.text,
		caret_color = C.accent,
		font = if props.mono then T.font.mono else nil,
		text_size = if props.mono then T.type.mono.size else T.type.body.size,
		line_height = if props.mono then 19 else 21,
	}
end

-- "3m ago", "2 days ago", "in 4h".
function K.ago(t: number?): string
	if not t then
		return "never"
	end
	local d = os.time() - t
	local future = d < 0
	d = math.abs(d)
	local s = if d < 60 then "now"
		elseif d < 3600 then math.floor(d / 60) .. "m"
		elseif d < 86400 then math.floor(d / 3600) .. "h"
		else math.floor(d / 86400) .. "d"
	if s == "now" then
		return s
	end
	return if future then "in " .. s else s .. " ago"
end

return K
