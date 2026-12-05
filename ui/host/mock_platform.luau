--!strict
-- The mock host's site permissions, import everything, and Settings › Assistant / Capabilities (contract: "Site
-- permissions", "Import everything", "Assistant and capabilities"). Called by mock.luau with its `mock` table.
return function(H: any, mock: { [string]: any })
	-- ── Site permissions ────────────────────────────────────────────────────────────────────────────────────────
	H.site_permissions:set({
		{ site = "meet.google.com", kind = "camera", allow = true },
		{ site = "meet.google.com", kind = "microphone", allow = true },
		{ site = "news.ycombinator.com", kind = "notifications", allow = false },
	})
	mock.answer_permission = function(arg: { id: number, allow: boolean, remember: boolean? })
		local asked = nil
		for _, q in H.permission_prompt:peek() do
			if q.id == arg.id then
				asked = q
			end
		end
		H.permission_prompt:set({})
		if asked and arg.remember ~= false then
			H.site_permissions:update(function(list)
				for _, kind in asked.kinds do
					table.insert(list, { site = asked.site, kind = kind, allow = arg.allow })
				end
			end)
		end
	end
	mock.reset_site_permission = function(arg: { site: string, kind: string? })
		H.site_permissions:update(function(list)
			for i = #list, 1, -1 do
				if list[i].site == arg.site and (arg.kind == nil or list[i].kind == arg.kind) then
					table.remove(list, i)
				end
			end
		end)
	end

	-- ── Import everything ───────────────────────────────────────────────────────────────────────────────────────
	local function done(from: string, name: string): any
		return {
			from = from, name = name, running = false, step = "",
			counts = { bookmarks = 42, history = 9250, passwords = 3, cookies = 2113, extensions = 4 },
			errors = {},
			extensions = { { id = "a", name = "1Password" }, { id = "b", name = "uBlock Origin Lite" },
				{ id = "c", name = "Grammarly" }, { id = "d", name = "Raindrop.io" } },
		}
	end
	mock.import_all = function(arg: { from: string, profile: string? })
		local name = arg.from
		for _, b in H.browsers:peek() do
			if b.id == arg.from then
				name = b.name
			end
		end
		local steps = { "bookmarks", "history", "extensions", "passwords", "cookies" }
		for i, step in steps do
			ui.after((i - 1) * 500, function()
				H.import:set({ from = arg.from, name = name, running = true, step = step, counts = {}, errors = {}, extensions = {} })
			end)
		end
		ui.after(#steps * 500, function()
			H.import:set(done(arg.from, name))
			H.notice:set({ id = 9000 + os.time(), text = "Imported from " .. name .. ": 42 bookmarks, 9,250 history entries, 3 passwords, 2,113 sign-in cookies, 4 extensions found", kind = "success" })
		end)
	end
	-- Gallery: Settings › Import after Arc came over (its Keychain refused for one entry).
	function mock.import_done()
		local d = done("arc", "Arc")
		d.counts.cookies = nil
		d.errors.cookies = "macOS didn't give Kite the Keychain password (Arc Safe Storage). Import again and choose Allow."
		H.import:set(d)
	end

	-- ── Assistant and capabilities ──────────────────────────────────────────────────────────────────────────────
	H.assistant:set({
		name = "Kite", language = "system", system_language = "Indonesian", tone = "balanced",
		instructions = "Prices in rupiah. I live in Jakarta.", default_agent = "", default_folder = "",
		languages = {
			{ code = "id", name = "Indonesian" }, { code = "en", name = "English" }, { code = "ms", name = "Malay" },
			{ code = "jv", name = "Javanese" }, { code = "ja", name = "Japanese" }, { code = "zh", name = "Chinese" },
		},
	})
	mock.set_assistant = function(arg: { [string]: any })
		H.assistant:patch(arg)
	end
	mock.pick_assistant_folder = function()
		mock.set_assistant({ default_folder = "/Users/maya/Projects/trips" })
	end
	mock.set_capability = function(arg: { name: string, on: boolean })
		H.capabilities:set_key(arg.name, arg.on)
	end

	-- Gallery: "permission" (the active page asks for the camera and microphone).
	local browserBefore = mock.browser
	function mock.browser(name: string)
		browserBefore(name)
		H.permission_prompt:set({})
		if name == "permission" then
			for _, t in H.tabs:peek() do
				if t.active then
					H.permission_prompt:set({ { id = 1, tab = t.id, site = "meet.google.com", kinds = { "camera", "microphone" } } })
				end
			end
		end
	end
end
