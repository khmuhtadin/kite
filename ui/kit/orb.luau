--!strict
-- The agent's status orb: a dithered sphere, one look per state.
--   idle (unlit ember), working (a breathing kite-orange glow, live), waiting (gold: an approval is pending), question (blue),
--   done (green), error (red).
--   Orb { status = "working", size = 16 }   -- status may be a state or a function; a change crossfades
local T = require("./tokens")
local S = require("./shaders")

local C, M = T.color, T.motion

local function looks(): { [string]: { ground: string, ink: string, recipe: S.Recipe } }
	return {
	idle = { ground = C.orb_ground, ink = C.text_secondary, recipe = S.recipe.orb },
	working = { ground = C.orb_working, ink = C.accent_hover, recipe = S.recipe.working },
	waiting = { ground = C.orb_waiting, ink = C.waiting, recipe = S.recipe.orb_live },
	question = { ground = C.orb_question, ink = C.question, recipe = S.recipe.orb },
	done = { ground = C.orb_done, ink = C.done, recipe = S.recipe.orb },
	error = { ground = C.orb_error, ink = C.error, recipe = S.recipe.orb },
	}
end

local function sphere(status: string, size: number): any
	local all = looks()
	local look = all[status] or all.idle
	local recipe = table.clone(look.recipe)
	recipe.cell = if size > 20 then 1.5 else 1
	return ui.div(S.fill({
		absolute = true,
		left = 0,
		top = 0,
		w = size,
		h = size,
		rounded = size / 2,
		bg = look.ground,
	}, recipe, look.ink))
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
			return sphere(s, size)
		end, {
			w = size,
			h = size,
			enter = { opacity = { 0, 1 }, scale = { 0.85, 1 }, duration = M.medium, ease = M.ease.enter },
			exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
		}),
	}
end
