--!strict
-- Settings › Performance: memory and sleeping tabs.
local K = require("./settings_kit")

local P = {}

function P.page(): any
	return K.page("Performance", "How Kite keeps memory and battery in check.")
end

return P
