--!strict
-- Read actual laid-out control frames, not just token values. The test runner uses the shell's
-- normal entry point with mock pages; it does not measure a native CEF surface or GPU frame times.
local function box(app: TestApp, target: string): (number, number, number, number)
	local x, y, w, h = string.match(app:tree(target), "(%-?%d+),(%-?%d+) (%d+)x(%d+)")
	return assert(tonumber(x)), assert(tonumber(y)), assert(tonumber(w)), assert(tonumber(h))
end

local address = 'role:textbox "Address and search"'
local calendar = 'role:button "Calendar"'
local page = 'role:text "NEWS.YCOMBINATOR.COM"'

test("Home and the address stay mounted on a reversed fold; reduced motion snaps to the saved width", function()
	local app = mount()
	app:resize(1000, 640)
	app:set_state("kite.panel", false)
	app:command("new_tab")
	app:frames(22)
	local field = 'role:textbox "Search or type a URL"'
	expect(app:tree(field)).to_contain("focused")
	local top = app:tree(address)
	local _, y, w = box(app, address)
	expect(y >= 0 and y < 12 and w > 600).to_be(true)
	local _, homeY = box(app, field)
	for _, width in { 160, 210, 480 } do
		app:set_state("kite.sidebar_width", width)
		app:frames(16)
		local start = box(app, calendar)
		app:command("toggle_sidebar")
		app:frames(5)
		local middle = box(app, calendar)
		expect(middle < start and middle > start - width).to_be(true)
		expect(app:tree(address)).to_be(top)
		app:command("toggle_sidebar")
		app:frames(14)
		expect(box(app, calendar)).to_be(start)
		expect(app:tree(address)).to_be(top)
		local _, afterY = box(app, field)
		expect(afterY).to_be(homeY)
	end
	expect(app:tree(field)).to_contain("focused")
	local prefs = table.clone(app:state("kite.appearance"))
	prefs.reduce_motion = true
	app:set_state("kite.appearance", prefs)
	app:frames(30)
	local x = box(app, calendar)
	local still = app:tree(address)
	app:command("toggle_sidebar")
	app:frames(1)
	expect(box(app, calendar)).to_be(x - 480)
	expect(app:tree(address)).to_be(still)
	app:command("toggle_sidebar")
	app:frames(1)
	expect(box(app, calendar)).to_be(x)
	expect(app:tree(address)).to_be(still)
	expect(app:error()).to_be_nil()
end)

test("the page moves only sideways while the top row stays fixed, even with the panel and edge peek", function()
	local app = mount()
	app:resize(1100, 640)
	app:frames(20)
	local top = app:tree(address)
	local _, _, width = box(app, address)
	expect(width > 600).to_be(true)
	local panel = 'role:slider "Panel width"'
	local right = app:tree(panel)
	local x, y, w = box(app, page)
	local last = x
	app:command("toggle_sidebar")
	for _ = 1, 14 do
		app:frames(1)
		local px, py, pw = box(app, page)
		expect(px <= last and py == y).to_be(true)
		expect(px + pw).to_be(x + w)
		expect(app:tree(address)).to_be(top)
		expect(app:tree(panel)).to_be(right)
		last = px
	end
	expect(last < x - 140).to_be(true)
	app:set_state("features/sidebar.luau::sidebar_peek", true)
	app:frames(14)
	expect(box(app, page)).to_be(last)
	expect(app:tree(address)).to_be(top)
	app:set_state("features/sidebar.luau::sidebar_peek", false)
	app:frames(14)
	app:command("toggle_sidebar")
	app:frames(14)
	expect(box(app, page)).to_be(x)
	expect(app:error()).to_be_nil()
end)

test("location shortcut, suggestion overlay and keyboard navigation work without revealing hidden tabs", function()
	local app = mount()
	app:resize(900, 560)
	app:command("toggle_sidebar")
	app:frames(16)
	local initial = app:tree(page)
	app:command("focus_omnibox")
	expect(app:tree(address)).to_contain("focused")
	expect(app:tree(address)).to_contain("https://news.ycombinator.com/")
	expect(app:state("features/sidebar.luau::sidebar_peek")).to_be(false)
	app:fill(address, "github")
	app:frames(14)
	expect(app:tree(page)).to_be(initial)
	local _, y = box(app, 'role:option "GitHub"')
	expect(y >= 44).to_be(true)
	app:click('role:button "Toggle sidebar"')
	app:frames(4)
	app:command("toggle_sidebar")
	app:frames(14)
	expect(app:tree(address)).to_contain("focused")
	expect(app:tree(address)).to_contain("github")
	expect(app:tree(page)).to_be(initial)
	app:key("ArrowDown")
	app:key("Enter")
	app:frames(10)
	expect(app:tree(address)).to_contain("github.com")
	expect(app:state("kite.sidebar")).to_be(false)
	expect(app:error()).to_be_nil()
end)

