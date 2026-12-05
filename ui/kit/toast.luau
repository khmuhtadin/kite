--!strict
-- Toasts: short messages stacked at the window's bottom right, sliding up over 200 ms and leaving over 100 ms. They
-- take no focus; each goes after 3.2 s (an error stays until dismissed).
--   Toast.show("Copied", { kind = "success" })
--   Toast.host()   -- once, at the root
local T = require("./tokens")
local Icons = require("./icons")
local B = require("./button")

local C, M = T.color, T.motion
local Toast = {}

type Item = { id: number, text: string, kind: string }
local items = ui.state("kite_toasts", {} :: { Item })
local nextId = 0

function Toast.dismiss(id: number)
	items:update(function(list)
		for i, t in list do
			if t.id == id then
				table.remove(list, i)
				return
			end
		end
	end)
end

function Toast.show(text: string, opts: { kind: string? }?)
	nextId += 1
	local id = nextId
	local kind = if opts and opts.kind then opts.kind else "info"
	items:update(function(list)
		table.insert(list, { id = id, text = text, kind = kind })
		while #list > 4 do
			table.remove(list, 1)
		end
	end)
	if kind ~= "error" then
		ui.after(3200, function()
			Toast.dismiss(id)
		end)
	end
end

local ICONS = { success = "check", error = "warning", info = "sparkle" }
local TINTS = { success = C.done, error = C.danger, info = C.accent }

local function card(t: Item): any
	return ui.row {
		h = 46,
		pl = 6,
		pr = 6,
		gap = 11,
		items = "center",
		rounded = T.radius.lg,
		bg = C.elevated,
		border = 1,
		border_color = C.line,
		shadow = T.shadow.overlay,
		color = C.text,
		text_size = T.type.body.size,
		role = "status",
		-- A tinted chip with the kind's icon, then the message.
		ui.div {
			w = 32,
			h = 32,
			rounded = T.radius.sm,
			items = "center",
			justify = "center",
			bg = C.raised,
			color = TINTS[t.kind] or C.accent,
			Icons.icon(ICONS[t.kind] or "sparkle", 16),
		},
		ui.text { t.text, grow = 1, max_w = 420, truncate = true },
		B.icon { icon = "close", tooltip = "Dismiss", on_click = function()
			Toast.dismiss(t.id)
		end },
	}
end

function Toast.host(): any
	return ui.layer {
		placement = { x = "end", y = "end", inset = { 0, 16, 16, 0 } },
		ui.each(items, card, {
			key = function(t: Item)
				return t.id
			end,
			gap = 8,
			items = "end",
			animate = { spring = T.spring() },
			enter = { opacity = { 0, 1 }, y = { 12, 0 }, duration = M.medium, ease = M.ease.enter },
			exit = { opacity = { 1, 0 }, scale = { 1, 0.96 }, duration = M.exit, ease = M.ease.exit },
		}),
	}
end

return Toast
