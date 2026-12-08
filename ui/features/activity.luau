--!strict
-- Agent activity: every tab an agent controls, live. A button at the sidebar's top (with the count of agents at
-- work) opens it where the page is, over the Light grid: cards, each the tab's live picture, its chat, agent, profile, the
-- step it is on and its status. Clicking a card goes to the tab; Take over stops the agent and hands you the page;
-- Stop ends its turn. Resting on a card lists its last steps.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Logos = require("../kit/logos")
local LightGrid = require("../kit/lightgrid")
local Tip = require("../kit/tooltip")
local Tabtools = require("./tabtools")
local Names = require("./agent/names")
local Computer = require("./computer")
local H = require("../host")
local Sub = require("./subagents")
local contract = require("../host/contract")
type ActivityTab = contract.ActivityTab

local C, S, M = T.color, T.size, T.motion
local Activity = {}

-- The agent tabs' ids (tracked): changes only as tabs come and go, so a new frame or step rebuilds no card.
local ids = ui.computed(function(): { number }
	local list = {}
	for _, a in H.activity:get() do
		table.insert(list, a.tab)
	end
	return list
end)

local function item(tab: number): ActivityTab?
	for _, a in H.activity:get() do
		if a.tab == tab then
			return a
		end
	end
	return nil
end

local function busy(a: ActivityTab): boolean
	return a.status == "working" or a.status == "waiting"
end

-- How many agents are at work (or wait for an approval) in a tab.
Activity.working = ui.computed(function(): number
	local chats, n = {}, 0
	for _, a in H.activity:get() do
		if busy(a) and not chats[a.chat] then
			chats[a.chat] = true
			n += 1
		end
	end
	return n
end)

function Activity.commands()
	ui.command { id = "toggle_activity", title = "Agent Activity", menu = "View", run = function()
		H.act("toggle_activity")
	end }
end

-- The sidebar's button: lit while the view is open, with the count beside it while agents work.
function Activity.button(): any
	return ui.show(H.ai_enabled, function()
		return B.pressable(Tip.add({
			h = S.icon_button,
			min_w = S.icon_button,
			px = 7,
			gap = 5,
			justify = "center",
			rounded = T.radius.sm,
			color = function()
				return if H.activity_open:get() then C.accent_text else C.text_secondary
			end,
			bg = function()
				return if H.activity_open:get() then C.selected else C.clear
			end,
			hover = { bg = C.raised },
			active = { bg = C.selected },
			role = "button",
			on_click = function()
				H.act("toggle_activity")
			end,
			Icons.icon("activity", 16),
			ui.show(function()
				return Activity.working:get() > 0
			end, function()
				return ui.text {
					function()
						return tostring(Activity.working:get())
					end,
					text_size = T.type.small.size,
					weight = 600,
					tabular = true,
				}
			end),
		}, "Agent activity"))
	end)
end

local function clock(at: number): string
	return os.date("%H:%M:%S", at) :: string
end

-- A card's hover: the chat's last steps, newest last.
local function stepsCard(tab: number): any
	local ref = ui.ref()
	return ui.column {
		ref = ref,
		w = 300,
		p = 14,
		gap = 10,
		rounded = T.radius.lg,
		bg = C.elevated,
		border = 1,
		border_color = C.line,
		shadow = T.shadow.raised,
		on_mount = function()
			if not M.reduced then
				anime.animate(ref, { opacity = { 0, 1 }, y = { 3, 0 }, duration = M.overlay_enter, ease = M.ease.out })
			end
		end,
		Tabtools.caps("LAST STEPS"),
		ui.each(ui.computed(function(): { any }
			local a = item(tab)
			return if a then a.steps else {}
		end), function(s: any)
			local verb, rest = Sub.parts(s.tool .. " " .. s.summary)
			return ui.row {
				gap = 8,
				items = "center",
				ui.text { clock(s.at), shrink = 0, tabular = true, color = C.text_muted, text_size = 12 },
				ui.text { verb, shrink = 0, weight = T.type.label.weight, text_size = 13 },
				ui.text {
					rest,
					grow = 1,
					truncate = true,
					color = C.text_muted,
					text_size = 12,
				},
			}
		end, {
			key = function(s: any)
				return s.id
			end,
			gap = 6,
		}),
		ui.show(function()
			local a = item(tab)
			return a == nil or #a.steps == 0
		end, function()
			return ui.text { "No steps yet", color = C.text_muted, text_size = 13 }
		end),
	}
