--!strict
-- The composer: a multiline field (Enter sends, Shift+Enter breaks the line) that grows to eight lines. Sent while the
-- agent works, a message steers the running turn. Under it: the project folder chip, the profile (with more than
-- one), the model, the red Full Access
-- pill while that mode is on; take over (while it works), the mic (hold to dictate, the words appear live), and send,
-- which turns into stop while the agent works and nothing is typed. While you've taken over, a banner stands in
-- for it: hand back, with what you did.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Menu = require("../../kit/menu")
local Tip = require("../../kit/tooltip")
local H = require("../../host")
local Names = require("./names")
local Page = require("./pagecard")
local Profiles = require("../profiles")

local C, M = T.color, T.motion
local Composer = {}

Composer.field = ui.ref()
-- Set by the panel: opens Settings at a page.
Composer.openSettings = function(_page: string?) end
local draft = ui.state("composer_draft", "")
Composer.draft = draft
local LINE = 21

local function busy(): boolean
	local s = H.status()
	return s == "working" or s == "waiting"
end

local function empty(): boolean
	return string.match(draft:get(), "^%s*$") ~= nil
end

local function send()
	local text = draft:peek()
	-- While the agent works the message steers it; only a pending approval holds it back.
	if string.match(text, "^%s*$") or H.status() == "waiting" then
		return
	end
	if Page.asking:peek() then
		H.act("ask_about_page", text)
		Page.asking:set(false)
	else
		H.act("send_message", text)
	end
	draft:set("")
end

-- ⌥Enter (or the queue button): run the message after the current turn instead of steering it.
local function queue()
	local text = draft:peek()
	if string.match(text, "^%s*$") then
		return
	end
	H.act("queue_message", text)
	draft:set("")
end

local function queued(): { any }
	local chat = H.chat:get()
	return if chat then (chat :: any).queue or {} else {}
end

-- Messages waiting for the current turn to end, each with a remove button.
local function queueList(): any
	return ui.column {
		gap = 4,
		ui.each(queued, function(q: any)
			return ui.row {
				h = 24,
				pl = 8,
				pr = 2,
				gap = 6,
				items = "center",
				rounded = T.radius.md,
				bg = C.raised,
				color = C.text_secondary,
				Icons.icon("clock", 12),
				ui.text { q.text, text_size = T.type.small.size, truncate = true, grow = 1, min_w = 0 },
				B.pressable {
					w = 20,
					h = 20,
					justify = "center",
					rounded = T.radius.pill,
					hover = { bg = C.selected },
					role = "button",
					label = "Remove from queue",
					on_click = function()
						H.act("unqueue_message", q.id)
					end,
					Icons.icon("close", 11),
				},
			}
		end, { key = function(q: any)
			return q.id
		end }),
	}
end

function Composer.focus()
	local el = Composer.field:get()
	if el then
		el:focus()
	end
end

-- The folder's last part, "~" for home.
local function basename(path: string): string
	return string.match(path, "([^/]+)/*$") or path
end

local function folderChip(): any
	return B.pressable(Tip.add({
		press_scale = 0.97,
		h = 26,
		pl = 7,
		pr = 9,
		gap = 5,
		shrink = 1,
		min_w = 0,
		rounded = T.radius.pill,
		bg = C.raised,
		color = C.text_secondary,
		text_size = T.type.small.size,
		hover = { bg = C.selected, color = C.text },
		role = "button",
		on_click = function()
			H.act("pick_folder")
		end,
		ui.div { color = C.accent_text, Icons.icon("folder", 13) },
		ui.text {
			function()
				local chat = H.chat:get()
				return basename(if chat then chat.cwd else "~/Kite")
			end,
			truncate = true,
			min_w = 0,
			max_w = 110,
		},
	}, "Project folder: the agent reads and writes here"))
end

