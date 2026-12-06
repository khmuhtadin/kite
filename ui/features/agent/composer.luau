--!strict
-- The composer, as in Aside and Ask: a field (Enter sends, Shift+Enter breaks the line) that grows to eight lines. Sent while the agent works, a message steers the running turn (⌥Enter queues it instead). Over the
-- field, what goes with the message: the active tab as a small card (its readable text, url and selection; × leaves
-- it out of this message) and what `@` added (tabs, history, memory, files of the chat's folder); typing `@` opens the
-- picker. Beside the field: + (add context, summarize the page, the project folder, remember this chat, and while it
-- works queue and take over), the mic (click to dictate and click again, or hold to talk: the words go into the field
-- as they come) and send, which turns into stop while the agent works and nothing is typed. Under the card: the
-- project, the confirmation toggle (red: this chat skips every approval) and the model pill (loadouts and reasoning). The chat browses in the profile of its tab (no picker here).
-- While you've taken over, a banner stands in for it: hand back, with what you did. The draft is kept per tab.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Menu = require("../../kit/menu")
local Tip = require("../../kit/tooltip")
local H = require("../../host")
local Page = require("./pagecard")
local Loadouts = require("./loadouts")
local ProjectMenu = require("./projectmenu")
local Strip = require("./strip")
local Pages = require("../pages")
local Tabtools = require("../tabtools")

local C, M = T.color, T.motion
local Composer = {}

Composer.field = ui.ref()
-- Set by the panel: opens Settings at a page.
Composer.openSettings = function(_page: string?) end
local draft = ui.state("composer_draft", "")
Composer.draft = draft
local LINE = 20

-- What `@` added ({ Attachment }), and the tab whose page chip was removed for this message (0: none).
Composer.attached = ui.state("composer_attached", {} :: { any })
Composer.pageOff = ui.state("composer_page_off", 0)
-- The text after a typed `@` while the picker is open (nil: closed), and its highlighted row.
local mention = ui.state("composer_mention", nil :: string?)
local mentionSel = ui.state("composer_mention_sel", 1)
local escaped = "" -- the draft the picker was closed on with Escape: it stays closed until the draft changes
-- Drafts of the other tabs, by tab id, and the tab the draft belongs to.
local drafts: { [number]: string } = {}
local draftTab: number? = nil

local function host(url: string): string
	local h = string.match(url, "^%a+://([^/?#]+)") or url
	return (string.gsub(h, "^www%.", ""))
end

-- The active tab when it goes with the message (tracked), else nil.
local function pageTab(): any
	local t = H.active()
	if t == nil or Pages.private(t.id) or t.id == Composer.pageOff:get() or not string.match(t.url, "^https?://") then
		return nil
	end
	return t
end

-- The picker's rows (tracked): the last search's results (kept while the next search runs, so rows don't flash).
local mentionItems = ui.computed(function(): { any }
	local m = H.mentions:get()
	if mention:get() == nil then
		return {}
	end
	return table.move(m.items, 1, math.min(#m.items, 10), 1, {})
end)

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
	local context = {}
	local t = pageTab()
	if t then
		table.insert(context, { kind = "tab", ref = tostring(t.id), title = t.title, detail = host(t.url) })
	end
	for _, a in Composer.attached:peek() do
		table.insert(context, a)
	end
	H.act("send_message", if #context > 0 then { text = text, context = context } else text)
	draft:set("")
	Composer.attached:set({})
	Composer.pageOff:set(0)
end

-- A picker row goes with the message; the typed `@…` goes away.
local function pick(item: any)
	draft:set((string.gsub(draft:peek(), "@[^%s@]*$", "")))
	local t = pageTab()
	local dup = item.kind == "tab" and t ~= nil and item.ref == tostring(t.id)
	for _, a in Composer.attached:peek() do
		dup = dup or (a.kind == item.kind and a.ref == item.ref)
	end
	if not dup then
		Composer.attached:push(item)
	end
	Composer.focus()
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

local function round(props: { [string]: any }, tip: string, keys: string?): any
	props.w = props.w or 32
	props.h = props.h or 32
	props.justify = "center"
	props.rounded = T.radius.pill
	props.role = "button"
	props.shrink = 0
	return B.pressable(Tip.add(props, tip, keys))
end

-- The folder's last part, "~" for home.
local function basename(path: string): string
	return string.match(path, "([^/]+)/*$") or path
end

-- + : what else goes with the message, and this chat's options.
local function plusMenu(): any
	local open = ui.state("composer_plus_open", false)
	return Menu.menu {
		open = open,
		label = "Add",
		w = 270,
		placement = { side = "top", align = "start", offset = 8 },
		anchor = round({
			w = 28,
			h = 28,
			color = C.text_secondary,
			bg = C.raised,
			hover = { bg = C.selected, color = C.text },
			on_click = function()
				open:set(not open:peek())
			end,
			Icons.icon("plus", 15),
		}, "Add context and options"),
		build = function()
			local chat = H.chat:peek() :: any
			local items = {
				Menu.item { label = "Tabs, history, memory, files", icon = "at", shortcut = "@", on_click = function()
					local text = draft:peek()
					draft:set(if text == "" or string.match(text, "%s$") then text .. "@" else text .. " @")
					Composer.focus()
				end },
				Menu.item { label = "Summarize this page", icon = "reader", disabled = H.active() == nil, on_click = function()
					H.act("summarize_page")
				end },
				Menu.item {
					label = "Project folder",
					icon = "folder",
					detail = basename(if chat then chat.cwd else "~/Kite"),
					on_click = function()
						H.act("pick_folder")
					end,
				},
			}
			if chat and H.memory:peek().enabled then
				table.insert(items, Menu.item {
					label = "Remember this chat",
					icon = "brain",
					checked = chat.remember ~= false,
					on_click = function()
						H.act("set_chat_memory", chat.remember == false)
					end,
				})
			end
			if busy() then
				table.insert(items, Menu.separator())
				table.insert(items, Menu.item { label = "Queue the message", icon = "clock", shortcut = "⌥↵", on_click = queue })
				table.insert(items, Menu.item { label = "Take over the browser", icon = "hand", on_click = function()
					H.act("take_over")
				end })
			end
			return ui.column(items)
		end,
	}
end

-- Confirmations: off (the shield) asks before risky actions as Settings › Permissions says; on (red, the bolt) this
-- chat's agent acts without asking. In the global Full Access mode it stays red and leads to Settings.
local function confirmToggle(): any
	local skip = ui.computed(function()
		local chat = H.chat:get() :: any
		return H.permission_mode:get() == "full" or (chat ~= nil and chat.chat_full_access == true)
	end)
	return B.pressable {
		press_scale = 0.94,
		w = 28,
		h = 28,
		shrink = 0,
		justify = "center",
		rounded = T.radius.pill,
		border = 1,
		border_color = ui.tween(skip, { from = C.clear, to = C.danger_line, duration = M.fast }),
		bg = ui.tween(skip, { from = C.clear, to = C.danger_wash, duration = M.fast }),
		color = ui.tween(skip, { from = C.text_muted, to = C.danger_text, duration = M.fast }),
		hover = { bg = C.raised },
		role = "switch",
		label = "Skip confirmations in this chat",
		checked = skip,
		tooltip = Tip.card((function()
			if H.permission_mode:get() == "full" then
				return "Full Access is on in every chat (Settings › Permissions)"
			end
			return if skip:get() then "Full Access here: nothing is asked" else "Asks before risky actions"
		end) :: any),
		tooltip_delay = M.tooltip_delay,
		on_click = function()
			if H.permission_mode:peek() == "full" then
				Composer.openSettings("permissions")
			elseif H.chat:peek() then
				H.act("set_chat_full_access", not skip:peek())
			end
		end,
		ui.presence(function()
			return if skip:get() then "bolt" else "shield"
		end, function(icon: string)
			return Icons.icon(icon, 14)
		end, {
			mode = "wait",
			enter = { opacity = { 0, 1 }, scale = { 0.8, 1 }, duration = M.base, ease = M.ease.out },
			exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
		}),
	}
end

local function sendButton(): any
	local none = ui.computed(empty)
	return round({
		bg = ui.tween(none, { from = C.accent, to = C.selected, duration = M.base, ease = M.ease.out }),
		color = ui.tween(none, { from = C.on_accent, to = C.text_faint, duration = M.base, ease = M.ease.out }),
		w = 28,
		h = 28,
		on_click = send,
		Icons.icon("arrow_up", 15),
	}, if busy() then "Steer" else "Send", "↵")
end

local function stopButton(): any
	return round({
		w = 28,
		h = 28,
		bg = C.text,
		color = C.on_ink,
		hover = { bg = C.text_secondary },
		on_click = function()
			H.act("stop_agent")
		end,
		Icons.icon("square", 12),
	}, "Stop", "⌘.")
end

-- The draft as it was when dictation started (nil: not dictating): the words so far go after it.
local dictationBase: string? = nil

local function join(base: string, words: string): string
	return if base == "" or string.match(base, "%s$") then base .. words else base .. " " .. words
end

-- The mic: a click starts dictating and the next click stops; held down, it stops when let go. macOS asks for
-- Speech Recognition and the Microphone the first time. The words go into the field as they come.
local function micButton(listening: any): any
	ui.effect(function()
		local d = H.dictation:get() :: any
		-- Dictation started elsewhere (the new tab page) is not ours.
		if d.target ~= nil and d.target ~= "composer" then
			dictationBase = nil
			return
		end
		if d.state == "listening" then
			if dictationBase == nil then
				dictationBase = draft:peek()
			end
			if d.text ~= "" then
				draft:set(join(dictationBase :: string, d.text))
			end
		elseif d.final and dictationBase ~= nil then
			if d.text ~= "" then
				draft:set(join(dictationBase, d.text))
			end
			dictationBase = nil
		else
			dictationBase = nil
		end
		-- An error stays a few seconds, then the strip goes.
		if d.state == "error" then
			ui.after(5000, function()
				if H.dictation:peek().state == "error" then
					H.act("dictation_stop")
				end
			end)
		end
	end)
	local pressedAt = 0
	local wasListening = false
	return round({
		w = 28,
		h = 28,
		color = ui.tween(listening, { from = C.text_secondary, to = C.on_accent, duration = M.fast }),
		bg = ui.tween(listening, { from = C.clear, to = C.danger, duration = M.fast }),
		hover = { bg = C.raised },
		label = "Dictate",
		on_press = function()
			pressedAt = ui.now()
			wasListening = H.dictation:peek().state == "listening"
			if not wasListening then
				H.act("dictation_start", { target = "composer" })
			end
		end,
		on_release = function()
			-- A second click, or let go after holding it: stop.
			if wasListening or ui.now() - pressedAt > 400 then
				H.act("dictation_stop")
			end
		end,
		Icons.icon("mic", 15),
	}, "Dictate: click, or hold to talk")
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
				return "Listening… click the mic to stop"
			end,
			grow = 1,
			wrap = true,
			line_height = LINE,
			text_size = T.type.small.size,
			color = function()
				return if H.dictation:get().state == "error" then C.danger_text else C.text_muted
			end,
		},
	}
end

local KIND_ICON = { history = "clock", memory = "brain", file = "file", selection = "pencil", tab = "globe" }

-- One chip over the field: an icon, the title, a faint detail and ×.
local function chip(lead: any, title: any, detail: any, remove: () -> ()): any
	return ui.row {
		h = 26,
		pl = 7,
		pr = 2,
		gap = 6,
		min_w = 0,
		max_w = 230,
		items = "center",
		rounded = T.radius.pill,
		bg = C.raised,
		border = 1,
		border_color = C.line_subtle,
		ui.div { w = 14, h = 14, shrink = 0, items = "center", justify = "center", color = C.text_muted, lead },
		ui.text { title, text_size = T.type.small.size, weight = 500, truncate = true, max_w = 130 },
		if detail ~= "" then ui.text { detail, text_size = 11.5, color = C.text_faint, truncate = true, min_w = 0, shrink = 1, max_w = 90 } else nil,
		B.pressable {
			w = 20,
			h = 20,
			shrink = 0,
			justify = "center",
			rounded = T.radius.pill,
			color = C.text_muted,
			hover = { bg = C.selected, color = C.text },
			role = "button",
			label = "Remove",
			on_click = remove,
			Icons.icon("close", 10),
		},
	}
end

-- The active tab, as a small card: its icon, title and "TAB host"; × leaves it out of this message.
local function pageCard(id: number): any
	return ui.row {
		h = 40,
		pl = 9,
		pr = 4,
		gap = 9,
		min_w = 0,
		max_w = 260,
		items = "center",
		rounded = T.radius.lg,
		bg = C.raised,
		ui.div {
			w = 24,
			h = 24,
			shrink = 0,
			rounded = T.radius.pill,
			items = "center",
			justify = "center",
			bg = C.inset,
			Tabtools.favicon(id, 14),
		},
		ui.column {
			min_w = 0,
			shrink = 1,
			gap = 1,
			ui.text {
				function()
					local t = H.tab(id)
					return if t then t.title else ""
				end,
				text_size = T.type.small.size,
				weight = 500,
				truncate = true,
			},
			ui.row {
				gap = 5,
				min_w = 0,
				ui.text { "TAB", text_size = 9.5, weight = 600, letter_spacing = 0.5, color = C.text_faint },
				ui.text {
					function()
						local t = H.tab(id)
						return if t then host(t.url) else ""
					end,
					text_size = 11,
					color = C.text_muted,
					truncate = true,
					min_w = 0,
				},
			},
		},
		B.pressable {
			w = 20,
			h = 20,
			shrink = 0,
			justify = "center",
			rounded = T.radius.pill,
			color = C.text_faint,
			hover = { bg = C.selected, color = C.text },
			role = "button",
			label = "Remove",
			on_click = function()
				Composer.pageOff:set(id)
			end,
			Icons.icon("close", 10),
		},
	}
end

-- The active tab and what `@` added, over the field.
local function contextChips(): any
	local keys = ui.computed(function(): { string }
		local list = {}
		local t = pageTab()
		if t then
			table.insert(list, "page:" .. t.id)
		end
		for i, a in Composer.attached:get() do
			table.insert(list, a.kind .. ":" .. a.ref)
		end
		return list
	end)
	local function find(key: string): any
		for _, a in Composer.attached:peek() do
			if a.kind .. ":" .. a.ref == key then
				return a
			end
		end
		return nil
	end
	return ui.show(function()
		return #keys:get() > 0
	end, function()
		return ui.each(keys, function(key: string): any
			local page = string.match(key, "^page:(%d+)$")
			if page then
				return pageCard(tonumber(page) :: number)
			end
			local a = find(key)
			local lead = if a.kind == "tab" and H.tab(tonumber(a.ref) or 0) then Tabtools.favicon(tonumber(a.ref) :: number, 14) else Icons.icon(KIND_ICON[a.kind] or "file", 13)
			return chip(lead, a.title, if a.kind == "tab" or a.kind == "history" then a.detail or "" else "", function()
				for i, b in Composer.attached:peek() do
					if b.kind .. ":" .. b.ref == key then
						Composer.attached:remove(i)
						break
					end
				end
			end)
		end, {
			key = function(k: string)
				return k
			end,
			direction = "row",
			flex_wrap = true,
			gap = 6,
			enter = { opacity = { 0, 1 }, scale = { 0.96, 1 }, duration = M.fast, ease = M.ease.out },
			exit = { opacity = { 1, 0 }, scale = { 1, 0.96 }, duration = M.exit, ease = M.ease.exit },
		})
	end)
end

local KIND_LABEL = { tab = "Tab", history = "History", memory = "Memory", file = "File" }

-- The `@` picker, over the composer: tabs, history, memory and files for what was typed after `@`.
local function mentionPicker(): any
	local function row(item: any, i: number): any
		local selected = ui.computed(function()
			return math.min(mentionSel:get(), #mentionItems:get()) == i
		end)
		local tab = if item.kind == "tab" then tonumber(item.ref) else nil
		return B.pressable {
			press_scale = 1,
			h = 36,
			px = 8,
			gap = 9,
			rounded = T.radius.sm,
			role = "option",
			label = item.title,
			bg = ui.tween(selected, { from = C.clear, to = C.selected, duration = M.fast, ease = M.ease.out }),
			hover = { bg = C.raised },
			on_press = function()
				pick(item)
			end,
			ui.div {
				w = 22,
				h = 22,
				shrink = 0,
				rounded = T.radius.sm,
				items = "center",
				justify = "center",
				bg = C.inset,
				color = C.text_muted,
				if tab and H.tab(tab) then Tabtools.favicon(tab, 14) else Icons.icon(KIND_ICON[item.kind] or "file", 13),
			},
			ui.text { item.title, grow = 1, shrink = 1, min_w = 0, truncate = true, text_size = T.type.label.size },
			ui.text { item.detail or "", shrink = 2, min_w = 0, max_w = 140, truncate = true, color = C.text_faint, text_size = T.type.small.size },
			ui.text { KIND_LABEL[item.kind] or "", shrink = 0, color = C.text_muted, text_size = 11 },
		}
	end
	return ui.show(function()
		return mention:get() ~= nil
	end, function()
		return ui.column(Menu.panel {
			mx = 12,
			mb = 6,
			p = 4,
			gap = 0,
			max_h = 300,
			overflow = "hidden",
			role = "listbox",
			label = "Attach",
			ui.show(function()
				return #mentionItems:get() == 0
			end, function()
				return ui.text {
					function()
						return if H.mentions:get().q == mention:get() then "Nothing matches" else "Searching…"
					end,
					px = 8,
					py = 9,
					color = C.text_muted,
					text_size = T.type.small.size,
				}
			end),
			ui.each(mentionItems, row, {
				key = function(item: any)
					return item.kind .. ":" .. item.ref
				end,
			}),
		})
	end)
end

local function composer(): any
	local focused = ui.state("composer_focused", false)
	local listening = ui.computed(function()
		local d = H.dictation:get() :: any
		return (d.state == "listening" or d.state == "error") and (d.target == nil or d.target == "composer")
	end)
	-- One draft per tab: switching tabs puts the draft away and brings back the new tab's.
	ui.effect(function()
		local t = H.active()
		local id = if t then t.id else 0
		if draftTab ~= nil and draftTab ~= id then
			drafts[draftTab] = draft:peek()
			draft:set(drafts[id] or "")
			drafts[id] = nil
		end
		draftTab = id
	end)
	-- A typed `@` (at the start or after a space, up to the end) opens the picker.
	ui.effect(function()
		local text = draft:get()
		local q = if text == escaped then nil else string.match(text, "^@([^%s@]*)$") or string.match(text, "%s@([^%s@]*)$")
		if q ~= mention:peek() then
			mention:set(q)
			mentionSel:set(1)
			if q then
				H.act("mention_search", q)
			end
		end
	end)
	-- "Ask" on the page card: the page goes with the next message again.
	ui.effect(function()
		if Page.asking:get() then
			Page.asking:set(false)
			Composer.pageOff:set(0)
			Composer.focus()
		end
	end)
	return ui.column { mentionPicker(), ui.column {
		mx = 10,
		px = 8,
		pt = 8,
		pb = 8,
		gap = 8,
		rounded = T.radius.xl,
		bg = C.field,
		border = 1,
		border_color = ui.tween(focused, { from = C.line_subtle, to = C.accent_line, duration = M.base, ease = M.ease.out }),
		cursor = "text",
		on_click = Composer.focus,
		ui.show(function()
			return #queued() > 0
		end, queueList),
		Strip.view(),
		contextChips(),
		ui.show(listening, listeningStrip),
		ui.row {
			items = "end",
			gap = 4,
			min_w = 0,
			plusMenu(),
			ui.textarea {
				ref = Composer.field,
				label = "Message",
				value = draft,
				wrap = true,
				placeholder = function()
					return if H.status() == "working" then "Reply, or steer the run…" else "Ask anything, or @ a tab or file"
				end,
				placeholder_color = C.text_faint,
				grow = 1,
				min_w = 0,
				h = function()
					local text = draft:get()
					local lines = 1
					for line in string.gmatch(text .. "\n", "([^\n]*)\n") do
						lines += math.floor(#line / 36)
					end
					local _, breaks = string.gsub(text, "\n", "")
					lines += breaks
					return math.clamp(lines, 1, 8) * LINE + 8
				end,
				px = 2,
				py = 4,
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
					local n = #mentionItems:peek()
					if mention:peek() ~= nil then
						if e.key == "Escape" then
							escaped = draft:peek()
							mention:set(nil)
							return true
						elseif e.key == "ArrowDown" and n > 0 then
							mentionSel:set(mentionSel:peek() % n + 1)
							return true
						elseif e.key == "ArrowUp" and n > 0 then
							mentionSel:set((mentionSel:peek() - 2) % n + 1)
							return true
						elseif (e.key == "Enter" or e.key == "Tab") and n > 0 then
							pick(mentionItems:peek()[math.min(mentionSel:peek(), n)])
							return true
						end
					end
					if e.key == "Enter" and not e.shift then
						send()
						return true
					end
					return false
				end,
			},
			micButton(listening),
			ui.div {
				w = 28,
				h = 28,
				shrink = 0,
				ui.presence(function()
					return if busy() and empty() then "stop" else "send"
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
	}, ui.row {
		h = 34,
		mx = 10,
		mb = 4,
		gap = 2,
		min_w = 0,
		items = "center",
		ProjectMenu.pill(),
		confirmToggle(),
		ui.div { grow = 1, min_w = 4 },
		Loadouts.pill(),
	} }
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
		mx = 10,
		mb = 10,
		p = 12,
		gap = 10,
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
