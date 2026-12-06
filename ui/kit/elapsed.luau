--!strict
-- "42s", "2m 43s", "1h 5m": how long something has run, from milliseconds.
return function(ms: number): string
	local s = math.max(0, math.floor(ms / 1000))
	if s < 60 then
		return s .. "s"
	end
	local m = math.floor(s / 60)
	if m < 60 then
		return m .. "m " .. s % 60 .. "s"
	end
	return math.floor(m / 60) .. "h " .. m % 60 .. "m"
end
