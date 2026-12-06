--!strict
-- Settings › Spaces: its spaces and their profiles.
local K = require("./settings_kit")

local P = {}

function P.page(): any
	return K.page("Spaces", "Your spaces, and what each one opens with.")
end

return P
