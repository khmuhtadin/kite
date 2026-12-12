--!strict
-- A ref can be mounted well after a route is selected. A newer field request
-- supersedes pending autofocus, even if it targets the field already in focus.
local Focus = {}
local generation = 0

function Focus.claim()
	generation += 1
end

function Focus.guard(callback: () -> ()): () -> ()
	local requested = generation
	return function()
		if generation == requested then
			callback()
		end
	end
end

return Focus
