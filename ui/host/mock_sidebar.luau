--!strict
-- The mock host's sidebar (contract "Sidebar"): width, unread badges, bookmarks, the space's profile, extensions and
-- site info, and the gallery's scenarios. Called by mock.luau with its `mock` table.
return function(H: any, mock: { [string]: any })
	local TOP = "Bookmarks Bar"
	H.bookmarks:set({
		{ id = 1, url = "https://9router.dev/", title = "9Router · AI infrastructure", folder = TOP },
		{ id = 2, url = "https://paywuz.com/", title = "Paywuz — Layanan link pembayaran", folder = TOP },
		{ id = 3, url = "https://jev.dev/", title = "JEV", folder = TOP },
		{ id = 4, url = "https://docs.rs/", title = "Docs.rs", folder = TOP .. "/Dev" },
		{ id = 5, url = "https://github.com/rust-lang/rust", title = "rust-lang/rust", folder = TOP .. "/Dev" },
		{ id = 6, url = "https://www.flytap.com/", title = "TAP Air Portugal", folder = TOP .. "/Lisbon trip" },
	})
	H.extensions:set({
		{ id = "nngceckbapebfimnlniiiahkandclblb", name = "Bitwarden", version = "2025.11.1", popup = "chrome-extension://nngceckbapebfimnlniiiahkandclblb/popup/index.html", enabled = true, profiles = { default = true }, loaded = true },
		{ id = "bhlhnicpbhignbdhedgjhgdocnmhomnp", name = "ColorZilla", version = "4.2", popup = "chrome-extension://bhlhnicpbhignbdhedgjhgdocnmhomnp/html/popup.html", options = "chrome-extension://bhlhnicpbhignbdhedgjhgdocnmhomnp/html/options.html", enabled = true, profiles = { default = true, work = true }, loaded = true },
		{ id = "dgggcpmnponfpgnifbdohajbdkbgjlhd", name = "Meet Auto Mute", version = "2.44.2", enabled = true, profiles = { default = true }, loaded = true },
		{ id = "iledlaeogohbilgbfhmbgkgmpplbfboh", name = "Jupiter Wallet", version = "1.0.3", enabled = false, profiles = { default = false }, loaded = true },
		{ id = "nkbihfbeogaeaoehlefnkodbefgpgknn", name = "MetaMask", version = "12.0.0", enabled = false, profiles = { work = true }, loaded = false },
	})
	H.extensions_restart:set(1)
	H.tabs:update(function(tabs)
		for _, t in tabs :: { any } do
			if t.title == "Gmail" then
				t.title, t.badge = "Inbox (12) - maya@kite.dev - Gmail", "12"
			elseif t.title == "Linear" then
				t.badge = "3"
			end
		end
	end)

	local function site(url: string): string
		return string.match(url, "^%a+://([^/?#]+)") or ""
	end
	local function siteInfo()
		local t: any = nil
		for _, tab in H.tabs:peek() do
			if tab.active then
				t = tab
			end
		end
		local url = if t then t.url else ""
		H.site_info:set({
			tab = if t then t.id else 0,
			url = url,
			host = site(url),
			security = if string.match(url, "^https://") then "secure" elseif string.match(url, "^http://") then "insecure" else "local",
			devtools = false,
		})
	end

	mock.set_sidebar_width = function(w: number?)
		H.sidebar_width:set(math.clamp(math.floor((w or 264) + 0.5), 240, 480))
	end
	mock.toggle_bookmark = function()
		local active: any = nil
		for _, t in H.tabs:peek() do
			if t.active then
				active = t
			end
		end
		if not active then
			return
		end
		local found = false
		H.bookmarks:update(function(list)
			for i = #list, 1, -1 do
				if list[i].url == active.url then
					table.remove(list, i)
					found = true
				end
			end
			if not found then
				table.insert(list, { id = os.time(), url = active.url, title = active.title, folder = TOP })
			end
		end)
	end
	mock.add_bookmark = function(a: any)
		H.bookmarks:update(function(list)
			table.insert(list, { id = os.time() + #list, url = a.url, title = a.title or a.url, folder = a.folder or TOP })
		end)
	end
	mock.remove_bookmark = function(id: number)
		H.bookmarks:update(function(list)
			for i, b in list do
				if b.id == id then
					table.remove(list, i)
					return
				end
			end
		end)
	end
	mock.move_bookmark = function(a: any)
		H.bookmarks:update(function(list)
			local moved
			for i, b in list do
				if b.id == a.id then
					moved = table.remove(list, i)
					break
				end
			end
			if not moved then
				return
			end
			moved.folder = a.folder
			-- Before the index-th bookmark of the folder, else after its last.
			local seen, at = 0, #list + 1
			for i, b in list do
				if b.folder == a.folder then
					if a.index and seen == a.index then
						at = i
						break
					end
					seen += 1
					at = i + 1
				end
			end
			table.insert(list, at, moved)
		end)
	end
	mock.rename_bookmark_folder = function(a: any)
		local parent = string.match(a.from, "^(.*)/[^/]*$")
		local to = if parent then parent .. "/" .. a.to else a.to
		H.bookmarks:update(function(list)
			for _, b in list do
				if b.folder == a.from or string.sub(b.folder, 1, #a.from + 1) == a.from .. "/" then
					b.folder = to .. string.sub(b.folder, #a.from + 1)
				end
			end
		end)
	end
	mock.set_space_profile = function(id: string)
		H.space_profiles:set_key(tostring(H.space:peek()), if id == "default" then nil else id)
	end
	mock.site_info = siteInfo
	for _, name in { "open_devtools", "share_page", "screenshot_page", "reader_mode", "extensions_reveal", "open_palette" } do
		mock[name] = mock[name] or function() end
	end
	mock.extension_open = function(id: string)
		for _, e in H.extensions:peek() do
			if e.id == id and e.popup then
				mock.open_peek(e.popup)
			end
		end
	end
	local function activeProfile(): string
		for _, t in H.tabs:peek() do
			if t.active then
				return t.profile or "default"
			end
		end
		return "default"
	end
	mock.extension_toggle = function(id: string)
		local p = activeProfile()
		H.extensions:update(function(list)
			for _, e in list do
				if e.id == id and e.profiles[p] ~= nil then
					e.profiles[p] = not e.profiles[p]
					e.enabled = e.profiles.default == true
				end
			end
		end)
	end
	mock.extension_remove = function(id: string)
		H.extensions:update(function(list)
			for i, e in list do
				if e.id == id then
					e.profiles[activeProfile()] = nil
					if next(e.profiles) == nil then
						table.remove(list, i)
					end
					return
				end
			end
		end)
	end
	mock.extensions_import = function(_a: any)
		H.notice:set({ id = os.time(), text = "Imported 3 extensions from Arc. Restart Kite to load them", kind = "success" })
	end

	-- Gallery: "resize" (a wide sidebar), others at the default width.
	local browserBefore = mock.browser
	function mock.browser(name: string)
		browserBefore(name)
		H.sidebar_width:set(if name == "resize" then 360 else 264)
		siteInfo()
	end
end
