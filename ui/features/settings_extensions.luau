--!strict
-- Settings › Extensions: the profiles' extensions.
local K = require("./settings_kit")

local P = {}

function P.page(): any
	return K.page("Extensions", "Extensions installed in each profile.")
end

return P
