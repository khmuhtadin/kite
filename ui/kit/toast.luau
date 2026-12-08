--!strict
-- Toasts: short messages stacked at the window's bottom right, sliding up over 200 ms and leaving over 100 ms. They
-- take no focus; each goes after 3.2 s (an error stays until dismissed).
--   Toast.show("Copied", { kind = "success" })
--   Toast.host()   -- once, at the root
--   Toast.card({ id, text, kind })   one toast, drawn in place
local T = require("./tokens")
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

-- One toast (the gallery draws them in place).
function Toast.card(t: Item): any
	local failed = t.kind == "error"
	return ui.row {
		h = 46,
		pl = 16,
		pr = 10,
		gap = 12,
		items = "center",
		rounded = T.radius.lg,
		bg = C.elevated,
		border = 1,
		border_color = if failed then C.danger else C.line,
		shadow = T.shadow.raised,
		color = C.text,
		text_size = T.type.body.size,
		role = "status",
		-- A small sharp square in the kind's colour, then the message.
		ui.div {
			w = 8,
			h = 8,
			shrink = 0,
			bg = ({ success = C.done, error = C.danger } :: any)[t.kind] or C.text_faint,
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
		ui.each(items, Toast.card, {
			key = function(t: Item)
				return t.id
			end,
			gap = 8,
			items = "end",
			-- With reduce motion on, toasts only fade: no slide, no shrink, the others jump to their place.
			animate = if M.reduced then nil else { spring = T.spring() },
			enter = if M.reduced then { opacity = { 0, 1 }, duration = M.medium }
				else { opacity = { 0, 1 }, y = { 12, 0 }, duration = M.medium, ease = M.ease.enter },
			exit = if M.reduced then { opacity = { 1, 0 }, duration = M.exit }
				else { opacity = { 1, 0 }, scale = { 1, 0.96 }, duration = M.exit, ease = M.ease.exit },
		}),
	}
end

return Toast