test("top bar keeps location controls at compact widths and accepts pointer suggestions", function()
	local app = mount()
	app:resize(640, 420)
	app:frames(18)
	local x, y, width = box(app, address)
	expect(width > 150 and y < 12).to_be(true)
	local controls = 'role:button "Site controls"'
	local cx, _, cw = box(app, controls)
	expect(cx > x + width and cx + cw <= 640).to_be(true)
	app:click(address)
	app:fill(address, "github")
	app:frames(12)
	app:click('role:option "GitHub"')
	app:frames(12)
	expect(app:tree(address)).to_contain("github.com")
	-- Equivalent logical width to the native minimum at 150% zoom.
	app:resize(426, 420)
	app:frames(14)
	local _, _, compact = box(app, address)
	expect(compact > 90).to_be(true)
	app:click('role:button "More"')
	app:frames(15)
	expect(app:tree('role:menu "More"')).to_contain("Reload")
	expect(app:error()).to_be_nil()
end)

test("three pins fit and tabs have room even with bookmarks and chats at the smallest window", function()
	local app = mount()
	app:resize(900, 560)
	for _, density in { "compact", "comfortable" } do
		local prefs = table.clone(app:state("kite.appearance"))
		prefs.density = density
		app:set_state("kite.appearance", prefs)
		app:frames(26)
		local _, cal = box(app, 'role:button "Calendar"')
		local _, linear = box(app, 'role:button "Linear"')
		expect(linear).to_be(cal)
		local _, daily, _, h = box(app, 'role:button "Daily"')
		local _, tab = box(app, 'role:button "Kite — a light AI browser"')
		expect(tab - daily > h).to_be(true)
		expect(tab + h < 560).to_be(true)
		expect(app:error()).to_be_nil()
	end
end)

test("Settings separates groups, keeps keyboard routes and removes empty groups while searching", function()
	local app = mount()
	app:command("settings")
	app:frames(22)
	local _, general, _, h = box(app, 'role:tab "General"')
	local _, keyboard = box(app, 'role:tab "Keyboard shortcuts"')
	local _, extensions = box(app, 'role:tab "Extensions"')
	local _, assistant = box(app, 'role:tab "Assistant"')
	expect(keyboard - general > h).to_be(true)
	expect(assistant - extensions > keyboard - general).to_be(true)
	app:click('role:tab "General"')
	app:key("ArrowDown")
	app:key("Enter")
	expect(app:state("features/settings.luau::settings_page")).to_be("shortcuts")
	app:fill('role:textbox "Search settings"', "computer")
	expect(app:tree('role:tablist >> "AGENT TOOLS"')).to_contain("hidden")
	app:key("Enter")
	expect(app:state("features/settings.luau::settings_page")).to_be("computer")
	app:frames(20)
	expect(app:error()).to_be_nil()
end)

