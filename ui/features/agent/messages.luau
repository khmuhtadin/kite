--!strict
-- The transcript: the user's prompts as bubbles, the agent's replies as markdown (a caret while streaming), its tool
-- calls as compact rows that open to their input and output, and errors. It follows the end while text streams in.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Orb = require("../../kit/orb")
local Sh = require("../../kit/shaders")
local H = require("../../host")
local Names = require("./names")
local Blocks = require("./blocks")
local Page = require("./pagecard")
local External = require("./external")
local Subagents = require("../subagents")
local Run = require("./run")
local contract = require("../../host/contract")
type Message = contract.Message

local C, M = T.color, T.motion
local Messages = {}

local TOOL_ICONS: { [string]: string } = {
	read = "file", read_file = "file", write = "pencil", write_file = "pencil", edit = "pencil", edit_file = "pencil",
	multiedit = "pencil", bash = "terminal", shell = "terminal", grep = "search", glob = "search", list = "folder",
	ls = "folder", websearch = "search", webfetch = "globe", spawn = "branch", task = "branch", agent = "branch",
}
local function toolIcon(name: string?): string
	return TOOL_ICONS[string.lower(name or "")] or "globe"
end

-- The caret at the end of a reply while it streams: a kite-orange block, blinking (still under reduced motion).
local function caret(): any
	local ref = ui.ref()
	return ui.div {
		ref = ref,
		w = 8,
		h = 16,
		mt = -2,
		rounded = 2,
		bg = C.accent,
		on_mount = function()
			if not M.reduced then
				anime.animate(ref, { opacity = { 1, 0.15 }, duration = 520, loop = true, alternate = true, ease = M.ease.move })
			end
		end,
	}
end

local CONTEXT_ICON = { tab = "globe", history = "clock", memory = "brain", file = "file", selection = "pencil" }

local function userRow(id: number): any
	local m = H.message(id)
	local steer = m ~= nil and m.steer == true
	return ui.column {
		items = "end",
		pl = 40,
		gap = 4,
		-- Sent while the agent worked: it steered the running turn.
		if steer
			then ui.row {
				gap = 5,
				items = "center",
				pr = 4,
				color = C.accent_text,
				Icons.icon("steer", 12),
				ui.text { "steering", text_size = T.type.small.size, weight = 500 },
			}
			else nil,
		-- What went with it: the page, `@` attachments, a selection.
		if m and m.context and #m.context > 0
			then ui.row {
				gap = 4,
				flex_wrap = "wrap",
				justify = "end",
				(function(): ...any
					local chips = {}
					for _, c in (m.context :: { any }) do
						-- The page that went with it: a card with its title and site, as in Ask.
						if c.kind == "tab" then
							table.insert(chips, ui.row {
								h = 48,
								pl = 8,
								pr = 14,
								gap = 10,
								max_w = 280,
								items = "center",
								rounded = T.radius.lg,
								bg = C.card,
								border = 1,
								border_color = C.line_subtle,
								ui.div {
									w = 32,
									h = 32,
									shrink = 0,
									rounded = T.radius.md,
									items = "center",
									justify = "center",
									bg = C.inset,
									color = C.text_muted,
									Icons.icon("globe", 15),
								},
								ui.column {
									min_w = 0,
									gap = 1,
									ui.text { c.title, truncate = true, text_size = T.type.label.size, weight = 500, color = C.text },
									if c.detail then ui.text { c.detail, truncate = true, text_size = T.type.small.size, color = C.text_muted } else nil,
								},
							})
							continue
						end
						table.insert(chips, ui.row {
							h = 22,
							px = 7,
							gap = 5,
							max_w = 220,
							items = "center",
							rounded = T.radius.pill,
							bg = C.inset,
							border = 1,
							border_color = C.line_subtle,
							color = C.text_muted,
							Icons.icon(CONTEXT_ICON[c.kind] or "globe", 11),
							ui.text { c.title, truncate = true, min_w = 0, text_size = 11.5, color = C.text_secondary },
						})
					end
					return table.unpack(chips)
				end)(),
			}
			else nil,
		ui.column {
			bg = if steer then C.accent_wash else C.raised,
			border = 1,
			border_color = if steer then C.accent_line else C.line_subtle,
			rounded = T.radius.lg,
			px = 14,
			py = 10,
			shrink = 1,
			selectable = true,
			ui.text {
				function()
					local msg = H.message(id)
					return if msg then msg.text else ""
				end,
				wrap = true,
				color = C.text,
				line_height = 21,
			},
		},
	}
