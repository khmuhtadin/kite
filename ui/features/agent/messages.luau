--!strict
-- The transcript: the user's prompts as bubbles, the agent's replies as markdown (a caret while streaming), its tool
-- calls as compact rows that open to their input and output, and errors. It follows the end while text streams in.
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Orb = require("../../kit/orb")
local H = require("../../host")
local contract = require("../../host/contract")
type Message = contract.Message

local C, M = T.color, T.motion
local Messages = {}

local TOOL_ICONS: { [string]: string } = {
	read = "file", read_file = "file", write = "pencil", write_file = "pencil", edit = "pencil", edit_file = "pencil",
	multiedit = "pencil", bash = "terminal", shell = "terminal", grep = "search", glob = "search", list = "folder",
	ls = "folder", websearch = "search", webfetch = "globe",
}
local function toolIcon(name: string?): string
	return TOOL_ICONS[string.lower(name or "")] or "globe"
end

-- The block caret at the end of a reply while it streams, blinking (still under reduced motion).
local function caret(): any
	local ref = ui.ref()
	return ui.div {
		ref = ref,
		w = 7,
		h = 14,
		mt = 2,
		rounded = 1.5,
		bg = C.text_secondary,
		on_mount = function()
			if not M.reduced then
				anime.animate(ref, { opacity = { 1, 0.15 }, duration = 520, loop = true, alternate = true, ease = M.ease.move })
			end
		end,
	}
end

local function userRow(id: number): any
	return ui.row {
		justify = "end",
		pl = 36,
		ui.column {
			bg = C.raised,
			rounded = T.radius.lg,
			px = 12,
			py = 8,
			shrink = 1,
			selectable = true,
			ui.text {
				function()
					local m = H.message(id)
					return if m then m.text else ""
				end,
				wrap = true,
				color = C.text,
				line_height = 1.45,
			},
		},
	}
end

local function assistantRow(id: number): any
	local streaming = ui.computed(function()
		local m = H.message(id)
		return m ~= nil and m.streaming == true
	end)
	return ui.column {
		gap = 4,
		ui.markdown_view {
			function()
				local m = H.message(id)
				return if m then m.text else ""
			end,
			gap = 10,
			text_size = T.type.body.size,
			line_height = 1.55,
			color = C.text,
			breaks = false,
		},
		ui.show(streaming, caret),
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
			h = 28,
			px = 8,
			mx = -8,
			gap = 8,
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
			ui.div { color = C.text_muted, Icons.icon(toolIcon(if msg() then (msg() :: Message).tool else nil), 14) },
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
					line_height = 1.5,
					color = C.text_secondary,
				},
			}
		end),
	}
end

local function errorRow(id: number): any
	return ui.row {
		gap = 10,
		px = 12,
		py = 10,
		items = "start",
		rounded = T.radius.lg,
		bg = C.danger_wash,
		border = 1,
		border_color = C.danger_line,
		color = C.danger,
		role = "alert",
		ui.div { mt = 1, Icons.icon("warning", 15) },
		ui.text {
			function()
				local m = H.message(id)
				return if m then m.text else ""
			end,
			grow = 1,
			wrap = true,
			line_height = 1.45,
			selectable = true,
		},
	}
end

local function row(id: number): any
	local m = H.message(id)
	local role = if m then m.role else "assistant"
	if role == "user" then
		return userRow(id)
	elseif role == "tool" then
		return toolRow(id)
	elseif role == "error" then
		return errorRow(id)
	end
	return assistantRow(id)
end

-- Nothing said yet: the orb, the agent's name and what it can do.
local function empty(): any
	return ui.column {
		grow = 1,
		items = "center",
		justify = "center",
		gap = 14,
		px = 32,
		pb = 40,
		Orb { status = H.status, size = 44 },
		ui.column {
			items = "center",
			gap = 6,
			ui.text {
				function()
					local chat = H.chat:get()
					local a = H.agent(if chat then chat.agent else nil)
					return "Ask " .. (if a then a.name else "an agent")
				end,
				text_size = T.type.title.size,
				weight = T.type.title.weight,
			},
			ui.text {
				"It can read and edit files in the project folder, run commands, and use your tabs. Anything risky asks you first.",
				wrap = true,
				align = "center",
				color = C.text_muted,
				line_height = 1.5,
				max_w = 280,
			},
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
				ui.each(H.messageIds, row, {
					key = function(id: number)
						return id
					end,
					gap = 14,
					px = 16,
					pt = 8,
					pb = 16,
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
		mode = "wait",
		enter = { opacity = { 0, 1 }, duration = M.base, ease = M.ease.out },
		exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
	})
end

return Messages
