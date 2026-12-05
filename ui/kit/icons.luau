--!strict
-- Line icons (24-unit grid, 2-unit stroke), drawn in the text color they inherit.
local T = require("./tokens")

local function svg(body: string): string
	return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" '
		.. 'stroke-linecap="round" stroke-linejoin="round">'
		.. body
		.. "</svg>"
end

local PATHS = {
	back = svg('<path d="M15 18l-6-6 6-6"/>'),
	forward = svg('<path d="M9 18l6-6-6-6"/>'),
	reload = svg('<path d="M20 12a8 8 0 1 1-2.34-5.66L20 8.5"/><path d="M20 3.5v5h-5"/>'),
	stop = svg('<path d="M17 7L7 17M7 7l10 10"/>'),
	close = svg('<path d="M16 8l-8 8M8 8l8 8"/>'),
	plus = svg('<path d="M12 5v14M5 12h14"/>'),
	globe = svg('<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18"/>'),
	search = svg('<circle cx="11" cy="11" r="7"/><path d="M20 20l-4-4"/>'),
}

local M = {}

-- An icon node: `name` from PATHS, `size` in points (16 by default).
function M.icon(name: string, size: number?): any
	local s = size or T.size.icon
	return ui.svg { code = PATHS[name], w = s, h = s, tint = "currentColor", shrink = 0 }
end

return M