-- The open chat's model: the agent's default or one it lists (`models`). Hidden for agents that list none.
local function modelPicker(): any
	local open = ui.state("model_picker_open", false)
	local function models(): { string }
		local chat = H.chat:get()
		local a = H.agent(if chat then chat.agent else nil)
		return if a and a.models then a.models else {}
	end
	return ui.show(function()
		return #models() > 0
	end, function()
		return Menu.menu {
			open = open,
			label = "Model",
			w = 240,
			anchor = B.pressable(Tip.add({
				h = 26,
				pl = 8,
				pr = 5,
				gap = 3,
				shrink = 0,
				rounded = T.radius.pill,
				color = C.text_muted,
				hover = { bg = C.raised, color = C.text_secondary },
				role = "button",
				on_click = function()
					open:set(not open:peek())
				end,
				ui.text {
					function()
						local chat = H.chat:get()
						return if chat and chat.model then chat.model else "Default model"
					end,
					text_size = T.type.small.size,
					truncate = true,
					max_w = 100,
				},
				Icons.icon("chevron_down", 12),
			}, "Model for this chat")),
			build = function()
				local chat = H.chat:peek()
				local current = if chat then chat.model else nil
				local items = { Menu.header("MODEL") }
				table.insert(items, Menu.item {
					label = "Default",
					checked = current == nil,
					on_click = function()
						H.act("set_model", nil)
					end,
				})
				for _, m in models() do
					table.insert(items, Menu.item {
						label = m,
						checked = current == m,
						on_click = function()
							H.act("set_model", m)
						end,
					})
				end
				return ui.column(items)
			end,
		}
	end)
end

-- Full Access is on: every agent action runs unasked. Red, and it stays while the mode does.
local function fullAccessPill(): any
	return ui.show(function()
		return H.permission_mode:get() == "full"
	end, function()
		return B.pressable(Tip.add({
			press_scale = 1,
			h = 22,
			pl = 6,
			pr = 8,
			gap = 4,
			shrink = 0,
			rounded = T.radius.pill,
			bg = C.danger_wash,
			border = 1,
			border_color = C.danger_line,
			color = C.danger_text,
			text_size = 11.5,
			weight = 600,
			role = "button",
			on_click = function()
				Composer.openSettings("permissions")
			end,
			Icons.icon("bolt", 12),
			ui.text { "Full Access" },
		}, "Agents act without asking. Turn off in Settings › Permissions"))
	end)
end

local function round(props: { [string]: any }, tip: string, keys: string?): any
	props.w = props.w or 32
	props.h = props.h or 32
	props.justify = "center"
	props.rounded = T.radius.pill
	props.role = "button"
	props.shrink = 0
	return B.pressable(Tip.add(props, tip, keys))
end

local function sendButton(): any
	local none = ui.computed(empty)
	return round({
		bg = ui.tween(none, { from = C.accent, to = C.selected, duration = M.base, ease = M.ease.out }),
		color = ui.tween(none, { from = C.on_accent, to = C.text_faint, duration = M.base, ease = M.ease.out }),
		on_click = send,
		Icons.icon("arrow_up", 16),
	}, if busy() then "Steer" else "Send", "↵")
end

local function stopButton(): any
	return round({
		bg = C.text,
		color = C.on_ink,
		hover = { bg = C.text_secondary },
		on_click = function()
			H.act("stop_agent")
		end,
		Icons.icon("square", 12),
	}, "Stop", "⌘.")
end

local dictated = false -- the last final text is already in the draft

-- Push to talk: hold to dictate (on-device); the words go into the draft when released.
local function micButton(listening: any): any
	ui.effect(function()
		local d = H.dictation:get()
		if d.state == "listening" then
			dictated = false
		elseif d.final and d.text ~= "" and not dictated then
			dictated = true
			local text = draft:peek()
			draft:set(if text == "" or string.match(text, "%s$") then text .. d.text else text .. " " .. d.text)
		end
	end)
	return round({
		w = 30,
		h = 30,
		color = ui.tween(listening, { from = C.text_secondary, to = C.on_accent, duration = M.fast }),
		bg = ui.tween(listening, { from = C.clear, to = C.danger, duration = M.fast }),
		hover = { bg = C.raised },
		label = "Dictate",
		on_press = function()
			H.act("dictation_start")
		end,
		on_release = function()
			H.act("dictation_stop")
		end,
		Icons.icon("mic", 15),
	}, "Hold to dictate")
end

