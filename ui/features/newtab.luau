--!strict
-- The new-tab page, drawn where the page is while the active tab is a new tab ("about:blank": Rust keeps that page
-- hidden). Kite's dithered orb and one field: Search goes to what was typed in this tab (bookmark and history
-- suggestions under the field); Agent starts a full-screen chat with it. Tab switches the mode, ⌘↵ always
-- asks the agent, and the mode is remembered. The mic dictates into the field (hold to talk).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Sh = require("../kit/shaders")
local Menu = require("../kit/menu")
local Tip = require("../kit/tooltip")
local H = require("../host")
local Tabtools = require("./tabtools")

local C, M = T.color, T.motion
local Newtab = {}

Newtab.URL = "about:blank"
Newtab.mode = ui.persist("newtab_mode", "search")
Newtab.text = ui.state("newtab_text", "")
local field = ui.ref()

-- The active tab is a new tab: the view is up (in a split, over its pane).
function Newtab.shown(): boolean
	local t = H.active()
	return t ~= nil and t.url == Newtab.URL
end

-- Give the field the keyboard (⌘T; the view also takes it as it mounts).
function Newtab.focus()
	ui.after(30, function()
		local el = field:get()
		if el then
			el:focus()
		end
	end)
end

local function agentMode(): boolean
	return Newtab.mode:get() == "agent" and H.ai_enabled:get()
end

local function toggleMode()
	Newtab.mode:set(if Newtab.mode:peek() == "agent" then "search" else "agent")
end

-- A new full-screen chat with the open chat's agent (else the first one found), its first message the prompt.
local function ask(prompt: string)
	local chat = H.chat:peek()
	local first = H.agents:peek()[1]
	local agent = if chat then chat.agent elseif first then first.id else "claude-code"
	H.act("new_chat", { agent = agent })
	H.act("agent_fullscreen", true)
	H.act("send_message", prompt)
	Newtab.text:set("")
end

-- The orb: kite orange over a soft dithered halo; it breathes while the field asks the agent.
local function orb(): any
	local size = 112
	return ui.div {
		w = 260,
		h = 180,
		relative = true,
		items = "center",
		justify = "center",
		role = "img",
		label = "Kite",
		ui.div(Sh.fill({ absolute = true, left = -30, top = -40, w = 320, h = 240 }, Sh.recipe.halo, C.accent, 0.22)),
		ui.presence(agentMode, function(agent: boolean)
			local recipe = table.clone(if agent then Sh.recipe.orb_live else Sh.recipe.orb)
			recipe.cell = 2
			return ui.div(Sh.fill({ w = size, h = size, rounded = size / 2, bg = C.orb_working }, recipe, C.accent_hover))
		end, {
			w = size,
			h = size,
			enter = { opacity = { 0, 1 }, duration = M.medium, ease = M.ease.out },
			exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
		}),
	}
end

-- Search | Agent: a pill track, the chosen side raised (Agent in kite orange).
local function modeToggle(): any
	local function option(value: string, label: string, icon: string): any
		local on = ui.computed(function()
			return (if agentMode() then "agent" else "search") == value
		end)
		return B.pressable {
			press_scale = 1,
			h = 34,
			px = 13,
			gap = 6,
			rounded = T.radius.pill,
			role = "radio",
			checked = on,
			label = label,
			text_size = T.type.label.size,
			weight = 500,
			bg = ui.tween(on, { from = C.clear, to = if value == "agent" then C.accent_wash else C.selected, duration = M.fast, ease = M.ease.out }),
			color = ui.tween(on, { from = C.text_muted, to = if value == "agent" then C.accent_text else C.text, duration = M.fast, ease = M.ease.out }),
			hover = { color = C.text },
			on_click = function()
				Newtab.mode:set(value)
				Newtab.focus()
			end,
			Icons.icon(icon, 14),
			ui.text { label },
		}
	end
	return ui.show(H.ai_enabled, function()
		return ui.row(Tip.add({
			p = 3,
			gap = 2,
			shrink = 0,
			rounded = T.radius.pill,
			bg = C.inset,
			role = "radiogroup",
			label = "Mode",
			option("search", "Search", "search"),
			option("agent", "Agent", "sparkle"),
		}, "Switch mode", "⇥"))
	end)
