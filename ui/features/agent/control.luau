--!strict
-- Who has the browser: the tabs the open chat's agent and its subagents drive right now (`kite.activity` entries of
-- those chats that work or wait, unless the user took over). While there are any:
--   Control.pill()     above the composer: "Kite has control · google.com   Take over  Esc"
--   Control.pageBar()  floating over the bottom of the page it drives: "Kite is using this page — <step>",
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
		px = 6,
		h = 20,
		line_height = 20,
		rounded = T.radius.xs,
		bg = C.window,
		text_size = 11,
		color = C.text_muted,
	}
end

-- `bare`: without the Esc hint (the narrow page bar).
local function takeOver(label: string, bare: boolean?): any
	return B.pressable {
		press_scale = 0.97,
		h = 33,
		pl = 12,
		pr = if bare then 12 else 7,
		gap = 10,
		shrink = 0,
		items = "center",
		rounded = T.radius.md,
		bg = C.field,
		hover = { bg = C.glass_hover },
		role = "button",
		label = label,
		on_click = function()
			H.act("take_over")
		end,
		ui.text { label, text_size = 13, weight = T.type.label.weight, color = C.text },
		if bare then nil else key("Esc"),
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
			mx = 8,
			mb = 12,
			h = 45,
			pl = 14,
			pr = 6,
			gap = 8,
			items = "center",
			rounded = T.radius.lg,
			bg = C.elevated,
			border = 1,
			border_color = C.line,
			role = "status",
			on_mount = function()
				enter(ref, 6)
			end,
			Orb { status = "working", size = 12 },
			ui.text { "Kite has control", shrink = 0, text_size = 13, weight = T.type.label.weight, color = C.text },
			ui.text {
				function()
					local list = Control.tabs:get()
					local extra = if #list > 1 then " +" .. (#list - 1) else ""
					return if #list > 0 then host(list[1].tab) .. extra else ""
				end,
				shrink = 1,
				min_w = 0,
				truncate = true,
				text_size = 13,
				color = C.text_muted,
			},
			ui.div { grow = 1 },
			takeOver("Take over"),
		}
	end)
end

-- Over the bottom of the driven page: a floating bar, centred, 24 from the page card's bottom edge. On a narrow page
-- (the full-screen chat's page pane) the buttons go under the words, so the words keep their room.
local pageWidth = ui.state("control_page_width", 1000)

local function stopButton(): any
	return B.pressable {
		press_scale = 0.97,
		h = 34,
		px = 14,
		shrink = 0,
		items = "center",
		justify = "center",
		rounded = T.radius.md,
		bg = C.danger_wash,
		border = 1,
		border_color = C.danger,
		color = C.danger,
		hover = { bg = C.danger_hover },
		role = "button",
		label = "Stop",
		on_click = function()
			H.act("stop_agent")
		end,
		ui.text { "Stop", text_size = 13, weight = T.type.label.weight },
	}
end

local function words(): any
	return ui.column {
		grow = 1,
		shrink = 1,
		min_w = 0,
		gap = 2,
		ui.text { "Kite is using this page", truncate = true, min_w = 0, text_size = T.type.label.size, weight = T.type.label.weight, color = C.text },
		ui.text {
			function()
				local a = shown()
				return if a and a.step then Sub.step(a.step) else "Working…"
			end,
			truncate = true,
			min_w = 0,
			text_size = 13,
			color = C.text_muted,
		},
	}
end

function Control.pageBar(): any
	return ui.div {
		absolute = true,
		left = 0,
		right = 0,
		bottom = 0,
		h = 0,
		pointer_events = false,
		on_resize = function(size: any)
			pageWidth:set(size.w)
		end,
		ui.show(Control.lit, function()
			local narrow = ui.computed(function()
				return pageWidth:get() < 520
			end)
			-- The bar's card around `props` (a row when wide, a column when narrow).
			local function card(make: (any) -> any, props: { [any]: any }): any
				local ref = ui.ref()
				props.ref = ref
				props.w = 640
				props.shrink = 1
				props.min_w = 0
				props.rounded = T.radius.xl
				props.bg = C.elevated
				props.border = 1
				props.border_color = C.accent_line
				props.shadow = T.shadow.glow
				props.role = "status"
				props.pointer_events = true
				props.on_mount = function()
					enter(ref, 8)
				end
				return make(props)
			end
			return ui.row {
				absolute = true,
				left = 0,
				right = 0,
				bottom = 24,
				z = 3,
				px = function()
					return if narrow:get() then 12 else 24
				end,
				justify = "center",
				ui.switch(function()
					return if narrow:get() then "narrow" else "wide"
				end, {
					wide = function()
						return card(ui.row, {
							h = 60,
							pl = 16,
							pr = 10,
							gap = 14,
							items = "center",
							Orb { status = "working", size = 12 },
							words(),
							stopButton(),
							takeOver("Take control"),
						})
					end,
					narrow = function()
						return card(ui.column, {
							p = 12,
							gap = 10,
							ui.row { gap = 12, items = "center", min_w = 0, Orb { status = "working", size = 12 }, words() },
							ui.row { gap = 8, justify = "end", stopButton(), takeOver("Take control", true) },
						})
					end,
				}),
			}
		end),
	}
end

-- The page card's glow while its page is driven: a soft magenta haze around it.
function Control.glow(): { any }
	return { { blur = 22, color = C.accent_line }, { blur = 4, color = C.accent_wash } }
end

return Control