end

-- The page, live: the screencast's frame; until one came, the tab's last picture (or its stand-in).
local function picture(tab: number): any
	return ui.div {
		h = 170,
		relative = true,
		rounded = T.radius.md,
		overflow = "hidden",
		bg = C.window,
		border = 1,
		border_color = C.line,
		ui.show(function()
			local a = item(tab)
			return a ~= nil and a.frame ~= nil
		end, function()
			return ui.image { src = function()
				local a = item(tab)
				return if a then a.frame or "" else ""
			end, w_full = true, h_full = true, fit = "cover", object_position = { 0.5, 0 } } -- a page's top, not its middle
		end, function()
			return Tabtools.picture(tab, { w_full = true, h_full = true })
		end),
	}
end

local function profileMark(tab: number): any
	local function profile(): any
		local a = item(tab)
		local p = H.profile(if a then a.profile else nil)
		return if p and p.id ~= "default" then p else nil
	end
	return ui.show(function()
		return profile() ~= nil
	end, function()
		return ui.row {
			shrink = 0,
			h = 20,
			px = 8,
			gap = 6,
			items = "center",
			rounded = T.radius.pill,
			bg = C.selected,
			ui.div { w = 6, h = 6, bg = function()
				local p = profile()
				return Tabtools.tint(if p then p.color else nil)
			end },
			ui.text { function()
				local p = profile()
				return if p then p.name else ""
			end, text_size = 12, color = C.text },
		}
	end)
end

local function card(tab: number): any
	local function it(): ActivityTab?
		return item(tab)
	end
	local function act(name: string)
		local a = it()
		if a then
			H.act("open_chat", a.chat)
			H.act(name)
		end
	end
	return B.pressable {
		press_scale = 1,
		direction = "column",
		items = "stretch",
		w = 318,
		p = 10,
		rounded = T.radius.lg,
		bg = C.elevated,
		border = 1,
		border_color = C.line,
		shadow = T.shadow.raised,
		hover = { border_color = C.line_strong },
		role = "button",
		label = function()
			local a = it()
			return if a then "Go to the tab of " .. a.title else ""
		end,
		tooltip = stepsCard(tab),
		tooltip_delay = 600,
		tooltip_placement = { side = "right", align = "start", offset = 10 },
		on_click = function()
			H.act("focus_agent_tab", { tab = tab })
		end,
		picture(tab),
		ui.column {
			px = 4,
			pt = 12,
			pb = 4,
			gap = 12,
			ui.row {
				gap = 10,
				items = "center",
				-- Its agent's provider logo.
				ui.switch(function()
					local a = it()
					return if a then a.agent else ""
				end, {}, function()
					local a = it()
					return Logos.mark(if a then a.agent else nil, 16)
				end),
				ui.text { function()
					local a = it()
					return if a then a.title else ""
				end, grow = 1, truncate = true, weight = T.type.label.weight, text_size = T.type.label.size },
				-- Its status square.
				ui.div { w = 8, h = 8, shrink = 0, bg = function()
					local a = it()
					local st = if a then a.status else "idle"
					return if st == "working" or st == "waiting" then C.accent elseif st == "done" then C.done elseif st == "error" then C.error else C.idle
				end },
			},
			ui.row {
				gap = 8,
				items = "center",
				h = 20,
				ui.text { function()
					local a = it()
					return if a then Names.name(H.agent(a.agent)) else ""
				end, shrink = 0, color = C.text_muted, text_size = 13 },
				profileMark(tab),
				ui.text { function()
					local a = it()
					return if a then (if a.step then Sub.step(a.step) else "Starting…") else ""
				end, grow = 1, truncate = true, color = C.text, weight = T.type.label.weight, text_size = 13 },
			},
			ui.switch(function()
				local a = it()
				return if a and busy(a) then "busy" else "rest"
			end, {
				busy = function()
					return ui.row {
						gap = 6,
						B.button { "Take over", size = "sm", text_size = 13, icon = "hand", on_click = function()
							act("take_over")
							H.act("focus_agent_tab", { tab = tab })
						end },
						B.button { "Stop", size = "sm", tone = "ghost", text_size = 13, color = C.text_muted, on_click = function()
							act("stop_agent")
						end },
					}
				end,
				rest = function()
					return ui.row {
						gap = 6,
						B.button { ui.div { w = 8, h = 8, bg = C.done }, "Keep tab", size = "sm", text_size = 13, on_click = function()
							H.act("take_tab", { tab = tab })
						end },
					}
				end,
			}),
		},
	}
