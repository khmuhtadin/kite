--!strict
-- Settings › Developer: the kite CLI and agent access.
local K = require("./settings_kit")

local P = {}

function P.page(): any
	return K.page("Developer", "The kite command and the tools agents reach Kite with.")
end

return P
