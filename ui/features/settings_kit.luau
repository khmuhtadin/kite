--!strict
-- Settings pages share titles, section eyebrows, cards and rows.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Toggle = require("../kit/toggle")
local Segmented = require("../kit/segmented")
local Menu = require("../kit/menu")

local C, M = T.color, T.motion
local K = {}

local GROUP_R = T.radius.card

local function read(v: any): any
	if type(v) == "function" then
		return v()
	elseif type(v) == "table" or type(v) == "userdata" then
		return v:get()
	end
	return v
end

function K.page(title: string, note: string?, ...: any): any
	return ui.column {
		w_full = true,
		gap = 16,
		ui.column {
			gap = 16,
			ui.text { title, font = T.font.display, text_size = T.type.display.size, weight = T.type.display.weight, line_height = 40, letter_spacing = -0.02 * T.type.display.size },
			if note then ui.text { note, color = C.text_muted, wrap = true, line_height = 20, text_size = T.type.body.size } else nil,
		},
		...,
	}
end

local function heading(title: string, action: any?): any
	return ui.row {
		w_full = true,
		items = "center",
		ui.text { string.upper(title), grow = 1, color = C.text_muted, text_size = T.type.caps.size, weight = T.type.caps.weight, letter_spacing = 0.88, line_height = 16 },
		action,
	}
end

function K.section(props: { [any]: any }): any
	local node: { [any]: any } = { w_full = true, gap = 8, heading(props.title, props.action) }
	for _, child in ipairs(props) do
		table.insert(node, child)
	end
	return ui.column(node)
end

-- A heading over the page's next child, pulled down to it as a section's heading sits over its group.
function K.label(text: string, right: any?): any
	return ui.column { w_full = true, mb = -10, heading(text, right) }
end

local function frame(): { [any]: any }
	return { w_full = true, rounded = GROUP_R, bg = C.card, shadow = T.shadow.card, overflow = "hidden" }
end

-- Rows in a card, a hairline between each.
function K.card(rows: { any }): any
	local node = frame()
	local first = true
	for _, r in rows do
		if r then
			if not first then
				table.insert(node, ui.div { h = 1, bg = C.line })
			end
			first = false
			table.insert(node, r)
		end
	end
	return ui.column(node)
end
K.group = K.card

-- A list card over a shared list (`ui.each`); each row draws the hairline under itself.
function K.listCard(list: any, build: (any) -> any, key: (any) -> any): any
	local node = frame()
	table.insert(node, ui.each(list, function(item: any)
		return ui.column { build(item), ui.div { h = 1, mb = -1, bg = C.line } }
	end, {
		key = key,
		enter = { opacity = { 0, 1 }, duration = M.medium },
		exit = { opacity = { 1, 0 }, duration = M.exit },
	}))
	return ui.column(node)
end

-- A row: an optional lead (icon, chip), its title and note, and the control(s) at the right.
function K.row(props: {
	title: any,
	note: any?,
	lead: any?,
	control: any?,
	controls: { any }?,
	on_click: (() -> ())?,
	chevron: boolean?,
	disabled: any?,
	mono_note: boolean?,
	py: number?,
}): any
	local slots: { [any]: any } = { gap = 8, items = "center", shrink = 0 }
	if props.control then
		table.insert(slots, props.control)
	end
	for _, c in props.controls or {} do
		table.insert(slots, c)
	end
	if props.chevron then
		table.insert(slots, ui.div { color = C.text_faint, Icons.icon("chevron_right", 14) })
	end
	local off = props.disabled
	local node: { [any]: any } = {
		w_full = true,
		px = 20,
		py = props.py or 14,
		min_h = 48,
		gap = 12,
		items = "center",
		opacity = if off
			then function()
				return if read(off) then 0.45 else 1
			end
			else nil,
	}
	if props.lead then
		table.insert(node, ui.div { shrink = 0, props.lead })
	end
	table.insert(node, ui.column {
		grow = 1,
		basis = 0,
		min_w = 0,
		gap = 2,
		ui.text { props.title, text_size = T.type.body.size, weight = 600, line_height = 20, truncate = true },
		if props.note
			then ui.text {
				props.note,
				color = C.text_muted,
				text_size = T.type.small.size + 0.5,
				wrap = not props.mono_note,
				truncate = props.mono_note,
				font = if props.mono_note then T.font.mono else nil,
				line_height = 18,
			}
			else nil,
	})
	table.insert(node, ui.row(slots))
	local click = props.on_click
	if click then
		node.hover = { bg = C.raised }
		node.cursor = "pointer"
		node.on_click = function()
			if not (off and read(off)) then
				click()
			end
		end
	end
	return ui.row(node)
end

function K.switch(props: { label: string, on: any, on_change: (boolean) -> (), tone: string? }): any
	return Toggle(props)
end

