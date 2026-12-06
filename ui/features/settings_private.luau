--!strict
-- Settings › Private browsing: private tabs.
local K = require("./settings_kit")

local P = {}

function P.page(): any
	return K.page("Private browsing", "Private tabs keep nothing once closed.")
end

return P
