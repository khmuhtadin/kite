--!strict
-- The page you're on, in the panel: the summary card (`kite.page_summary`: working, done or failed) and "Ask about
-- this page" (the composer's page chip comes back, so the page goes with the next message).
--   Page.summary()   the last summary, above the composer, until closed
--   Page.starter()   the active tab with Summarize and Ask, for a new chat
--   Page.asking      set: the composer attaches the active tab again and takes the keyboard
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Sh = require("../../kit/shaders")
local H = require("../../host")

local C, M = T.color, T.motion
local Page = {}

Page.asking = ui.state("ask_about_page", false)
local closed = ui.state("summary_closed", "")

local function host(url: string): string
	local h = string.match(url, "^%a+://([^/?#]+)") or url
	return (string.gsub(h, "^www%.", ""))
end

local function key(s: any): string
	return s.url .. "#" .. s.status .. "#" .. #s.text
end

local function skeleton(): any
	local function line(w: string): any
		return ui.div(Sh.fill({ h = 11, w = w, rounded = T.radius.xs, bg = C.raised }, Sh.recipe.skeleton, C.accent, 0.35))
	end
	return ui.column { gap = 8, py = 2, line("92%"), line("80%"), line("64%") }
end

local function card(): any
	local s = H.page_summary:peek() :: any
	return ui.column {
		mx = 12,
		mb = 10,
		p = 14,
		gap = 10,
		rounded = T.radius.xl,
		bg = C.elevated,
		border = 1,
		border_color = if s.status == "error" then C.danger_line else C.line,
		shadow = T.shadow.raised,
		ui.row {
			gap = 10,
			items = "center",
			ui.div {
				w = 28,
				h = 28,
				shrink = 0,
				rounded = T.radius.sm,
				bg = C.inset,
				border = 1,
				border_color = C.line_subtle,
				color = C.accent_text,
				items = "center",
				justify = "center",
				Icons.icon("globe", 14),
			},
			ui.column {
				grow = 1,
				min_w = 0,
				gap = 1,
				ui.text {
					if s.status == "working" then "SUMMARIZING" elseif s.status == "error" then "COULDN'T SUMMARIZE" else "PAGE SUMMARY",
					text_size = T.type.caps.size,
					weight = T.type.caps.weight,
					letter_spacing = 0.8,
					color = if s.status == "error" then C.danger_text else C.accent_text,
				},
				ui.text { if s.title ~= "" then s.title else host(s.url), weight = 600, truncate = true, text_size = T.type.label.size },
			},
			B.icon { icon = "close", size = 13, tooltip = "Close", on_click = function()
				closed:set(key(s))
			end },
		},
		if s.status == "working"
			then skeleton()
			elseif s.status == "error" then ui.text { s.text, color = C.danger_text, wrap = true, text_size = T.type.small.size }
			else ui.column {
				max_h = 170,
				overflow = "hidden",
				ui.markdown_view { s.text, gap = 8, text_size = T.type.label.size, line_height = 20, color = C.text_secondary, breaks = false },
			},
		if s.status == "done"
			then ui.row {
				gap = 6,
				B.button { "Ask a follow-up", tone = "ghost", size = "sm", icon = "compose", on_click = function()
					Page.asking:set(true)
					closed:set(key(s))
				end },
				ui.div { grow = 1 },
				ui.text { host(s.url), color = C.text_faint, text_size = 11.5, truncate = true, max_w = 140 },
			}
			else nil,
	}
end

function Page.summary(): any
	return ui.presence(function()
		local s = H.page_summary:get()
		if not s or key(s) == closed:get() then
			return nil
		end
		return key(s)
	end, card, {
		enter = { opacity = { 0, 1 }, y = { 8, 0 }, duration = M.medium, ease = M.ease.enter },
		exit = { opacity = { 1, 0 }, y = { 0, 4 }, duration = M.exit, ease = M.ease.exit },
	})
end

-- A new chat: the page you have open, to summarize or ask about.
function Page.starter(): any
	return ui.show(function()
		return H.active() ~= nil
	end, function()
		return ui.row {
			w_full = true,
			max_w = 340,
			h = 52,
			pl = 12,
			pr = 6,
			gap = 10,
			items = "center",
			rounded = T.radius.lg,
			bg = C.card,
			border = 1,
			border_color = C.line_subtle,
			ui.div { color = C.accent_text, Icons.icon("globe", 15) },
			ui.column {
				grow = 1,
				min_w = 0,
				gap = 1,
				ui.text { "This page", text_size = 11, weight = 600, letter_spacing = 0.4, color = C.text_muted },
				ui.text {
					function()
						local t = H.active()
						return if t then t.title else ""
					end,
					truncate = true,
					text_size = T.type.label.size,
					weight = 500,
				},
			},
			B.button { "Summarize", tone = "ghost", size = "sm", on_click = function()
				H.act("summarize_page")
			end },
			B.button { "Ask", size = "sm", on_click = function()
				Page.asking:set(true)
			end },
		}
	end)
end

return Page
