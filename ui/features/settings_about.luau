--!strict
-- Settings › About Kite: the version.
local K = require("./settings_kit")

local P = {}

function P.page(): any
	return K.page("About Kite", "The version you're running.")
end

return P
