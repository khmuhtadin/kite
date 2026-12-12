--!strict
-- The new-tab page, drawn where the page is while the active tab is a new tab ("about:blank": Rust keeps that page
-- hidden). The Kite wordmark over the Light grid and one field: Search goes to what was typed in this tab (bookmark and history
-- suggestions under the field); Agent starts a full-screen chat with it. Tab switches the mode, ⌘↵ always
-- asks the agent, and the mode is remembered. The mic dictates into the field (hold to talk).
local T = require("../kit/tokens")
local Focus = require("../kit/focus")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local LightGrid = require("../kit/lightgrid")
local Tip = require("../kit/tooltip")
local H = require("../host")
local Tabtools = require("./tabtools")

local C, M = T.color, T.motion
local Newtab = {}

Newtab.URL = "about:blank"
Newtab.mode = ui.persist("newtab_mode", "search")
Newtab.text = ui.state("newtab_text", "")
local field = ui.ref()

-- The active tab is a new tab: the view is up (in a split, over its pane). Not under a peek: the peeked page is
-- shown where it would draw.
function Newtab.shown(): boolean
	local t = H.active()
	return t ~= nil and t.url == Newtab.URL and H.peek:get() == nil
end

-- Kite's mark (brand/README.md): four squares turned 45 degrees into a kite, the right one lit.
local function mark(): any
	local cell, gap = 18, 3
	local side = cell * 2 + gap
	local function square(x: number, y: number, bg: string): any
		return ui.div { absolute = true, left = x, top = y, w = cell, h = cell, bg = bg }
	end
	return ui.div {
		w = 56,
		h = 56,
		shrink = 0,
		items = "center",
		justify = "center",
		role = "img",
		label = "Kite",
		ui.div {
			relative = true,
			w = side,
			h = side,
			shrink = 0,
			rotate = 45,
			square(0, 0, C.text),
			square(cell + gap, 0, C.accent),
			square(0, cell + gap, C.text),
			square(cell + gap, cell + gap, C.text),
		},
	}
end

-- Give the field the keyboard (⌘T; the view also takes it as it mounts).
function Newtab.focus()
	ui.after(30, Focus.guard(function()
		local el = field:get()
		if el then
			el:focus()
		end
	end))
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

-- Search | Agent: a well, the chosen side lit in the accent.
local function modeToggle(): any
	local function option(value: string, label: string): any
		local on = ui.computed(function()
			return (if agentMode() then "agent" else "search") == value
		end)
		return B.pressable {
			press_scale = 1,
			h = 33,
			px = 14,
			rounded = T.radius.md,
			role = "radio",
			checked = on,
			label = label,
			text_size = T.type.label.size,
			weight = T.type.label.weight,
			bg = ui.tween(on, { from = C.clear, to = C.accent, duration = M.fast, ease = M.ease.out }),
			color = ui.tween(on, { from = C.text_muted, to = C.on_accent, duration = M.fast, ease = M.ease.out }),
			shadow = function()
				return if on:get() then T.shadow.button else false
			end,
			hover = { color = C.text },
			on_click = function()
				Newtab.mode:set(value)
				Newtab.focus()
			end,
			ui.text { label },
		}
	end
	return ui.show(H.ai_enabled, function()
		return ui.row(Tip.add({
			p = 4,
			gap = 4,
			shrink = 0,
			rounded = 12,
			bg = C.window,
			role = "radiogroup",
			label = "Mode",
			option("search", "Search"),
			option("agent", "Agent"),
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
		w = 32,
		h = 32,
		shrink = 0,
		justify = "center",
		rounded = T.radius.md,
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

-- Bookmark and history matches under the field: rows split by hairlines, the kind at the right.
local function suggestions(shown: any, sel: any, go: (url: string) -> ()): any
	local function row(s: any, i: number): any
		local selected = ui.computed(function()
			return sel:get() == i
		end)
		return ui.column {
			ui.div { h = 1, bg = if i == 1 then C.clear else C.line },
			B.pressable {
				press_scale = 1,
				h = 46,
				px = 4,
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
				ui.text { s.title, truncate = true, min_w = 0, shrink = 1, text_size = T.type.chat.size, color = C.text },
				-- Where it goes, so two entries with one title can be told apart.
				ui.text { (string.gsub(string.match(s.url, "^%a+://([^/?#]+)") or "", "^www%.", "")), truncate = true, min_w = 0, grow = 1,
					color = C.text_faint, text_size = T.type.small.size },
				ui.text { if s.kind == "bookmark" then "Bookmark" else "History", shrink = 0, color = C.text_muted, text_size = T.type.note.size },
			},
		}
	end
	return ui.show(shown, function()
		return ui.column {
			absolute = true,
			top = 56 + 28,
			left = 0,
			right = 0,
			z = 2,
			role = "listbox",
			ui.each(H.suggestions, row, { key = function(s: any)
				return s.url
			end }),
		}
	end)
end

local compact = ui.state("newtab_compact", false)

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
		max_w = 640,
		relative = true,
		-- The view's one focused thing: the accent stroke and glow.
		ui.row {
			h = 56,
			pl = 20,
			pr = 8,
			gap = 12,
			items = "center",
			rounded = T.radius.xl,
			bg = C.elevated,
			border = 1.5,
			border_color = ui.tween(focused, { from = C.line, to = C.accent, duration = M.base, ease = M.ease.out }),
			shadow = T.shadow.glow,
			ui.input {
				ref = field,
				label = "Search or type a URL",
				value = Newtab.text,
				-- Shorter in a split pane, so it fits on one line.
				placeholder = function()
					local narrow = compact:get()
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
				text_size = T.type.title.size,
				caret_color = C.accent,
				focus = { border = 0 },
				on_mount = Newtab.focus,
				on_focus = function()
					Focus.claim()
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
			ui.show(function()
				return not compact:get()
			end, mic),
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
	ui.effect(function()
		local _, w = box()
		compact:set(w > 0 and w < 560)
	end)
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
				return if compact:get() then 20 else 48
			end,
			pb = 72,
			gap = 28,
			items = "center",
			justify = "center",
			overflow = "hidden",
			rounded = T.radius.card,
			bg = C.window,
			-- Keep the full-size grid and its blurred lights static. Ease in just the wordmark;
			-- the field is ready for typing on the first frame, including during a sidebar fold.
			LightGrid(),
			ui.column {
				ref = ref,
				items = "center",
				on_mount = function()
					if not M.reduced then
						anime.animate(ref, { opacity = { 0, 1 }, y = { 4, 0 }, duration = M.base, ease = M.ease.out })
					end
				end,
				mark(),
				ui.text { "Kite", mt = 20, font = T.font.brand, text_size = T.type.hero.size, weight = T.type.hero.weight,
					line_height = 76, letter_spacing = -0.02 * T.type.hero.size, color = C.text },
				-- Not in a split pane: the wordmark and the field are enough there.
				ui.show(function()
					return not H.split:get().shown
				end, function()
					return ui.text { function()
						return if H.ai_enabled:get() then "Search the web, or hand it to the agent." else "Search the web."
					end, mt = 28, text_size = 18, line_height = 22, color = C.text_muted,
						align = "center" }
				end),
			},
			bar(),
		}
		end),
	}
end

return Newtab
