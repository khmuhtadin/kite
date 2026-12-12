--!strict
-- The transcript: the user's prompts as bubbles, the agent's replies as markdown (a caret while streaming), its tool
-- calls as compact rows that open to their input and output, and errors. It follows the end while text streams in.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local H = require("../../host")
local Blocks = require("./blocks")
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

-- The caret at the end of a reply while it streams: a magenta block, blinking (still under reduced motion).
local function caret(): any
	local ref = ui.ref()
	return ui.div {
		ref = ref,
		w = 8,
		h = 18,
		rounded = T.radius.xs,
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
		pl = 48,
		gap = 6,
		-- Sent while the agent worked: it steered the running turn.
		if steer then ui.text { "steering", text_size = 13, weight = T.type.label.weight, color = C.text } else nil,
		-- What went with it: the page, `@` attachments, a selection.
		if m and m.context and #m.context > 0
			then ui.row {
				gap = 6,
				flex_wrap = "wrap",
				justify = "end",
				items = "center",
				(function(): ...any
					local chips = {}
					for _, c in (m.context :: { any }) do
						-- The page that went with it: a card with its title and site.
						if c.kind == "tab" then
							table.insert(chips, ui.row {
								h = 46,
								pl = 8,
								pr = 12,
								gap = 10,
								max_w = 280,
								items = "center",
								rounded = T.radius.lg,
								bg = C.elevated,
								border = 1,
								border_color = C.line,
								ui.div {
									w = 28,
									h = 28,
									shrink = 0,
									rounded = T.radius.md,
									items = "center",
									justify = "center",
									bg = C.selected,
									color = C.text_muted,
									Icons.icon("globe", 14),
								},
								ui.column {
									min_w = 0,
									ui.text { c.title, truncate = true, text_size = 13, weight = T.type.label.weight, color = C.text },
									if c.detail then ui.text { c.detail, truncate = true, text_size = 12, color = C.text_muted } else nil,
								},
							})
							continue
						end
						table.insert(chips, ui.row {
							h = 30,
							px = 10,
							gap = 6,
							max_w = 220,
							items = "center",
							rounded = T.radius.pill,
							bg = C.elevated,
							border = 1,
							border_color = C.line,
							color = C.text_muted,
							Icons.icon(CONTEXT_ICON[c.kind] or "globe", 12),
							ui.text { c.title, truncate = true, min_w = 0, text_size = 13, color = C.text },
						})
					end
					return table.unpack(chips)
				end)(),
			}
			else nil,
		ui.column {
			bg = C.selected,
			border = if steer then 1.5 else nil,
			border_color = C.accent,
			rounded = T.radius.lg,
			px = 14,
			py = if steer then 10 else 12,
			shrink = 1,
			selectable = true,
			ui.text {
				function()
					local msg = H.message(id)
					return if msg then msg.text else ""
				end,
				wrap = true,
				color = C.text,
				text_size = T.type.chat.size,
				line_height = 22,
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
		gap = 10,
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
						gap = 9,
						text_size = T.type.chat.size,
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
			h = 26,
			px = 6,
			mx = -6,
			gap = 10,
			rounded = T.radius.md,
			color = C.text_muted,
			hover = { bg = C.raised, color = C.text },
			role = "button",
			label = function()
				local m = msg()
				return if m then (m.tool or "tool") .. " " .. m.text else ""
			end,
			on_click = function()
				open:set(not open:peek())
			end,
			Icons.icon(toolIcon(if msg() then (msg() :: Message).tool else nil), 12),
			ui.text {
				function()
					local m = msg()
					return if m then (Subagents.parts((m.tool or "tool") .. " " .. m.text)) else ""
				end,
				text_size = 13,
				shrink = 0,
			},
			ui.text {
				function()
					local m = msg()
					return if m then select(2, Subagents.parts((m.tool or "tool") .. " " .. m.text)) else ""
				end,
				grow = 1,
				truncate = true,
				text_size = 13,
			},
			ui.div { ref = chevron, Icons.icon("chevron_right", 12) },
		},
		ui.show(open, function()
			local ref = ui.ref()
			return ui.column {
				ref = ref,
				bg = C.inset,
				rounded = T.radius.md,
				ml = 22,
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
		rounded = T.radius.md,
		bg = C.danger_wash,
		border = 1,
		border_color = C.danger,
		color = C.danger,
		role = "alert",
		ui.div { mt = 3, Icons.icon("warning", 14) },
		ui.text {
			function()
				local m = H.message(id)
				return if m then m.text else ""
			end,
			grow = 1,
			wrap = true,
			line_height = 20,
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

-- Nothing said yet: three outlined squares, the middle one magenta, centred.
local function empty(): any
	local function square(color: string): any
		return ui.div { w = 40, h = 40, border = 1.5, border_color = color }
	end
	return ui.row {
		grow = 1,
		min_h = 0,
		gap = 8,
		items = "center",
		justify = "center",
		square(C.line_strong),
		square(C.accent),
		square(C.line_strong),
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
					gap = 12,
					px = 16,
					pt = 4,
					pb = 16,
					enter = if M.reduced then nil else { opacity = { 0, 1 }, duration = M.base, ease = M.ease.out },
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
