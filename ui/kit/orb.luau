--!strict
-- The agent's status mark: one sharp square in the status colour (8 points in a 12 point box, 14 in a 20 point one).
--   working (magenta, pulsing), waiting and question (magenta, still: the agent needs you), done (green), error
--   (red), idle (faint white).
--   Orb { status = "working", size = 16 }   -- status may be a state or a function; a change crossfades
local T = require("./tokens")

local C, M = T.color, T.motion

local function colour(status: string): string
	if status == "working" then
		return C.accent
	elseif status == "waiting" or status == "question" then
		return C.accent
	elseif status == "done" then
		return C.done
	elseif status == "error" then
		return C.error
	end
	return C.idle
end

local function mark(status: string, size: number): any
	local side = math.floor(size * 0.7 + 0.5)
	local inset = (size - side) / 2
	local ref = ui.ref()
	return ui.div {
		absolute = true,
		left = 0,
		top = 0,
		w = size,
		h = size,
		ui.div {
			ref = ref,
			absolute = true,
			left = inset,
			top = inset,
			w = side,
			h = side,
			bg = colour(status),
			-- Working: the square dims and comes back. Opacity only; it stops when the status changes and this
			-- mark goes.
			on_mount = if status == "working" and not M.reduced then function()
				anime.animate(ref, { opacity = { 1, 0.3 }, duration = 600, loop = true, alternate = true, ease = M.ease.move })
			end else nil,
		},
	}
end

return function(props: { status: any, size: number? }): any
	local size = props.size or 16
	local status = props.status
	local value = if type(status) == "string" then function()
		return status
	end else status
	return ui.div {
		w = size,
		h = size,
		shrink = 0,
		relative = true,
		role = "img",
		label = function()
			local v = if type(value) == "function" then value() else value:get()
			return "Agent " .. tostring(v)
		end,
		ui.presence(value, function(s: string)
			return mark(s, size)
		end, {
			w = size,
			h = size,
			enter = { opacity = { 0, 1 }, duration = M.medium, ease = M.ease.enter },
			exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
		}),
	}
end