end

-- Hold to dictate into the field (the words go in when released).
local function mic(): any
	local mine = false
	local listening = ui.computed(function()
		local s = H.dictation:get().state
		return mine and (s == "listening" or s == "error")
	end)
	ui.effect(function()
		local d = H.dictation:get()
		if mine and d.final then
			mine = false
			if d.text ~= "" then
				local text = Newtab.text:peek()
				Newtab.text:set(if text == "" or string.match(text, "%s$") then text .. d.text else text .. " " .. d.text)
			end
			Newtab.focus()
		end
	end)
	return B.pressable(Tip.add({
		w = 36,
		h = 36,
		shrink = 0,
		justify = "center",
		rounded = T.radius.pill,
		label = "Dictate",
		color = ui.tween(listening, { from = C.text_muted, to = C.on_accent, duration = M.fast, ease = M.ease.out }),
		bg = ui.tween(listening, { from = C.clear, to = C.accent, duration = M.fast, ease = M.ease.out }),
		hover = { bg = C.raised, color = C.text },
		on_press = function()
			mine = true
			H.act("dictation_start")
		end,
		on_release = function()
			H.act("dictation_stop")
		end,
		Icons.icon("mic", 16),
	}, "Hold to dictate"))
end

local function suggestions(shown: any, sel: any, go: (url: string) -> ()): any
	local function row(s: any, i: number): any
		local selected = ui.computed(function()
			return sel:get() == i
		end)
		return B.pressable {
			press_scale = 1,
			h = 40,
			px = 12,
			gap = 12,
			rounded = T.radius.md,
			role = "option",
			label = s.title,
			checked = selected,
			bg = function()
				return if selected:get() then C.selected else C.clear
			end,
			hover = { bg = C.raised },
			on_click = function()
				go(s.url)
			end,
			ui.div { color = if s.kind == "bookmark" then C.accent_text else C.text_muted, Icons.icon(if s.kind == "bookmark" then "star" else "clock", 15) },
			ui.text { s.title, truncate = true, min_w = 0, shrink = 1 },
			ui.text { (string.gsub(string.gsub(s.url, "^https?://", ""), "^www%.", "")), truncate = true, min_w = 0, grow = 1,
				color = C.text_faint, text_size = T.type.small.size },
		}
	end
	return ui.show(shown, function()
		return ui.column(Menu.panel {
			absolute = true,
			top = 62,
			left = 0,
			right = 0,
			z = 2,
			p = 6,
			rounded = T.radius.xl,
			role = "listbox",
			ui.each(H.suggestions, row, { key = function(s: any)
				return s.url
			end }),
		})
	end)
end

