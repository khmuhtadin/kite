--!strict
-- Who has the browser: the tabs the open chat's agent and its subagents drive right now (`kite.activity` entries of
-- those chats that work or wait, unless the user took over). While there are any:
--   Control.pill()     above the composer: "Kite has control · google.com   Take over  Esc"
--   Control.pageBar()  under the page it drives (the page leaves it room): "Kite is using this page — <step>",
--                      Stop, "Take control  Esc"
--   Control.lit()      the active page is driven: the page card glows (shell.luau)
--   Control.glow       that glow's shadow
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Orb = require("../../kit/orb")
local H = require("../../host")
local Sub = require("../subagents")

local C, M = T.color, T.motion
local Control = {}

-- The driven tabs' activity entries, in tab order.
Control.tabs = ui.computed(function(): { any }
	local chat = H.chat:get() :: any
	if not chat or chat.taken_over then
		return {}
	end
	local mine = { [chat.id] = true }
	for _, it in Sub.flat() do
		mine[it.c.id] = true
	end
	local list = {}
	for _, a in H.activity:get() do
		if mine[a.chat] and (a.status == "working" or a.status == "waiting") then
			table.insert(list, a)
		end
	end
	return list
end)

function Control.on(): boolean
	return #Control.tabs:get() > 0
end

-- The entry of the active tab (or of a pane of its split) when it is driven.
local function shown(): any?
	local active = H.active()
	if not active then
		return nil
	end
	local split = H.split:get()
	local panes = if split.shown and table.find(split.tabs, active.id) then split.tabs else { active.id }
	-- The active pane's own entry first.
	local found = nil
	for _, a in Control.tabs:get() do
		if a.tab == active.id then
			return a
		elseif found == nil and table.find(panes, a.tab) then
			found = a
		end
	end
	return found
end

function Control.lit(): boolean
	return shown() ~= nil
end

local function host(tab: number): string
	local t = H.tab(tab)
	local url = if t then t.url else ""
	return string.gsub(string.match(url, "^%a+://([^/?#]+)") or url, "^www%.", "")
end

local function key(text: string): any
	return ui.text {
		text,
		px = 5,
		h = 17,
		line_height = 17,
		rounded = T.radius.xs,
		bg = C.inset,
		border = 1,
		border_color = C.line_subtle,
		text_size = 10.5,
		color = C.text_muted,
	}
end

local function takeOver(label: string): any
	return B.pressable {
		press_scale = 0.97,
		h = 28,
		pl = 10,
		pr = 5,
		gap = 8,
		shrink = 0,
		items = "center",
		rounded = T.radius.md,
		bg = C.raised,
		border = 1,
		border_color = C.line,
		hover = { bg = C.selected },
		role = "button",
		label = label,
		on_click = function()
			H.act("take_over")
		end,
		ui.text { label, text_size = T.type.small.size, weight = 500, color = C.text },
		key("Esc"),
	}
end

-- Esc in the panel takes the browser back while the agent drives it (`true`: handled).
function Control.key(e: any): boolean
	if e.key == "Escape" and Control.on() then
		H.act("take_over")
		return true
	end
	return false
end

local function enter(ref: any, y: number)
	if not M.reduced then
		anime.animate(ref, { opacity = { 0, 1 }, y = { y, 0 }, duration = M.medium, ease = M.ease.enter })
	end
end

function Control.pill(): any
	return ui.show(Control.on, function()
		local ref = ui.ref()
		return ui.row {
			ref = ref,
			mx = 12,
			mb = 8,
			h = 38,
			pl = 10,
			pr = 5,
			gap = 8,
			items = "center",
			rounded = T.radius.lg,
			bg = C.card,
			border = 1,
			border_color = C.line_subtle,
			role = "status",
			on_mount = function()
				enter(ref, 6)
			end,
			Orb { status = "working", size = 14 },
			ui.text { "Kite has control", shrink = 0, text_size = T.type.small.size + 0.5, weight = 500, color = C.text },
			ui.text {
				function()
					local list = Control.tabs:get()
					local extra = if #list > 1 then "  +" .. (#list - 1) else ""
					return if #list > 0 then host(list[1].tab) .. extra else ""
				end,
				shrink = 1,
				min_w = 0,
				truncate = true,
				text_size = T.type.small.size,
				color = C.text_faint,
			},
			ui.div { grow = 1 },
			takeOver("Take over"),
		}
	end)
end

-- Under the driven page: a floating bar on the page's ground. Its room is taken from the page, so it is never under
-- the web view and its buttons take clicks.
function Control.pageBar(): any
	return ui.show(Control.lit, function()
		local ref = ui.ref()
		return ui.row {
			shrink = 0,
			h = 56,
			w_full = true,
			justify = "center",
			items = "center",
			bg = C.page,
			border_sides = { 1, 0, 0, 0 },
			border_color = C.line_subtle,
			ui.row {
				ref = ref,
				h = 42,
				pl = 10,
				pr = 6,
				gap = 10,
				max_w = 560,
				min_w = 0,
				items = "center",
				rounded = T.radius.xl,
				bg = C.elevated,
				border = 1,
				border_color = C.accent_line,
				shadow = T.shadow.raised,
				role = "status",
				on_mount = function()
					enter(ref, 8)
				end,
				Orb { status = "working", size = 18 },
				ui.column {
					shrink = 1,
					min_w = 0,
					gap = 1,
					ui.text { "Kite is using this page", text_size = T.type.small.size + 0.5, weight = 500, color = C.text },
					ui.text {
						function()
							local a = shown()
							return if a and a.step then Sub.step(a.step) else "Working…"
						end,
						truncate = true,
						min_w = 0,
						text_size = T.type.small.size,
						color = C.text_muted,
					},
				},
				ui.div { w = 6, shrink = 0 },
				B.pressable {
					press_scale = 0.97,
					h = 28,
					px = 10,
					shrink = 0,
					items = "center",
					rounded = T.radius.md,
					color = C.text_secondary,
					hover = { bg = C.raised, color = C.text },
					role = "button",
					label = "Stop",
					on_click = function()
						H.act("stop_agent")
					end,
					ui.text { "Stop", text_size = T.type.small.size, weight = 500 },
				},
				takeOver("Take control"),
			},
		}
	end)
end

-- The page card's glow while its page is driven: a soft kite-orange haze around it.
function Control.glow(): { any }
	return { { blur = 22, color = C.accent_line }, { blur = 4, color = C.accent_wash } }
end

return Control