end

local function empty(): any
	return ui.column {
		grow = 1,
		items = "center",
		justify = "center",
		gap = 16,
		pb = 60,
		-- Three outlined squares, the middle one magenta (as the panel's empty chat).
		ui.row {
			gap = 8,
			ui.div { w = 40, h = 40, border = 1.5, border_color = C.line_strong },
			ui.div { w = 40, h = 40, border = 1.5, border_color = C.accent },
			ui.div { w = 40, h = 40, border = 1.5, border_color = C.line_strong },
		},
		ui.text { "No agents are browsing", text_size = T.type.heading.size, weight = T.type.heading.weight, letter_spacing = -T.type.heading.size * 0.02 },
		ui.text {
			"When an agent opens a tab, it shows here live. You can watch it work, take over, or stop it.",
			max_w = 420,
			wrap = true,
			align = "center",
			color = C.text_muted,
			line_height = 20,
		},
		B.button { "Open the agent panel", icon = "panel", on_click = function()
			H.act("toggle_activity")
			if not H.panel:peek() then
				H.act("toggle_panel")
			end
		end },
	}
end

local function view(): any
	return ui.column {
		w_full = true,
		h_full = true,
		relative = true,
		overflow = "hidden",
		bg = C.page,
		focusable = true,
		focus = { outline = 0 },
		on_mount = function(el: any)
			el:focus()
		end,
		on_key = function(e: any)
			if e.key == "Escape" then
				H.act("toggle_activity")
				return true
			end
			return false
		end,
		LightGrid(),
		ui.row {
			shrink = 0,
			items = "center",
			gap = 14,
			pl = 40,
			pr = 32,
			pt = 36,
			pb = 8,
			ui.text { "Agent activity", text_size = T.type.display.size, weight = T.type.display.weight, letter_spacing = -T.type.display.size * 0.02, line_height = 40 },
			ui.text {
				function()
					local tabs, n = #H.activity:get(), Activity.working:get()
					if tabs == 0 then
						return ""
					end
					return string.format("%d %s  ·  %d working", tabs, if tabs == 1 then "tab" else "tabs", n)
				end,
				grow = 1,
				pt = 6,
				color = C.text_muted,
				text_size = T.type.body.size,
			},
			B.icon { icon = "close", tooltip = "Close", keys = "Esc", on_click = function()
				H.act("toggle_activity")
			end },
		},
		ui.show(function()
			return #ids:get() > 0 or #Computer.chats:get() > 0
		end, function()
			return ui.scroll {
				grow = 1,
				-- Other Mac apps agents control (computer use), first.
				ui.each(Computer.chats, Computer.card, {
					key = function(chat: number)
						return chat
					end,
					direction = "row",
					flex_wrap = true,
					gap = 16,
					px = 40,
					pt = 16,
					enter = { opacity = { 0, 1 }, y = { 6, 0 }, duration = M.medium, ease = M.ease.enter },
					exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
				}),
				ui.each(ids, card, {
					key = function(tab: number)
						return tab
					end,
					direction = "row",
					flex_wrap = true,
					gap = 16,
					px = 40,
					pt = 16,
					pb = 32,
					enter = { opacity = { 0, 1 }, y = { 6, 0 }, duration = M.medium, ease = M.ease.enter },
					exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
				}),
			}
		end, empty),
	}
end

-- Over the page card (the pages are hidden while it is open).
function Activity.overlay(): any
	return ui.presence(function()
		return if H.activity_open:get() then "open" else nil
	end, view, {
		absolute = true,
		left = 0,
		top = 0,
		right = 0,
		bottom = 0,
		z = 2,
		enter = { opacity = { 0, 1 }, duration = M.medium, ease = M.ease.enter },
		exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
	})
end

return Activity
