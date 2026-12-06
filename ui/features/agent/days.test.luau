local days = require("./days")

-- A local time (`os.time` reads a date table as UTC).
local function at(day: number, hour: number, min: number): number
	local t = os.time({ year = 2026, month = 12, day = day, hour = hour, min = min, sec = 0 })
	return t - (os.time(os.date("*t", t) :: any) - t)
end

test("chats fall on today, yesterday or earlier, archived ones apart", function()
	local now = at(6, 15, 0)
	local morning = at(6, 0, 5)
	local lateYesterday = at(5, 23, 50)
	local earlyYesterday = at(5, 0, 1)
	local before = at(4, 23, 59)
	local groups, archived = days({
		{ id = 1, updated = morning },
		{ id = 2, updated = lateYesterday },
		{ id = 3, updated = earlyYesterday },
		{ id = 4, updated = before },
		{ id = 5, updated = now, archived = true },
	}, now)
	expect(#groups).to_be(3)
	expect(groups[1].label).to_be("Today")
	expect(groups[1].chats[1].id).to_be(1)
	expect(groups[2].label).to_be("Yesterday")
	expect(#groups[2].chats).to_be(2)
	expect(groups[3].label).to_be("Earlier")
	expect(groups[3].chats[1].id).to_be(4)
	expect(#archived).to_be(1)
	expect(archived[1].id).to_be(5)
end)

test("empty days are left out", function()
	local now = at(6, 9, 0)
	local groups = days({ { id = 1, updated = now - 10 * 86400 } }, now)
	expect(#groups).to_be(1)
	expect(groups[1].label).to_be("Earlier")
end)