-- While listening: a pulsing dot and the words so far, over the field.
local function listeningStrip(): any
	local dot = ui.ref()
	return ui.row {
		gap = 8,
		items = "start",
		ui.div {
			ref = dot,
			w = 8,
			h = 8,
			mt = 7,
			shrink = 0,
			rounded = 4,
			bg = C.danger,
			on_mount = function()
				if not M.reduced then
					anime.animate(dot, { opacity = { 1, 0.3 }, duration = 600, loop = true, alternate = true, ease = M.ease.move })
				end
			end,
		},
		ui.text {
			function()
				local d = H.dictation:get()
				if d.state == "error" then
					return d.error or "Dictation failed"
				end
				return if d.text == "" then "Listening…" else d.text
			end,
			grow = 1,
			wrap = true,
			line_height = LINE,
			italic = true,
			color = function()
				local d = H.dictation:get()
				return if d.state == "error" then C.danger_text elseif d.text == "" then C.text_muted else C.text_secondary
			end,
		},
	}
end

-- Asking about the page: a chip naming it over the field.
local function askChip(): any
	return ui.row {
		h = 24,
		pl = 8,
		pr = 2,
		gap = 6,
		min_w = 0,
		self = "start",
		items = "center",
		rounded = T.radius.pill,
		bg = C.accent_wash,
		border = 1,
		border_color = C.accent_line,
		color = C.accent_text,
		Icons.icon("globe", 12),
		ui.text {
			function()
				local t = H.active()
				return "About " .. (if t then t.title else "this page")
			end,
			text_size = T.type.small.size,
			weight = 500,
			truncate = true,
			max_w = 240,
		},
		B.pressable {
			w = 20,
			h = 20,
			justify = "center",
			rounded = T.radius.pill,
			hover = { bg = C.accent_wash },
			role = "button",
			label = "Don't ask about the page",
			on_click = function()
				Page.asking:set(false)
			end,
			Icons.icon("close", 11),
		},
	}
end

