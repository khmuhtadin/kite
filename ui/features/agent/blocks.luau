--!strict
-- Rich answer blocks (the agent's `show` tool): comparison, products, sources (a card each), checklist, table and an automation
-- proposal; and TeX in a reply, set reasonably without a TeX engine: common commands become Unicode, inline math
-- sits in italic, display math on its own centred line.
--   Blocks.block(b)        one block
--   Blocks.text(text, math)  a reply's text with its math spans
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Sh = require("../../kit/shaders")
local Toast = require("../../kit/toast")
local H = require("../../host")
local Subagents = require("../subagents")

local C = T.color
local Blocks = {}

local function host(url: string): string
	local h = string.match(url, "^%a+://([^/?#]+)") or url
	return (string.gsub(h, "^www%.", ""))
end

local function open(url: string)
	H.act("new_tab", url)
end

-- The frame every block shares: a card with an optional caps title.
local function frame(title: string?, ...: any): any
	return ui.column {
		rounded = T.radius.lg,
		border = 1,
		border_color = C.line,
		bg = C.elevated,
		overflow = "hidden",
		if title
			then ui.text {
				string.upper(title),
				px = 14,
				pt = 14,
				pb = 8,
				color = C.text_muted,
				text_size = T.type.caps.size,
				weight = T.type.caps.weight,
				letter_spacing = T.type.caps.size * 0.08,
			}
			else nil,
		...,
	}
end

-- A grid of rows: the first column a label (muted), the rest values. `head` the column titles.
local function grid(head: { string }, rows: { { string } }, firstMuted: boolean): any
	local function line(cells: { string }, header: boolean): any
		local out: { [any]: any } = { px = 14, h = if header then nil else 34, py = if header then 9 else nil, gap = 12, items = "center", bg = if header then C.raised else nil }
		for i, c in cells do
			table.insert(out, ui.text {
				c,
				grow = 1,
				basis = 0,
				min_w = 0,
				truncate = not header,
				wrap = header,
				text_size = if header then 13 else T.type.body.size,
				color = if header or (i == 1 and firstMuted) then C.text_muted else C.text,
				tabular = true,
			})
		end
		return ui.row(out)
	end
	local col: { [any]: any } = { line(head, true) }
	for _, r in rows do
		table.insert(col, line(r, false))
	end
	return ui.column(col)
end

local function comparison(d: any): any
	local head = { "" }
	for _, c in d.columns do
		table.insert(head, c)
	end
	local rows = {}
	for _, r in d.rows do
		local cells = { r.label }
		for _, v in r.values do
			table.insert(cells, v)
		end
		table.insert(rows, cells)
	end
	return frame(d.title or "Comparison", grid(head, rows, true))
end

local function tableBlock(d: any): any
	return frame(d.title, grid(d.columns, d.rows, false))
end

local function product(p: any): any
	return B.pressable {
		press_scale = 0.98,
		grow = 1,
		basis = 0,
		min_w = 150,
		direction = "column",
		items = "stretch",
		rounded = T.radius.md,
		bg = C.elevated,
		border = 1,
		border_color = C.line,
		hover = { border_color = C.line_strong },
		overflow = "hidden",
		role = "link",
		label = p.title,
		on_click = function()
			open(p.url)
		end,
		if p.image
			then ui.image { src = p.image, w_full = true, h = 96, fit = "cover", bg = C.selected }
			else ui.div(Sh.fill({
				w_full = true,
				h = 96,
				bg = C.selected,
				items = "center",
				justify = "center",
				ui.text { string.sub(p.title, 1, 1), text_size = T.type.display.size, weight = T.type.display.weight, color = C.text_muted },
			}, Sh.recipe.skeleton, C.text, 0.18)),
		ui.column {
			p = 10,
			gap = 4,
			ui.text { p.title, weight = T.type.label.weight, text_size = T.type.label.size, wrap = true, line_height = 18, lines = 2 },
			ui.row {
				gap = 6,
				items = "center",
				if p.price then ui.text { p.price, tabular = true, text_size = 13, color = C.text, weight = T.type.label.weight } else nil,
				if p.rating then ui.text { "★ " .. p.rating, text_size = 13, color = C.text_muted } else nil,
			},
			if p.note then ui.text { p.note, text_size = 13, color = C.text_muted, truncate = true } else nil,
			ui.text { host(p.url), text_size = 12, color = C.text_muted, truncate = true },
		},
	}
end

local function products(d: any): any
	local cards = {}
	for _, p in d.items do
		table.insert(cards, product(p))
	end
	return ui.row { gap = 8, flex_wrap = "wrap", table.unpack(cards) }
end

local function sources(d: any): any
	local rows = {}
	for i, s in d.items do
		table.insert(rows, B.pressable {
			press_scale = 1,
			rounded = T.radius.lg,
			bg = C.elevated,
			border = 1,
			border_color = C.line,
			px = 12,
			py = 12,
			gap = 12,
			items = "start",
			hover = { bg = C.raised },
			role = "link",
			label = s.title,
			on_click = function()
				open(s.url)
			end,
			ui.text {
				tostring(i),
				w = 24,
				h = 24,
				mt = 4,
				shrink = 0,
				rounded = T.radius.xs,
				bg = C.selected,
				color = C.text,
				align = "center",
				text_size = 12,
				weight = T.type.label.weight,
				line_height = 24,
			},
			ui.column {
				grow = 1,
				min_w = 0,
				ui.text { s.title, weight = T.type.label.weight, text_size = T.type.label.size, truncate = true },
				ui.text { host(s.url), color = C.text_muted, text_size = 12, truncate = true },
				if s.snippet then ui.text { s.snippet, pt = 4, color = C.text_muted, text_size = 13, wrap = true, line_height = 18 } else nil,
			},
		})
	end
	return ui.column { gap = 8, table.unpack(rows) }
end

local function checklist(d: any): any
	local rows: { [any]: any } = { px = 14, pb = 14, gap = 9 }
	for _, item in d.items do
		table.insert(rows, ui.row {
			gap = 10,
			items = "center",
			ui.div {
				w = 16,
				h = 16,
				shrink = 0,
				rounded = T.radius.xs,
				items = "center",
				justify = "center",
				bg = if item.done then C.accent else C.clear,
				border = if item.done then 0 else 1.5,
				border_color = C.line_strong,
				color = C.on_accent,
				if item.done then Icons.icon("check", 12) else nil,
			},
			ui.text {
				item.text,
				grow = 1,
				wrap = true,
				text_size = T.type.body.size,
				color = if item.done then C.text_muted else C.text,
			},
		})
	end
	return frame(d.title or "Checklist", ui.column(rows))
end

local function automation(d: any): any
	local confirmed = ui.use_state(false)
	return ui.column {
		p = 14,
		gap = 12,
		rounded = T.radius.lg,
		border = 1,
		border_color = C.accent_line,
		bg = C.elevated,
		ui.row {
			gap = 10,
			items = "center",
			ui.div {
				w = 28,
				h = 28,
				rounded = T.radius.md,
				bg = C.accent_wash,
				border = 1,
				border_color = C.accent_line,
				color = C.accent_text,
				items = "center",
				justify = "center",
				Icons.icon("clock", 14),
			},
			ui.column {
				grow = 1,
				min_w = 0,
				ui.text { "PROPOSED AUTOMATION", color = C.text_muted, text_size = T.type.caps.size, weight = T.type.caps.weight, letter_spacing = T.type.caps.size * 0.08 },
				ui.text { d.name, weight = T.type.title.weight, truncate = true },
			},
			ui.text { d.schedule, px = 10, h = 24, rounded = T.radius.pill, bg = C.field, tabular = true, text_size = 12, color = C.text, line_height = 24 },
		},
		ui.text { d.prompt, color = C.text_muted, text_size = T.type.body.size, wrap = true, line_height = 20 },
		ui.show(confirmed, function()
			return ui.row { gap = 8, items = "center", color = C.done, ui.div { w = 8, h = 8, bg = C.done }, ui.text { "Scheduled", text_size = 13, weight = T.type.label.weight } }
		end, function()
			return ui.row {
				gap = 8,
				B.button { "Start it", tone = "primary", h = 32, px = 16, on_click = function()
					H.act("confirm_automation", d.id)
					confirmed:set(true)
					Toast.show(d.name .. " starts on its schedule", { kind = "success" })
				end },
				B.button { "Not now", tone = "secondary", h = 32, px = 16, on_click = function()
					H.act("delete_automation", d.id)
				end },
			}
		end),
	}
end

local KINDS: { [string]: (any) -> any } = {
	comparison = comparison,
	products = products,
	sources = sources,
	checklist = checklist,
	table = tableBlock,
	automation = automation,
	subagent = Subagents.result,
}

function Blocks.block(b: any): any
	local build = KINDS[b.kind]
	if not build then
		return ui.text { "(" .. tostring(b.kind) .. ")", color = C.text_faint }
	end
	return build(b.data)
end

-- ── TeX ─────────────────────────────────────────────────────────────────────────────────────────────────────────
local SYMBOLS: { [string]: string } = {
	alpha = "α", beta = "β", gamma = "γ", delta = "δ", epsilon = "ε", theta = "θ", lambda = "λ", mu = "μ", pi = "π",
	sigma = "σ", tau = "τ", phi = "φ", omega = "ω", Delta = "Δ", Sigma = "Σ", Omega = "Ω", Pi = "Π",
	sum = "∑", prod = "∏", int = "∫", infty = "∞", sqrt = "√", cdot = "·", times = "×", div = "÷", pm = "±",
	le = "≤", leq = "≤", ge = "≥", geq = "≥", ne = "≠", neq = "≠", approx = "≈", to = "→", rightarrow = "→",
	leftarrow = "←", Rightarrow = "⇒", ["in"] = "∈", partial = "∂", nabla = "∇", forall = "∀", exists = "∃",
	ldots = "…", cdots = "⋯", quad = "  ", ["left"] = "", ["right"] = "", ["displaystyle"] = "",
}
local SUP: { [string]: string } = { ["0"] = "⁰", ["1"] = "¹", ["2"] = "²", ["3"] = "³", ["4"] = "⁴", ["5"] = "⁵",
	["6"] = "⁶", ["7"] = "⁷", ["8"] = "⁸", ["9"] = "⁹", ["+"] = "⁺", ["-"] = "⁻", n = "ⁿ", i = "ⁱ", ["("] = "⁽", [")"] = "⁾" }
local SUB: { [string]: string } = { ["0"] = "₀", ["1"] = "₁", ["2"] = "₂", ["3"] = "₃", ["4"] = "₄", ["5"] = "₅",
	["6"] = "₆", ["7"] = "₇", ["8"] = "₈", ["9"] = "₉", ["+"] = "₊", ["-"] = "₋", i = "ᵢ", n = "ₙ", ["="] = "₌" }

local function script(s: string, map: { [string]: string }, mark: string): string
	local out = ""
	for ch in string.gmatch(s, ".") do
		local m = map[ch]
		if not m then
			return mark .. "(" .. s .. ")" -- not all of it has a raised form: keep it readable
		end
		out ..= m
	end
	return out
end

-- "\frac{n(n+1)}{2}" → "n(n+1)⁄2", "x^2" → "x²", "\sum_{i=1}^n" → "∑ᵢ₌₁ⁿ".
function Blocks.tex(src: string): string
	local s = src
	s = string.gsub(s, "^%$%$", "")
	s = string.gsub(s, "%$%$$", "")
	s = string.gsub(s, "^%$", "")
	s = string.gsub(s, "%$$", "")
	s = string.gsub(s, "\\frac%s*(%b{})%s*(%b{})", function(a: string, b: string)
		return string.sub(a, 2, -2) .. "⁄" .. string.sub(b, 2, -2)
	end)
	s = string.gsub(s, "\\sqrt%s*(%b{})", function(a: string)
		return "√(" .. string.sub(a, 2, -2) .. ")"
	end)
	s = string.gsub(s, "\\text%s*(%b{})", function(a: string)
		return string.sub(a, 2, -2)
	end)
	s = string.gsub(s, "\\(%a+)", function(name: string)
		return SYMBOLS[name] or name
	end)
	s = string.gsub(s, "%^(%b{})", function(a: string)
		return script(string.sub(a, 2, -2), SUP, "^")
	end)
	s = string.gsub(s, "%^(%w)", function(a: string)
		return script(a, SUP, "^")
	end)
	s = string.gsub(s, "_(%b{})", function(a: string)
		return script(string.sub(a, 2, -2), SUB, "_")
	end)
	s = string.gsub(s, "_(%w)", function(a: string)
		return script(a, SUB, "_")
	end)
	s = string.gsub(s, "[{}]", "")
	s = string.gsub(s, "\\,", " ")
	return s
end

local function prose(text: string): any
	return ui.markdown_view { text, gap = 9, text_size = T.type.chat.size, line_height = 22, color = C.text, breaks = false }
end

local function display(src: string): any
	return ui.row {
		justify = "center",
		px = 14,
		py = 12,
		rounded = T.radius.md,
		bg = C.inset,
		ui.text { Blocks.tex(src), font = T.font.display, italic = true, text_size = 19, color = C.text, wrap = true, align = "center", selectable = true },
	}
end

-- A paragraph holding inline math: its plain runs and its math runs (italic, a faint well).
local function paragraph(text: string, spans: { any }): any
	local runs: { [any]: any } = { text_size = T.type.chat.size, line_height = 22, color = C.text, wrap = true, selectable = true }
	local at = 1
	for _, m in spans do
		if m.start > at then
			table.insert(runs, ui.span { string.sub(text, at, m.start - 1), literal = true })
		end
		table.insert(runs, ui.span {
			Blocks.tex(string.sub(text, m.start, m.stop)),
			literal = true,
			font = T.font.display,
			italic = true,
			text_size = T.type.chat.size + 1.5,
			color = C.text,
		})
		at = m.stop + 1
	end
	if at <= #text then
		table.insert(runs, ui.span { string.sub(text, at), literal = true })
	end
	return ui.rich(runs)
end

-- A reply with math: paragraphs without math stay markdown; those with inline math become rich text; display math
-- gets its own line.
function Blocks.text(text: string, math: { any }): any
	local parts: { [any]: any } = { gap = 9 }
	local at = 1
	-- Paragraph boundaries ("\n\n") and display spans cut the text into pieces.
	local function flush(stop: number)
		local piece = string.sub(text, at, stop)
		local pstart = at
		for para in string.gmatch(piece .. "\n\n", "(.-)\n\n") do
			local first = pstart
			pstart += #para + 2
			if not string.match(para, "^%s*$") then
				local inline = {}
				for _, m in math do
					if not m.display and m.start >= first and m.stop < first + #para then
						table.insert(inline, { start = m.start - first + 1, stop = m.stop - first + 1 })
					end
				end
				table.insert(parts, if #inline > 0 then paragraph(para, inline) else prose(para))
			end
		end
	end
	for _, m in math do
		if m.display then
			flush(m.start - 1)
			table.insert(parts, display(string.sub(text, m.start, m.stop)))
			at = m.stop + 1
		end
	end
	flush(#text)
	return ui.column(parts)
end

return Blocks