end

-- A reply: markdown (a caret while streaming), or with math set once it finished, then any rich blocks.
local function assistantRow(id: number): any
	local streaming = ui.computed(function()
		local m = H.message(id)
		return m ~= nil and m.streaming == true
	end)
	local hasMath = ui.computed(function()
		local m = H.message(id)
		return m ~= nil and m.math ~= nil and #m.math > 0 and not m.streaming
	end)
	local hasText = ui.computed(function()
		local m = H.message(id)
		return m ~= nil and (m.text ~= "" or m.streaming == true)
	end)
	local blockCount = ui.computed(function()
		local m = H.message(id)
		return if m and m.blocks then #m.blocks else 0
	end)
	return ui.column {
		gap = 12,
		ui.show(hasText, function()
			return ui.show(hasMath, function()
				local m = H.message(id) :: Message
				return Blocks.text(m.text, m.math :: { any })
			end, function()
				return ui.column {
					gap = 4,
					ui.markdown_view {
						function()
							local m = H.message(id)
							return if m then m.text else ""
						end,
						gap = 12,
						text_size = T.type.body.size,
						line_height = 22,
						color = C.text,
						breaks = false,
					},
					ui.show(streaming, caret),
				}
			end)
		end),
		ui.show(function()
			return blockCount:get() > 0
		end, function()
			local m = H.message(id) :: Message
			local list = {}
			for _, b in m.blocks :: { any } do
				table.insert(list, Blocks.block(b))
			end
			return ui.column { gap = 10, table.unpack(list) }
		end),
	}
end

local function toolRow(id: number): any
	local open = ui.use_state(false)
	local chevron = ui.ref()
	local function msg(): Message?
		return H.message(id)
	end
	ui.effect(function()
		local o = open:get()
		if chevron:get() then
			anime.animate(chevron, { rotate = if o then 90 else 0, duration = M.base, ease = M.ease.out })
		end
	end)
	return ui.column {
		gap = 4,
		B.pressable {
			press_scale = 1,
			h = 34,
			px = 6,
			mx = -6,
			gap = 10,
			rounded = T.radius.md,
			color = C.text_muted,
			hover = { bg = C.raised, color = C.text_secondary },
			role = "button",
			label = function()
				local m = msg()
				return if m then (m.tool or "tool") .. " " .. m.text else ""
			end,
			on_click = function()
				open:set(not open:peek())
			end,
			ui.div {
				w = 24,
				h = 24,
				shrink = 0,
				rounded = T.radius.sm,
				items = "center",
				justify = "center",
				bg = C.inset,
				border = 1,
				border_color = C.line_subtle,
				color = C.accent_text,
				Icons.icon(toolIcon(if msg() then (msg() :: Message).tool else nil), 13),
			},
			ui.text {
				function()
					local m = msg()
					return if m then m.tool or "tool" else ""
				end,
				color = C.text_secondary,
				weight = T.type.label.weight,
				text_size = T.type.label.size,
				shrink = 0,
			},
			ui.text {
				function()
					local m = msg()
					return if m then m.text else ""
				end,
				grow = 1,
				truncate = true,
				font = T.font.mono,
				text_size = T.type.mono.size,
			},
			ui.div { ref = chevron, Icons.icon("chevron_right", 13) },
		},
		ui.show(open, function()
			local ref = ui.ref()
			return ui.column {
				ref = ref,
				bg = C.inset,
				rounded = T.radius.md,
				border = 1,
				border_color = C.line_subtle,
				ml = 34,
				px = 12,
				py = 10,
				selectable = true,
				on_mount = function()
					anime.animate(ref, { opacity = { 0, 1 }, y = { -4, 0 }, duration = M.medium, ease = M.ease.enter })
				end,
				ui.text {
					function()
						local m = msg()
						return if m then m.detail or "(no detail)" else ""
					end,
					wrap = true,
					font = T.font.mono,
					text_size = T.type.mono.size,
					line_height = 19,
					color = C.text_secondary,
				},
			}
		end),
	}
end