test("locked private tabs discard even a focused draft; unlock reads the latest active URL", function()
	local app = mount()
	local tabs = table.clone(app:state("kite.tabs"))
	local index = 0
	for i, t in tabs do
		if t.active then index = i end
	end
	local active = table.clone(tabs[index])
	tabs[index] = active
	local function privacy(locked: boolean)
		app:set_state("kite.private", { tabs = { active.id }, locked = locked })
		app:frames(1)
	end
	privacy(false)
	app:command("toggle_sidebar")
	app:frames(16)
	app:command("focus_omnibox")
	app:fill(address, "github")
	app:frames(12)
	expect(app:has("role:listbox")).to_be(true)
	local _, y = box(app, page)
	privacy(true)
	expect(app:has(address)).to_be(false)
	expect(app:has('role:button "Site controls"')).to_be(false)
	expect(app:has("role:listbox")).to_be(false)
	expect(#app:state("kite.suggestions")).to_be(0)
	expect(app:state("features/sidebar.luau::omnibox_text")).to_be("")
	local _, lockedY = box(app, page)
	expect(lockedY).to_be(y)
	app:command("focus_omnibox")
	active.url = "https://fixture.test/new"
	app:set_state("kite.tabs", tabs)
	app:frames(15)
	expect(app:has(address)).to_be(false)
	expect(app:state("features/sidebar.luau::omnibox_text")).to_be("")
	privacy(false)
	expect(app:tree(address)).to_contain("fixture.test/new")
	expect(app:has("role:listbox")).to_be(false)
	app:set_state("kite.private", { tabs = { active.id + 1000 }, locked = true })
	app:command("focus_omnibox")
	expect(app:tree(address)).to_contain("https://fixture.test/new")
	expect(app:error()).to_be_nil()
end)

test("at 150 and 200 percent logical zoom, all six suggestions remain keyboard reachable", function()
	local app = mount()
	app:set_state("kite.panel", false)
	app:command("toggle_sidebar")
	app:resize(426, 280)
	app:frames(16)
	app:command("focus_omnibox")
	app:fill(address, "https")
	app:frames(14)
	for _ = 1, 6 do
		app:key("ArrowDown")
	end
	local last = 'role:option "Google Flights"'
	for _, height in { 280, 210 } do
		app:resize(if height == 280 then 426 else 320, height)
		app:frames(12)
		local _, y, _, h = box(app, "role:listbox")
		expect(y >= 44 and y + h <= height).to_be(true)
		local _, row, _, rh = box(app, last)
		expect(row >= y and row + rh <= y + h).to_be(true)
	end
	app:key("Enter")
	app:frames(8)
	expect(app:tree(address)).to_contain("google.com/travel/flights")
	expect(app:error()).to_be_nil()
end)

test("palette and Appearance share the fold; split dividers return after the last reversal", function()
	local app = mount()
	app:command("split_tabs")
	app:frames(18)
	local divider = '"Split divider"'
	expect(app:has(divider)).to_be(true)
	app:command("open_palette")
	app:frames(18)
	app:fill('role:textbox "Search"', "toggle sidebar")
	app:frames(8)
	app:key("Enter")
	app:frames(4)
	expect(app:state("kite.sidebar")).to_be(false)
	expect(app:has(divider)).to_be(false)
	app:command("toggle_sidebar")
	app:frames(11)
	expect(app:has(divider)).to_be(false)
	app:frames(8)
	expect(app:has(divider)).to_be(true)
	app:command("settings")
	app:frames(24)
	app:click('role:tab "Appearance"')
	app:frames(15)
	app:click('role:switch "Show sidebar"')
	app:frames(18)
	expect(app:state("kite.sidebar")).to_be(false)
	expect(app:error()).to_be_nil()
end)

test("unlocked private address remains editable at 200 percent zoom and large type", function()
	local app = mount()
	for _, tab in app:state("kite.tabs") do
		if tab.active then
			app:set_state("kite.private", { tabs = { tab.id }, locked = false })
			app:set_state("kite.autofill", { { tab = tab.id, origin = "https://news.ycombinator.com", logins = {} } })
		end
	end
	app:set_state("kite.zoom", { ui = 1, sites = { ["news.ycombinator.com"] = 150 } })
	for _, size in { 15, 18 } do
		local prefs = table.clone(app:state("kite.appearance"))
		prefs.density, prefs.text_size = "comfortable", size
		app:set_state("kite.appearance", prefs)
		app:resize(320, 210)
		app:frames(28)
		local _, _, w = box(app, address)
		expect(w >= 32).to_be(true)
		expect(app:has('role:img "Private browsing"')).to_be(true)
		app:command("focus_omnibox")
		app:fill(address, "fixture.test")
		expect(app:tree(address)).to_contain("fixture.test")
		app:resize(578, 360)
		app:frames(12)
		local _, _, busy = box(app, address)
		expect(busy >= 30).to_be(true)
		expect(app:has('role:button "Page zoom"')).to_be(true)
		expect(app:has('role:img "Private browsing"')).to_be(true)
		app:resize(1000, 640)
		app:frames(12)
		expect(app:has('role:text "Private"')).to_be(true)
		expect(app:tree(address)).to_contain("fixture.test")
		app:fill(address, "wide.test")
		expect(app:tree(address)).to_contain("wide.test")
	end
	expect(app:error()).to_be_nil()
end)

local function tabFixture(app: TestApp)
	app:resize(1200, 1100)
	app:set_state("kite.panel", false)
	app:set_state("kite.folders", {})
	local tabs: { any } = {}
	for _, tab in app:state("kite.tabs") do
		if tab.active then
			for i, name in { "Ordinary", "Private", "Profile", "Sleeping", "Automated", "Nested" } do
				local t: any = table.clone(tab)
				t.title = name .. " with a long title"
				t.id = 200 + i
				t.active = i == 1
				t.pinned = false
				t.folder = nil
				t.profile = if i == 3 or i == 6 then "ig-us" else nil
				t.sleeping = i == 4
				t.agent_chat = if i >= 5 then 11 else nil
				t.agent_group = if i == 6 then 6 else nil
				t.agent_done = i >= 5
				table.insert(tabs, t)
			end
			break
		end
	end
	app:set_state("kite.tabs", tabs)
	app:set_state("kite.private", { tabs = { 202 }, locked = false })
	app:set_state("features/tabtools.luau::agent_groups_open", { ["6"] = true })
	app:frames(30)
end

local function targets(name: string): (string, string)
	local title = name .. " with a long title"
	local label = if name == "Profile" or name == "Nested" then title .. " (IG US)" else title
	local row = 'role:button "' .. label .. '"'
	return row, row .. ' >> role:text "' .. title .. '"'
end

test("tab titles and trailing actions stay aligned on hover across widths and densities", function()
	local app = mount()
	tabFixture(app)
	for _, density in { "compact", "comfortable" } do
		local prefs = table.clone(app:state("kite.appearance"))
		prefs.density = density
		app:set_state("kite.appearance", prefs)
		app:frames(30)
		for _, width in { 160, 200, 264, 480 } do
			app:set_state("kite.sidebar_width", width)
			app:frames(16)
			local top = app:tree(address)
			for _, name in { "Ordinary", "Private", "Profile", "Sleeping", "Automated", "Nested" } do
				local row, title = targets(name)
				app:hover(address)
				app:frames(10)
				local x, y, w = box(app, title)
				app:hover(row)
				app:frames(10)
				local hx, hy, hw = box(app, title)
				local cx, _, cw = box(app, row .. ' >> role:button "Close Tab"')
				local rx, _, rw = box(app, row)
				expect(x - rx).to_be(36)
				expect(w >= 16 and hw >= 16).to_be(true)
				expect(cx + cw / 2).to_be(rx + rw - 18)
				expect(app:tree(row .. ' >> role:button "Close Tab"')).never.to_contain("hidden")
				expect(x).to_be(hx)
				expect(y).to_be(hy)
				if width >= 200 or name ~= "Ordinary" then
					expect(w).to_be(hw)
				else
					expect(w > hw).to_be(true) -- The idle compact title borrows the close slot.
				end
				expect(app:tree(address)).to_be(top)
			end
		end
	end
	expect(app:error()).to_be_nil()
end)

test("Keep works on a nested compact tab and an ordinary agent tab without closing either", function()
	local app = mount()
	tabFixture(app)
	for _, name in { "Nested", "Automated" } do
		local width = if name == "Nested" then 160 else 264
		app:set_state("kite.sidebar_width", width)
		app:frames(15)
		local row = targets(name)
		app:hover(row)
		app:frames(15)
		local keep = row .. ' >> role:button "Keep"'
		local kx, _, kw = box(app, keep)
		local cx = box(app, row .. ' >> role:button "Close Tab"')
		expect(kx + kw < cx).to_be(true)
		app:click(keep)
		app:frames(20)
		expect(app:has(row)).to_be(true)
		expect(app:has(keep)).to_be(false)
	end
	local row = targets("Private")
	app:hover(row)
	app:frames(15)
	app:click(row .. ' >> role:button "Close Tab"')
	app:frames(30)
	expect(app:has(row)).to_be(false)
	expect(app:error()).to_be_nil()
end)

test("dragging a sleeping tab still reorders the list", function()
	local app = mount()
	tabFixture(app)
	local from = targets("Sleeping")
	local to = targets("Ordinary")
	app:drag(from, to)
	app:frames(35)
	expect(app:state("kite.tabs")[1].id).to_be(204)
	expect(app:error()).to_be_nil()
end)