local function composer(): any
	local focused = ui.state("composer_focused", false)
	local listening = ui.computed(function()
		local s = H.dictation:get().state
		return s == "listening" or s == "error"
	end)
	return ui.column {
		mx = 12,
		mb = 12,
		px = 14,
		pt = 12,
		pb = 9,
		gap = 8,
		rounded = T.radius.xl,
		bg = C.field,
		border = 1,
		border_color = ui.tween(focused, { from = C.line, to = C.accent_line, duration = M.base, ease = M.ease.out }),
		shadow = T.shadow.card,
		cursor = "text",
		on_click = Composer.focus,
		ui.show(function()
			return #queued() > 0
		end, queueList),
		ui.show(Page.asking, askChip),
		ui.show(listening, listeningStrip),
		ui.textarea {
			ref = Composer.field,
			label = "Message",
			value = draft,
			wrap = true,
			placeholder = function()
				if H.status() == "working" then
					return "Steer it: add to what it's doing…"
				elseif Page.asking:get() then
					return "Ask about this page…"
				end
				local chat = H.chat:get()
				local a = H.agent(if chat then chat.agent else nil)
				return "Ask " .. (if a then Names.name(a) else "the agent") .. " to do something…"
			end,
			placeholder_color = C.text_faint,
			w_full = true,
			h = function()
				local text = draft:get()
				local lines = 1
				for line in string.gmatch(text .. "\n", "([^\n]*)\n") do
					lines += math.floor(#line / 44)
				end
				local _, breaks = string.gsub(text, "\n", "")
				lines += breaks
				return math.clamp(lines, if listening:get() then 1 else 2, 8) * LINE + 4
			end,
			px = 0,
			py = 2,
			bg = C.clear,
			border = 0,
			focus = { border = 0 },
			color = C.text,
			caret_color = C.accent,
			text_size = T.type.body.size,
			line_height = LINE,
			on_focus = function()
				focused:set(true)
			end,
			on_blur = function()
				focused:set(false)
			end,
			on_key = function(e: any)
				if e.key == "Enter" and e.alt and busy() then
					queue()
					return true
				end
				if e.key == "Enter" and not e.shift then
					send()
					return true
				end
				return false
			end,
		},
		ui.row {
			items = "center",
			gap = 4,
			ml = -4,
			min_w = 0,
			folderChip(),
			Profiles.picker {
				open = ui.state("profile_picker_open", false),
				current = function()
					local chat = H.chat:get() :: any
					return if chat and chat.profile then chat.profile else "default"
				end,
				pick = function(id: string)
					H.act("set_chat_profile", id)
				end,
				tooltip = "Profile: whose sign-ins the agent browses with",
			},
			modelPicker(),
			fullAccessPill(),
			ui.div { grow = 1 },
			ui.show(function()
				return H.status() == "working"
			end, function()
				return ui.row {
					gap = 2,
					items = "center",
					shrink = 0,
					ui.text { "↵ steers", text_size = 11.5, color = C.text_faint, pr = 4 },
					round({
						w = 30,
						h = 30,
						color = C.text_secondary,
						hover = { bg = C.raised, color = C.text },
						on_click = queue,
						Icons.icon("clock", 15),
					}, "Queue: run after this turn", "⌥↵"),
					round({
						w = 30,
						h = 30,
						color = C.text_secondary,
						hover = { bg = C.raised, color = C.text },
						on_click = function()
							H.act("take_over")
						end,
						Icons.icon("hand", 15),
					}, "Take over the browser"),
				}
			end),
			micButton(listening),
			ui.div {
				w = 32,
				h = 32,
				shrink = 0,
				ui.presence(function()
					return if busy() and empty() then "stop" else "send"
				end, function(which: string)
					return if which == "stop" then stopButton() else sendButton()
				end, {
					w = 32,
					h = 32,
					enter = { opacity = { 0, 1 }, scale = { 0.8, 1 }, duration = M.base, ease = M.ease.enter },
					exit = { opacity = { 1, 0 }, scale = { 1, 0.8 }, duration = M.exit, ease = M.ease.exit },
				}),
			},
		},
	}
end

-- You have the browser: the agent waits. Hand it back with what you did (optional).
local function takenOver(): any
	local note = ui.state("hand_back_note", "")
	local function handBack()
		local text = note:peek()
		H.act("hand_back", if string.match(text, "^%s*$") then nil else text)
		note:set("")
	end
	return ui.column {
		mx = 12,
		mb = 12,
		p = 14,
		gap = 12,
		rounded = T.radius.xl,
		bg = C.warning_surface,
		border = 1,
		border_color = C.warning_line,
		shadow = T.shadow.card,
		role = "status",
		ui.row {
			gap = 10,
			items = "center",
			ui.div {
				w = 32,
				h = 32,
				shrink = 0,
				rounded = T.radius.md,
				bg = C.warning_wash,
				border = 1,
				border_color = C.warning_line,
				color = C.warning,
				items = "center",
				justify = "center",
				Icons.icon("hand", 16),
			},
			ui.column {
				grow = 1,
				min_w = 0,
				gap = 2,
				ui.text { "You have the browser", weight = 600, text_size = T.type.title.size - 1 },
				ui.text { "The agent paused. Do what you need in the page, then hand it back.", color = C.text_secondary, text_size = T.type.small.size, wrap = true, line_height = 18 },
			},
		},
		ui.input {
			label = "What you did",
			value = note,
			placeholder = "What did you do? (optional)",
			placeholder_color = C.text_faint,
			w_full = true,
			h = 36,
			px = 12,
			rounded = T.radius.md,
			bg = C.inset,
			border = 1,
			border_color = C.line,
			focus = { border_color = C.warning_line },
			color = C.text,
			caret_color = C.accent,
			on_key = function(e: any)
				if e.key == "Enter" then
					handBack()
					return true
				end
				return false
			end,
		},
		B.button { "Hand back to the agent", tone = "primary", icon = "arrow_up", on_click = handBack },
	}
end

function Composer.view(): any
	return ui.presence(function()
		local chat = H.chat:get()
		return if chat and chat.taken_over then "taken" else "compose"
	end, function(which: string)
		return if which == "taken" then takenOver() else composer()
	end, {
		mode = "wait",
		enter = { opacity = { 0, 1 }, y = { 6, 0 }, duration = M.medium, ease = M.ease.enter },
		exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
	})
end

return Composer
