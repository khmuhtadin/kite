--!strict
-- Agent tabs as one row per chat: `rows` (tab ids and other row keys, in sidebar order) with each agent group's tabs
-- replaced by "a<group>" where its first tab was, followed by its tabs (the chat's own first, then its subagents')
-- while `open[tostring(group)]`, else only its active tab. `tab(id)` gives a tab's { agent_group, agent_chat,
-- folder, pinned, active }; tabs in a folder or pinned stay where they are.
local function group(t: any): number?
	return if t and t.agent_group and t.folder == nil and not t.pinned then t.agent_group else nil
end

return function(rows: { any }, tab: (id: number) -> any, open: { [string]: boolean }): { any }
	local members: { [number]: { number } } = {}
	for _, key in rows do
		local g = if type(key) == "number" then group(tab(key)) else nil
		if g then
			members[g] = members[g] or {}
			table.insert(members[g], key)
		end
	end
	local list = {}
	local placed = {}
	for _, key in rows do
		local g = if type(key) == "number" then group(tab(key)) else nil
		if not g then
			table.insert(list, key)
		elseif not placed[g] then
			placed[g] = true
			table.insert(list, "a" .. g)
			for _, own in { true, false } do
				for _, id in members[g] do
					local t = tab(id)
					if (t.agent_chat == g) == own and (open[tostring(g)] or t.active) then
						table.insert(list, id)
					end
				end
			end
		end
	end
	return list
end
