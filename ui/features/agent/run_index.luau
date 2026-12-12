--!strict
-- A snapshot of the transcript. Build once per messages list rather than looking for the last
-- tool and scanning forward again for every row. Nothing in this index changes the conversation.
type Turn = { answer: boolean, failed: boolean }
type Run = { ids: { number }, steps: number, turn: Turn }
export type Index = {
	rows: { any },
	runs: { [number]: Run },
	byId: { [number]: any },
	current: number?, -- last tool group in the latest turn; nil while a new prompt is still thinking
	start: number?, -- latest agents_start, and the group which should open on a jump from the tray
	owner: number?,
}

return function(list: { any }): Index
	local out: Index = { rows = {}, runs = {}, byId = {} }
	if #list > 0 then
		table.insert(out.rows, "day")
	end
	-- Only narration leading to a tool belongs inside its disclosure. Never hide a streaming
	-- message, a rich result, a prompt (including a steer), an error, or the final reply.
	local inside: { [number]: boolean } = {}
	local toolAhead = false
	for i = #list, 1, -1 do
		local m = list[i]
		toolAhead = m.role == "tool" or (toolAhead and m.role == "assistant"
			and not m.streaming and (not m.blocks or #m.blocks == 0))
		inside[i] = toolAhead
	end
	local turn: Turn = { answer = false, failed = false }
	local group: Run? = nil
	for i, m in list do
		out.byId[m.id] = m
		if inside[i] then
			if not group then
				group = { ids = {}, steps = 0, turn = turn }
				out.runs[m.id] = group
				out.current = m.id
				table.insert(out.rows, "r" .. m.id)
			end
			table.insert(group.ids, m.id)
			if m.role == "tool" then
				group.steps += 1
				turn.answer = false
				if string.match(m.tool or "", "agents_start$") then
					out.start, out.owner = m.id, out.current
				end
			end
		else
			group = nil
			table.insert(out.rows, m.id)
			if m.role == "user" and not m.steer then
				turn = { answer = false, failed = false }
				out.current = nil
			elseif m.role == "error" then
				turn.failed = true
			elseif m.role == "assistant" then
				turn.answer = not m.streaming and ((m.blocks and #m.blocks > 0) or string.find(m.text or "", "%S") ~= nil)
			end
		end
	end
	return out
end
