--!strict
-- Chats by day, as the full-screen chat list shows them: Today, Yesterday, Earlier (newest first, as given), and the
-- archived ones apart. `now` is unix seconds; days are local calendar days.
-- The local midnight before `t` (`os.time` reads a date table as UTC: take the zone's offset back out).
local function midnight(t: number): number
	local d = os.date("*t", t) :: any
	local offset = os.time(d) - t
	return os.time({ year = d.year, month = d.month, day = d.day, hour = 0, min = 0, sec = 0 }) - offset
end

return function(chats: { any }, now: number): ({ { label: string, chats: { any } } }, { any })
	local today = midnight(now)
	local yesterday = midnight(today - 3600)
	local groups = { { label = "Today", chats = {} }, { label = "Yesterday", chats = {} }, { label = "Earlier", chats = {} } }
	local archived = {}
	for _, c in chats do
		if c.archived then
			table.insert(archived, c)
		else
			local i = if c.updated >= today then 1 elseif c.updated >= yesterday then 2 else 3
			table.insert(groups[i].chats, c)
		end
	end
	local out = {}
	for _, g in groups do
		if #g.chats > 0 then
			table.insert(out, g)
		end
	end
	return out, archived
end
