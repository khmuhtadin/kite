--!strict
-- The mock host's import wizard (contract "Import wizard"): browsers found on this Mac with their real app icons
-- (ui/assets/mock/browser-*.png, taken from the installed apps), an import that walks each profile kind by kind,
-- and the gallery's scenes. Called by mock.luau with its `mock` table.
return function(H: any, mock: { [string]: any })
	local function counts(b: number, h: number, pw: number, ck: number, ex: number, pin: number, sp: number, tabs: number): any
		return { bookmarks = b, history = h, passwords = pw, cookies = ck, extensions = ex, pinned = pin, spaces = sp, open_tabs = tabs }
	end
	local SOURCES = {
		{ browser = "dia", name = "Dia", icon = "assets/mock/browser-dia.png", profiles = {
			{ id = "Default", name = "Maya", email = "maya.kite@gmail.com", counts = counts(37, 8412, 2, 6431, 10, 5, 3, 14), needs = "keychain" },
			{ id = "Profile 1", name = "Work", email = "maya@kite.dev", counts = counts(112, 2240, 9, 1870, 4, 8, 2, 6), needs = "keychain" },
		} },
		{ browser = "aside", name = "Aside", icon = "assets/mock/browser-aside.png", profiles = {
			{ id = "Default", name = "Personal", email = "maya.kite@gmail.com", counts = counts(214, 12880, 41, 9120, 6, 12, 4, 22), needs = "keychain" },
		} },
		{ browser = "ask", name = "Ask", icon = "assets/mock/browser-ask.png", profiles = {
			{ id = "Default", name = "Default", counts = counts(18, 940, 0, 512, 2, 3, 1, 4), needs = "keychain" },
			{ id = "Research", name = "Research", counts = counts(64, 3105, 0, 803, 1, 0, 0, 9), needs = "keychain" },
		} },
		{ browser = "safari", name = "Safari", icon = "assets/mock/browser-safari.png", profiles = {
			{ id = "Default", name = "Safari", counts = counts(0, 0, 0, 0, 0, 0, 0, 0), needs = "full_disk_access" },
		} },
	}
	H.import_sources:set(SOURCES)
	H.import_progress:set({ running = false, results = {} })

	mock.scan_import_sources = function()
		H.import_sources:set(SOURCES)
	end

	local function source(browser: string, profile: string): (any, any)
		for _, s in SOURCES do
			if s.browser == browser then
				for _, p in s.profiles do
					if p.id == profile then
						return s, p
					end
				end
			end
		end
		return nil, nil
	end

	-- The Kite profile an item lands in: a new one (with the browser's icon) or the one it merges into.
	local function kiteProfile(item: any): string
		if item.target ~= "new" then
			return item.target
		end
		local s = source(item.browser, item.profile)
		local base = string.gsub(string.lower(item.name or item.profile), "[^%w]+", "-")
		local id, n = base, 2
		while H.profile(id) do
			id = base .. "-" .. n
			n += 1
		end
		H.profiles:update(function(list)
			table.insert(list, { id = id, name = item.name or item.profile, color = "orange", icon = s and s.icon, source = item.browser })
		end)
		return id
	end

	-- Contract kind → the source's count key.
	local COUNT = { bookmarks = "bookmarks", history = "history", passwords = "passwords", cookies = "cookies",
		extensions = "extensions", pins = "pinned", spaces = "spaces", open_tabs = "open_tabs" }
	local ORDER = { "bookmarks", "pins", "spaces", "open_tabs", "history", "extensions", "passwords", "cookies" }

	local run = 0
	mock.import_profiles = function(arg: { items: { any } })
		run += 1
		local mine = run
		H.import_progress:set({ running = true, current = nil, results = {} })
		local t = 0
		for _, item in arg.items do
			local _, p = source(item.browser, item.profile)
			local got = {}
			for _, kind in ORDER do
				local total = if p and item.kinds[kind] then p.counts[COUNT[kind]] else 0
				if total > 0 then
					for step = 1, 4 do
						t += 220
						ui.after(t, function()
							if run ~= mine then
								return
							end
							H.import_progress:update(function(g)
								g.current = { browser = item.browser, profile = item.profile, kind = kind, done = math.floor(total * step / 4), total = total }
							end)
						end)
					end
					got[kind] = total
				end
			end
			t += 200
			ui.after(t, function()
				if run ~= mine then
					return
				end
				local errors = {}
				if item.browser == "ask" and got.passwords == nil and item.kinds.passwords then
					errors = { "Ask keeps no saved passwords in this profile." }
				end
				local id = kiteProfile(item)
				H.import_progress:update(function(g)
					table.insert(g.results, { browser = item.browser, profile = item.profile, kite_profile = id, counts = got, errors = errors })
				end)
			end)
		end
		ui.after(t + 100, function()
			if run ~= mine then
				return
			end
			H.import_progress:update(function(g)
				g.running = false
				g.current = nil
			end)
		end)
	end

	mock.cancel_import = function()
		run += 1
		H.import_progress:update(function(g)
			g.running = false
			g.current = nil
		end)
	end

	-- Gallery scenes: "progress" (Dia's Maya done, Work halfway through its history, Aside waiting) and "done"
	-- (three profiles in, one without its sign-ins because the Keychain was refused).
	function mock.import_scene(name: string)
		run += 1
		if name == "progress" then
			H.import_progress:set({
				running = true,
				current = { browser = "dia", profile = "Profile 1", kind = "history", done = 1310, total = 2240 },
				results = { { browser = "dia", profile = "Default", kite_profile = "dia-maya", counts = { bookmarks = 37, pinned = 5, spaces = 3, history = 8412, extensions = 10, passwords = 2, cookies = 6431 }, errors = {} } },
			})
		elseif name == "done" then
			H.profiles:update(function(list)
				for _, p in { { "dia-maya", "Dia · Maya", "dia" }, { "dia-work", "Dia · Work", "dia" }, { "aside-personal", "Aside · Personal", "aside" } } do
					if not H.profile(p[1]) then
						table.insert(list, { id = p[1], name = p[2], color = "orange", icon = "assets/mock/browser-" .. p[3] .. ".png", source = p[3] })
					end
				end
			end)
			H.import_progress:set({
				running = false,
				results = {
					{ browser = "dia", profile = "Default", kite_profile = "dia-maya", counts = { bookmarks = 37, pinned = 5, spaces = 3, history = 8412, extensions = 10, passwords = 2, cookies = 6431 }, errors = {} },
					{ browser = "dia", profile = "Profile 1", kite_profile = "dia-work", counts = { bookmarks = 112, pinned = 8, spaces = 2, history = 2240, extensions = 4 },
						errors = { "Sign-ins and logins weren't imported: macOS didn't give Kite the Keychain password (Dia Safe Storage). Import this profile again and choose Always Allow." } },
					{ browser = "aside", profile = "Default", kite_profile = "aside-personal", counts = { bookmarks = 214, pinned = 12, spaces = 4, history = 12880, extensions = 6, passwords = 41, cookies = 9120 }, errors = {} },
				},
			})
		else
			H.import_progress:set({ running = false, results = {} })
		end
	end
end