-- A switch row; the whole row flips it.
function K.toggleRow(props: { title: string, note: any?, on: any, on_change: (boolean) -> (), disabled: any?, lead: any?, py: number? }): any
	return K.row {
		py = props.py,
		title = props.title,
		note = props.note,
		lead = props.lead,
		disabled = props.disabled,
		on_click = function()
			props.on_change(not read(props.on))
		end,
		control = Toggle { label = props.title, on = props.on, on_change = props.on_change },
	}
end

-- A dropdown: the chosen option's label and a chevron; the menu lists the options ({ value, label, detail? }; the
-- detail muted at the right), a check by the chosen one. `open`: a state of the caller's that opens it.
function K.select(props: { label: string, value: any, options: { { any } }, on_pick: (any) -> (), w: number?, open: any? }): any
	local open = props.open or ui.state("settings_select_" .. props.label, false)
	local items: { any } = {}
	for _, o in props.options do
		table.insert(items, Menu.item {
			label = o[2],
			detail = o[3],
			checked = function()
				return read(props.value) == o[1]
			end,
			on_click = function()
				open:set(false)
				props.on_pick(o[1])
			end,
		})
	end
	local node: { [any]: any } = {
		open = open,
		label = props.label,
		w = math.max(props.w or 0, 240),
		anchor = B.pressable {
			press_scale = 1,
			h = 32,
			pl = 12,
			pr = 12,
			gap = 6,
			shrink = 0,
			min_w = props.w,
			rounded = T.radius.md,
			bg = C.field,
			hover = { bg = C.selected },
			role = "button",
			label = props.label,
			focusable = true,
			text_size = T.type.small.size + 0.5,
			weight = 600,
			on_click = function()
				open:set(not open:peek())
			end,
			ui.text {
				function()
					local v = read(props.value)
					for _, o in props.options do
						if o[1] == v then
							return o[2]
						end
					end
					return ""
				end,
				grow = 1,
				truncate = true,
			},
			ui.div { color = C.text_muted, Icons.icon("chevron_down", 13) },
		},
	}
	for _, item in items do
		table.insert(node, item)
	end
	return Menu.menu(node)
end

function K.segmented(props: { label: string, value: any, options: { { any } }, on_pick: (any) -> () }): any
	return Segmented {
		label = props.label,
		value = function()
			return read(props.value)
		end,
		options = props.options,
		on_pick = props.on_pick,
	}
end

function K.action(props: { label: string, on_click: () -> (), tone: string?, icon: string? }): any
	return B.button { size = "sm", h = 32, text_size = 13, tone = props.tone, icon = props.icon, on_click = props.on_click, props.label }
end

function K.link(props: { label: string, on_click: () -> (), icon: string? }): any
	return B.pressable {
		press_scale = 1,
		gap = 4,
		color = C.text_muted,
		hover = { color = C.text },
		role = "button",
		label = props.label,
		focusable = true,
		on_click = props.on_click,
		ui.text { props.label, text_size = T.type.small.size + 0.5 },
		if props.icon then Icons.icon(props.icon, 12) else nil,
	}
end

function K.hint(text: any): any
	return ui.text { text, color = C.text_muted, text_size = T.type.small.size + 0.5 }
end

function K.iconTile(icon: string, ink: string?, wash: string?): any
	return ui.div {
		w = 32,
		h = 32,
		shrink = 0,
		rounded = T.radius.md,
		items = "center",
		justify = "center",
		bg = wash or C.raised,
		color = ink or C.text_secondary,
		Icons.icon(icon, 16),
	}
end

-- A status pill: a sharp square and a word.
function K.pill(text: string, ink: string, wash: string): any
	return ui.row {
		h = 28,
		px = 10,
		gap = 6,
		shrink = 0,
		items = "center",
		rounded = T.radius.pill,
		bg = wash,
		ui.div { w = 8, h = 8, bg = ink },
		ui.text { text, color = ink, text_size = T.type.small.size, weight = 500 },
	}
end

function K.emptyNote(title: string, note: string): any
	return K.card({
		ui.column {
			px = 20,
			py = 16,
			gap = 3,
			ui.text { title },
			ui.text { note, color = C.text_muted, text_size = T.type.small.size + 0.5, wrap = true, line_height = 17 },
		},
	})
end

-- A callout inside or under a card: an icon and a few lines. tone "danger" | "warning" | nil (neutral).
function K.callout(text: string, tone: string?): any
	local ink = if tone == "danger" then C.danger_text elseif tone == "warning" then C.warning else C.text_secondary
	local wash = if tone == "danger" then C.danger_wash elseif tone == "warning" then C.warning_wash else C.inset
	local line = if tone == "danger" then C.danger_line elseif tone == "warning" then C.warning_line else C.line
	return ui.row {
		px = 16,
		py = 13,
		gap = 10,
		items = "start",
		rounded = T.radius.card,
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
		bg = if props.mono then C.inset else C.elevated,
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
