--!strict
-- Agent activity: every tab an agent controls, live. A button at the sidebar's top (with the count of agents at
-- work) opens it where the page is: a grid of cards, each the tab's live picture, its chat, agent, profile, the
-- step it is on and its status. Clicking a card goes to the tab; Take over stops the agent and hands you the page;
-- Stop ends its turn. Resting on a card lists its last steps.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Orb = require("../kit/orb")
local Tip = require("../kit/tooltip")
local Tabtools = require("./tabtools")
local Names = require("./agent/names")
local Computer = require("./computer")
local H = require("../host")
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

-- "mcp__kite__click" → "click".
function Activity.tool(name: string): string
	return string.match(name, "^mcp__.-__(.+)$") or name
end

-- A card's hover: the chat's last steps, newest last.
local function stepsCard(tab: number): any
	local ref = ui.ref()
	return ui.column {
		ref = ref,
		w = 300,
		p = 12,
		gap = 8,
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
			return ui.row {
				gap = 8,
				items = "center",
				ui.text { clock(s.at), shrink = 0, color = C.text_faint, font = T.font.mono, text_size = 11.5 },
				ui.text { Activity.tool(s.tool), shrink = 0, weight = 500, text_size = T.type.small.size },
				ui.text {
					if s.summary == s.tool or s.summary == Activity.tool(s.tool) then "" else s.summary,
					grow = 1,
					truncate = true,
					color = C.text_muted,
					font = T.font.mono,
					text_size = 11.5,
				},
			}
		end, {
			key = function(s: any)
				return s.id
			end,
			gap = 5,
		}),
		ui.show(function()
			local a = item(tab)
			return a == nil or #a.steps == 0
		end, function()
			return ui.text { "No steps yet", color = C.text_muted, text_size = T.type.small.size }
		end),
	}
end

-- The page, live: the screencast's frame; until one came, the tab's last picture (or its stand-in).
local function picture(tab: number): any
	return ui.div {
		h = 186,
		relative = true,
		rounded = T.radius.md,
		overflow = "hidden",
		bg = C.page,
		border = 1,
		border_color = C.line_subtle,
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
			px = 7,
			gap = 5,
			items = "center",
			rounded = T.radius.pill,
			bg = C.inset,
			ui.div { w = 6, h = 6, rounded = 3, bg = function()
				local p = profile()
				return Tabtools.tint(if p then p.color else nil)
			end },
			ui.text { function()
				local p = profile()
				return if p then p.name else ""
			end, text_size = 11.5, color = C.text_secondary },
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
		p = 6,
		rounded = T.radius.lg,
		bg = C.card,
		border = 1,
		border_color = C.line_subtle,
		hover = { bg = C.raised, border_color = C.line },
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
			px = 8,
			pt = 11,
			pb = 6,
			gap = 7,
			ui.row {
				gap = 8,
				items = "center",
				Orb { status = function()
					local a = it()
					return if a then a.status else "idle"
				end, size = 14 },
				ui.text { function()
					local a = it()
					return if a then a.title else ""
				end, grow = 1, truncate = true, weight = 500, text_size = T.type.label.size },
			},
			ui.row {
				gap = 8,
				items = "center",
				h = 20,
				ui.text { function()
					local a = it()
					return if a then Names.name(H.agent(a.agent)) else ""
				end, shrink = 0, color = C.text_muted, text_size = T.type.small.size },
				profileMark(tab),
				ui.text { function()
					local a = it()
					return if a then a.step or "Starting…" else ""
				end, grow = 1, truncate = true, color = C.text_secondary, font = T.font.mono, text_size = 11.5 },
			},
			ui.switch(function()
				local a = it()
				return if a and busy(a) then "busy" else "rest"
			end, {
				busy = function()
					return ui.row {
						gap = 6,
						pt = 3,
						B.button { "Take over", size = "sm", icon = "hand", on_click = function()
							act("take_over")
							H.act("focus_agent_tab", { tab = tab })
						end },
						B.button { "Stop", size = "sm", tone = "ghost", icon = "stop", on_click = function()
							act("stop_agent")
						end },
					}
				end,
				rest = function()
					return ui.row {
						gap = 6,
						pt = 3,
						B.button { "Keep tab", size = "sm", tone = "ghost", icon = "check", on_click = function()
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
		gap = 14,
		pb = 60,
		Orb { status = "idle", size = 40 },
		ui.text { "No agents are browsing", font = T.font.display, text_size = T.type.heading.size, weight = T.type.heading.weight },
		ui.text {
			"When an agent opens a tab, it shows here live. You can watch it work, take over, or stop it.",
			max_w = 380,
			wrap = true,
			align = "center",
			color = C.text_muted,
			line_height = 21,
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
		ui.row {
			shrink = 0,
			items = "center",
			gap = 12,
			pl = 28,
			pr = 16,
			pt = 22,
			pb = 6,
			ui.text { "Agent activity", font = T.font.display, text_size = T.type.heading.size, weight = T.type.heading.weight },
			ui.text {
				function()
					local tabs, n = #H.activity:get(), Activity.working:get()
					if tabs == 0 then
						return ""
					end
					return string.format("%d %s  ·  %d working", tabs, if tabs == 1 then "tab" else "tabs", n)
				end,
				grow = 1,
				pt = 5,
				color = C.text_muted,
				text_size = T.type.small.size,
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
					gap = 14,
					px = 28,
					pt = 14,
					enter = { opacity = { 0, 1 }, y = { 6, 0 }, duration = M.medium, ease = M.ease.enter },
					exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
				}),
				ui.each(ids, card, {
					key = function(tab: number)
						return tab
					end,
					direction = "row",
					flex_wrap = true,
					gap = 14,
					px = 28,
					pt = 14,
					pb = 28,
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
