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
		H.sidebar_width:set(math.clamp(math.floor((w or 210) + 0.5), 160, 480))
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
		local source = if a.tab ~= nil then H.tab(a.tab) else a
		if not source then return end
		H.bookmarks:update(function(list)
			table.insert(list, { id = os.time() + #list, url = source.url, title = source.title or source.url, folder = a.folder or TOP })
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
	mock.set_space_profile = function(a: any)
		local id = if type(a) == "table" then a.profile else a
		local space = if type(a) == "table" then a.space else H.space:peek()
		H.space_profiles:set_key(tostring(space), if id == "default" then nil else id)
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
	mock.extension_toggle = function(a: any)
		local id = if type(a) == "table" then a.id else a
		local p = if type(a) == "table" and a.profile then a.profile else activeProfile()
		H.extensions:update(function(list)
			for _, e in list do
				if e.id == id and e.profiles[p] ~= nil then
					e.profiles[p] = not e.profiles[p]
					e.enabled = e.profiles.default == true
				end
			end
		end)
	end
	mock.extension_remove = function(a: any)
		local id = if type(a) == "table" then a.id else a
		local p = if type(a) == "table" and a.profile then a.profile else activeProfile()
		H.extensions:update(function(list)
			for i, e in list do
				if e.id == id then
					e.profiles[p] = nil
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

	mock.set_bookmarks_height = function(h: number?)
		H.bookmarks_height:set(if h and h > 0 then math.clamp(math.floor(h + 0.5), 48, 2000) else 0)
	end

	-- An agent that researched e-commerce statistics (chat 6, its subagent 10): its tabs, ids from 900, the first
	-- ones done and asleep.
	local AGENT_TABS = {
		{ "Statistik E-Commerce 2024 · BPS", "https://www.bps.go.id/id/publication/2024/statistik-e-commerce", 6 },
		{ "site:bps.go.id e-commerce - Google Search", "https://www.google.com/search?q=site%3Abps.go.id+e-commerce", 6 },
		{ "khaisa.studio", "https://khaisa.studio/", 6 },
		{ "E-Commerce di Indonesia · Kemendag", "https://www.kemendag.go.id/e-commerce", 6 },
		{ "\"Statistik E-Commerce\" - Google Search", "https://www.google.com/search?q=statistik+e-commerce", 6 },
		{ "Data Ekonomi Digital · Katadata", "https://databoks.katadata.co.id/", 10 },
		{ "Laporan e-Conomy SEA 2024", "https://economysea.withgoogle.com/report/", 10 },
		{ "Statistik Indonesia 2024 · BPS", "https://www.bps.go.id/id/publication/2024/statistik-indonesia", 10 },
	}
	-- More of the space's own tabs, ids from 950 ("reorder": a list long enough to drag a tab down it).
	local LOOSE = {
		{ "apa itu feasibility - Google Search", "https://www.google.com/search?q=apa+itu+feasibility" },
		{ "sentiment analysis itu apa - Google Search", "https://www.google.com/search?q=sentiment+analysis" },
		{ "Instagram", "https://www.instagram.com/" },
		{ "Penjelasan Database", "https://chatgpt.com/c/penjelasan-database" },
	}
	local function looseTabs(on: boolean)
		H.tabs:update(function(tabs)
			for i = #tabs, 1, -1 do
				if tabs[i].id >= 950 then
					table.remove(tabs, i)
				end
			end
			if not on then
				return
			end
			for i, a in LOOSE do
				table.insert(tabs, {
					id = 950 + i, title = a[1], url = a[2], favicon = nil, loading = false, progress = 1, active = false,
					can_back = false, can_forward = false, sleeping = false, screenshot = nil, space = 1, pinned = false,
					folder = nil, visible = true, folded = false, used = os.time() - 600, preview = nil, profile = "default",
				} :: any)
			end
		end)
	end
	local function agentTabs(on: boolean)
		H.tabs:update(function(tabs)
			for i = #tabs, 1, -1 do
				if tabs[i].id >= 900 and tabs[i].id < 950 then
					table.remove(tabs, i)
				end
			end
			if not on then
				return
			end
			for i, a in AGENT_TABS do
				table.insert(tabs, {
					id = 900 + i, title = a[1], url = a[2], favicon = nil, loading = i == 8, progress = 1, active = false,
					can_back = false, can_forward = false, sleeping = i <= 3, screenshot = nil, space = 1, pinned = false,
					folder = nil, visible = true, folded = false, used = os.time() - 600, preview = nil, profile = "default",
					agent_chat = a[3], agent_done = i <= 5, agent_group = 6,
				} :: any)
			end
		end)
	end

	-- Gallery: "resize" (a wide sidebar), others at the default width; "agentgroup" an agent's tabs as one group row,
	-- "agentgroup-open" opened; "bookmarks-resize" the Bookmarks section's divider dragged to three rows.
	local browserBefore = mock.browser
	function mock.browser(name: string)
		browserBefore(name)
		H.sidebar_width:set(if name == "resize" then 360 else 210)
		H.bookmarks_height:set(if name == "bookmarks-resize" then 3 * 31 else 0)
		local agents = string.sub(name, 1, 10) == "agentgroup"
		agentTabs(agents)
		looseTabs(name == "reorder")
		if agents then
			-- The space's groups folded, so the agent's group shows without scrolling.
			for _, id in { 10, 11, 12 } do
				mock.edit_folder({ id = id, open = false })
			end
		end
		siteInfo()
	end
end