local function bar(): any
	local focused = ui.state("newtab_focused", false)
	local sel = ui.state("newtab_sel", 0)
	local shown = ui.computed(function()
		return focused:get() and not agentMode() and #H.suggestions:get() > 0 and Newtab.text:get() ~= ""
	end)
	ui.effect(function()
		local text = Newtab.text:get()
		sel:set(0)
		if focused:peek() and not agentMode() then
			H.act("suggest", text)
		end
	end)
	local function go(url: string)
		Newtab.text:set("")
		H.act("navigate", url)
	end
	return ui.column {
		w_full = true,
		max_w = 680,
		relative = true,
		ui.row {
			h = 56,
			pl = 20,
			pr = 7,
			gap = 10,
			items = "center",
			rounded = T.radius.pill,
			bg = C.field,
			border = 1,
			border_color = ui.tween(focused, { from = C.line, to = C.accent_line, duration = M.base, ease = M.ease.out }),
			shadow = T.shadow.card,
			ui.div {
				color = function()
					return if agentMode() then C.accent_text else C.text_muted
				end,
				ui.show(agentMode, function()
					return Icons.icon("sparkle", 17)
				end, function()
					return Icons.icon("search", 17)
				end),
			},
			ui.input {
				ref = field,
				label = "Search or type a URL",
				value = Newtab.text,
				-- Shorter in a split pane, so it fits on one line.
				placeholder = function()
					local narrow = H.split:get().shown
					if agentMode() then
						return if narrow then "Ask…" else "Ask the agent to do anything"
					end
					return if narrow then "Search…" else "Search or type a URL"
				end,
				placeholder_color = C.text_faint,
				grow = 1,
				min_w = 0,
				h = 40,
				px = 0,
				py = 0,
				bg = C.clear,
				border = 0,
				color = C.text,
				text_size = 16,
				caret_color = C.accent,
				focus = { border = 0 },
				on_mount = Newtab.focus,
				on_focus = function()
					focused:set(true)
				end,
				on_blur = function()
					-- After a press on a suggestion lands.
					ui.after(150, function()
						focused:set(false)
					end)
				end,
				on_key = function(e)
					local n = #H.suggestions:peek()
					if e.key == "Tab" and not e.shift and H.ai_enabled:peek() then
						toggleMode()
						return true
					elseif e.key == "ArrowDown" and shown:peek() then
						sel:set(math.min(sel:peek() + 1, n))
						return true
					elseif e.key == "ArrowUp" and shown:peek() then
						sel:set(math.max(sel:peek() - 1, 0))
						return true
					elseif e.key == "Enter" then
						local typed = string.match(Newtab.text:peek(), "^%s*(.-)%s*$") or ""
						local pick = H.suggestions:peek()[sel:peek()]
						if (e.cmd or agentMode()) and H.ai_enabled:peek() then
							if typed ~= "" then
								ask(typed)
							end
						elseif shown:peek() and pick then
							go(pick.url)
						elseif typed ~= "" then
							go(typed)
						end
						return true
					elseif e.key == "Escape" then
						Newtab.text:set("")
						return true
					end
					return false
				end,
			},
			mic(),
			modeToggle(),
		},
		suggestions(shown, sel, go),
	}
end

Tabtools.focusNewTab = Newtab.focus

function Newtab.view(): any
	local width = ui.use_state(0)
	-- A new tab made active (the sidebar's New Tab, ⌘T, a click on its row) takes the keyboard into its field: the
	-- view stays mounted from one new tab to the next, so on_mount alone doesn't run again.
	local activeId = ui.computed(function(): number
		local t = H.active()
		return if t and t.url == Newtab.URL then t.id else 0
	end)
	ui.effect(function()
		if activeId:get() ~= 0 then
			-- One field for every new tab: another one starts empty.
			Newtab.text:set("")
			Newtab.focus()
		end
	end)
	-- In a split, the active pane's box; else the whole page.
	local function box(): (number, number)
		local split = H.split:get()
		local t = H.active()
		local i = if split.shown and t then table.find(split.tabs, t.id) else nil
		if not i then
			return 0, width:get()
		end
		return Tabtools.pane(width:get(), i)
	end
	return ui.div {
		absolute = true,
		left = 0,
		top = 0,
		right = 0,
		bottom = 0,
		pointer_events = false,
		on_resize = function(size: any)
			width:set(size.w)
		end,
		ui.show(Newtab.shown, function()
		local ref = ui.ref()
		return ui.column {
			ref = ref,
			absolute = true,
			pointer_events = true,
			left = function()
				return (box())
			end,
			w = function()
				local _, w = box()
				return w
			end,
			top = 0,
			bottom = 0,
			-- Narrower in a split pane.
			px = function()
				return if H.split:get().shown then 20 else 40
			end,
			pb = 72,
			gap = 28,
			items = "center",
			justify = "center",
			bg = C.page,
			on_mount = function()
				if not M.reduced then
					anime.animate(ref, { opacity = { 0, 1 }, duration = M.fast, ease = M.ease.out })
				end
			end,
			orb(),
			bar(),
		}
		end),
	}
end

return Newtab
