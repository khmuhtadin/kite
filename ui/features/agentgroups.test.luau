local groups = require("./agentgroups")

local TABS = {
	[1] = { active = false },
	[2] = { agent_group = 6, agent_chat = 10 }, -- a subagent's
	[3] = { agent_group = 6, agent_chat = 6 },
	[4] = { active = true },
	[5] = { agent_group = 6, agent_chat = 6, active = true },
	[6] = { agent_group = 6, agent_chat = 6, folder = 11 }, -- moved into a folder: left there
	[7] = { agent_group = 9, agent_chat = 9 },
}
local function tab(id: number): any
	return TABS[id]
end

test("an agent's tabs fold into one row where its first tab was", function()
	local list = groups({ "f11", 6, 1, 2, 3, 4, 5, 7 }, tab, {})
	expect(table.concat(list :: any, " ")).to_be("f11 6 1 a6 5 4 a9")
end)

test("an open group lists the chat's tabs, then its subagents'", function()
	local list = groups({ 1, 2, 3, 4, 5, 7 }, tab, { ["6"] = true })
	expect(table.concat(list :: any, " ")).to_be("1 a6 3 5 2 4 a9")
end)
