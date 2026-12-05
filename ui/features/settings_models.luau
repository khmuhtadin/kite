--!strict
-- Settings › Models: a placeholder until fx/panel's loadouts page (same file, `Models.page()`) lands.
local K = require("./settings_kit")

local Models = {}

function Models.page(): any
	return K.page(
		"Models",
		"Loadouts: an agent, a model and a reasoning effort under one name, picked from the composer.",
		K.emptyNote("Coming with loadouts", "Pick a model per chat from the composer's model pill meanwhile.")
	)
end

return Models
