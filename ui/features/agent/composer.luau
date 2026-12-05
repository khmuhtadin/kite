--!strict
-- The composer: a multiline field (Enter sends, Shift+Enter breaks the line) that grows to eight lines, the project
-- folder chip (picks the folder the agent works in), and send, which turns into stop while the agent works.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Tip = require("../../kit/tooltip")
local H = require("../../host")

local C, M = T.color, T.motion
local Composer = {}

Composer.field = ui.ref()
local draft = ui.state("composer_draft", "")
local LINE = 19

local function busy(): boolean
	local s = H.status()
	return s == "working" or s == "waiting"
end

local function send()
	local text = draft:peek()
	if string.match(text, "^%s*$") or busy() then
		return
	end
	H.act("send_message", text)
	draft:set("")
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
		gap = 6,
		rounded = T.radius.md,
		color = C.text_secondary,
		text_size = T.type.small.size,
		hover = { bg = C.raised, color = C.text },
		role = "button",
		on_click = function()
			H.act("pick_folder")
		end,
		Icons.icon("folder", 14),
		ui.text {
			function()
				local chat = H.chat:get()
				return basename(if chat then chat.cwd else "~/Kite")
			end,
			truncate = true,
			max_w = 180,
		},
	}, "Project folder: the agent reads and writes here"))
end

local function sendButton(): any
	local empty = ui.computed(function()
		return string.match(draft:get(), "^%s*$") ~= nil
	end)
	return B.pressable(Tip.add({
		w = 28,
		h = 28,
		justify = "center",
		rounded = T.radius.pill,
		bg = C.ink,
		color = C.on_ink,
		opacity = ui.tween(empty, { from = 1, to = 0.3, duration = M.fast }),
		role = "button",
		on_click = send,
		Icons.icon("arrow_up", 15),
	}, "Send", "↵"))
end

local dictated = false -- the last final text is already in the draft

-- Push to talk: hold to dictate (on-device); the words go into the draft when released.
local function micButton(): any
	local listening = ui.computed(function()
		return H.dictation:get().state == "listening"
	end)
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
	return B.pressable(Tip.add({
		w = 28,
		h = 28,
		justify = "center",
		rounded = T.radius.pill,
		color = function()
			return if listening:get() then C.danger else C.text_secondary
		end,
		bg = function()
			return if listening:get() then C.danger_wash else C.clear
		end,
		hover = { bg = C.raised },
		role = "button",
		label = "Dictate",
		on_press = function()
			H.act("dictation_start")
		end,
		on_release = function()
			H.act("dictation_stop")
		end,
		Icons.icon("mic", 15),
	}, "Hold to dictate"))
end

local function stopButton(): any
	return B.pressable(Tip.add({
		w = 28,
		h = 28,
		justify = "center",
		rounded = T.radius.pill,
		bg = C.selected,
		color = C.text,
		hover = { bg = C.line_strong },
		role = "button",
		on_click = function()
			H.act("stop_agent")
		end,
		Icons.icon("square", 12),
	}, "Stop", "⌘."))
end

function Composer.view(): any
	local focused = ui.state("composer_focused", false)
	return ui.column {
		mx = 12,
		mb = 12,
		px = 12,
		pt = 10,
		pb = 8,
		gap = 6,
		rounded = T.radius.xl,
		bg = C.field,
		border = 1,
		border_color = ui.tween(focused, { from = C.line_subtle, to = C.line_strong, duration = M.base, ease = M.ease.out }),
		shadow = T.shadow.card,
		cursor = "text",
		on_click = Composer.focus,
		ui.textarea {
			ref = Composer.field,
			label = "Message",
			value = draft,
			wrap = true,
			placeholder = function()
				local chat = H.chat:get()
				local a = H.agent(if chat then chat.agent else nil)
				return "Ask " .. (if a then a.name else "the agent") .. " to do something…"
			end,
			placeholder_color = C.text_faint,
			w_full = true,
			h = function()
				local text = draft:get()
				local lines = 1
				for line in string.gmatch(text .. "\n", "([^\n]*)\n") do
					lines += math.floor(#line / 46)
				end
				local _, breaks = string.gsub(text, "\n", "")
				lines += breaks
				return math.clamp(lines, 2, 8) * LINE + 4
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
				if e.key == "Enter" and not e.shift then
					send()
					return true
				end
				return false
			end,
		},
		ui.row {
			items = "center",
			gap = 6,
			ml = -6,
			folderChip(),
			ui.div { grow = 1 },
			ui.text {
				function()
					local d = H.dictation:get()
					return if d.state == "listening" then d.text elseif d.state == "error" then d.error or "" else ""
				end,
				color = C.text_muted,
				text_size = T.type.small.size,
				truncate = true,
				max_w = 220,
			},
			micButton(),
			ui.div {
				w = 28,
				h = 28,
				ui.presence(function()
					return if busy() then "stop" else "send"
				end, function(which: string)
					return if which == "stop" then stopButton() else sendButton()
				end, {
					w = 28,
					h = 28,
					enter = { opacity = { 0, 1 }, scale = { 0.8, 1 }, duration = M.base, ease = M.ease.enter },
					exit = { opacity = { 1, 0 }, scale = { 1, 0.8 }, duration = M.exit, ease = M.ease.exit },
				}),
			},
		},
	}
end

return Composer
