--!strict
-- Settings › Tabs: sleeping, tidying and archiving tabs.
local K = require("./settings_kit")

local P = {}

function P.page(): any
	return K.page("Tabs", "How tabs sleep, tidy and archive.")
end

return P
