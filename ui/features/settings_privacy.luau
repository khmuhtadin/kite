--!strict
-- Settings › Privacy: the ad blocker, site permissions and data.
local K = require("./settings_kit")

local P = {}

function P.page(): any
	return K.page("Privacy", "Blocking, site permissions and your data.")
end

return P