local function errorRow(id: number): any
	return ui.row {
		gap = 10,
		px = 14,
		py = 12,
		items = "start",
		rounded = T.radius.lg,
		bg = C.danger_surface,
		border = 1,
		border_color = C.danger_line,
		color = C.danger_text,
		role = "alert",
		ui.div { mt = 1, Icons.icon("warning", 15) },
		ui.text {
			function()
				local m = H.message(id)
				return if m then m.text else ""
			end,
			grow = 1,
			wrap = true,
			line_height = 21,
			selectable = true,
		},
	}
end

local function row(id: any): any
	if type(id) == "string" then
		return Run.view(id)
	end
	local m = H.message(id)
	local role = if m then m.role else "assistant"
	if role == "user" then
		return userRow(id)
	elseif role == "tool" and m and (m.tool == "Agent" or m.tool == "Task") then
		return Subagents.native(id)
	elseif role == "tool" then
		return toolRow(id)
	elseif role == "error" then
		return errorRow(id)
	end
	return assistantRow(id)
end

-- Nothing said yet: Kite's mark in a dithered halo, the agent's name in the display face, what it can do, and a few
-- starting points that send at once.
local STARTERS = {
	{ icon = "folder", text = "Tidy up the project folder and tell me what changed" },
}

local function starter(s: { icon: string, text: string }): any
	return B.pressable {
		press_scale = 0.98,
		h = 40,
		px = 12,
		gap = 10,
		w_full = true,
		rounded = T.radius.md,
		bg = C.card,
		border = 1,
		border_color = C.line_subtle,
		color = C.text_secondary,
		hover = { bg = C.raised, color = C.text, border_color = C.line },
		role = "button",
		label = s.text,
		on_click = function()
			H.act("send_message", s.text)
		end,
		ui.div { color = C.accent_text, Icons.icon(s.icon, 15) },
		ui.text { s.text, grow = 1, truncate = true, text_size = T.type.label.size },
		ui.div { color = C.text_faint, Icons.icon("arrow_up", 13) },
	}
end

local function empty(): any
	local starters = {}
	for _, s in STARTERS do
		table.insert(starters, starter(s))
	end
	return ui.scroll {
		grow = 1,
		min_h = 0,
		ui.column {
		min_h = "100%",
		items = "center",
		justify = "center",
		gap = 18,
		px = 24,
		py = 16,
		ui.div {
			w = 104,
			h = 104,
			items = "center",
			justify = "center",
			relative = true,
			ui.div(Sh.fill({ absolute = true, left = 0, top = 0, w = 104, h = 104, rounded = 52 }, Sh.recipe.halo, C.accent, 0.5)),
			Orb { status = H.status, size = 46 },
		},
		ui.column {
			items = "center",
			gap = 8,
			ui.text {
				function()
					local chat = H.chat:get()
					local a = H.agent(if chat then chat.agent else nil)
					return if a then "What should\n" .. Names.name(a) .. " do?" else "Where should\nKite fly today?"
				end,
				font = T.font.display,
				text_size = T.type.display.size,
				weight = T.type.display.weight,
				align = "center",
				wrap = true,
				line_height = 34,
			},
			ui.text {
				"It reads and edits files in the project folder, runs commands and uses your tabs. Anything risky asks first.",
				wrap = true,
				align = "center",
				color = C.text_muted,
				line_height = 21,
				max_w = 300,
			},
		},
		ui.column { gap = 6, w_full = true, max_w = 340, Page.starter(), table.unpack(starters) },
		External.view(),
		},
	}
end

-- One chat's transcript (rebuilt, crossfading, when another chat opens: message ids are per chat).
local function transcript(): any
	local hasMessages = ui.computed(function()
		return #H.messageIds:get() > 0
	end)
	return ui.show(
		hasMessages,
		function()
			return ui.scroll {
				grow = 1,
				follow = true,
				ui.each(Run.ids, row, {
					key = function(id: any)
						return id
					end,
					gap = 16,
					px = 18,
					pt = 10,
					pb = 18,
					enter = { opacity = { 0, 1 }, y = { 6, 0 }, duration = M.medium, ease = M.ease.enter },
				}),
			}
		end,
		empty
	)
end

function Messages.view(): any
	return ui.presence(function()
		local chat = H.chat:get()
		return if chat then tostring(chat.id) else "none"
	end, transcript, {
		grow = 1,
		min_h = 0,
		mode = "wait",
		enter = { opacity = { 0, 1 }, duration = M.base, ease = M.ease.out },
		exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
	})
end

return Messages
