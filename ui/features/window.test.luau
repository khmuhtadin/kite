--!strict
-- Exercise the real shell with its mock host. Measure the native slot's parent, not the
-- text inside the stand-in (its own padding can overflow even when the slot is empty).
local web = '"Web viewport"'
local close = 'role:button "Close panel"'
local left = 'role:slider "Sidebar width"'
local right = 'role:slider "Panel width"'
local address = 'role:textbox "Address and search"'
local message = 'role:textbox "Message"'
local panelKey = "features/agent/init.luau::panel_width"

local function box(a: TestApp, name: string): (number, number, number, number)
	local x, y, w, h = string.match(a:tree(name), "(%-?%d+),(%-?%d+) (%d+)x(%d+)")
	return assert(tonumber(x)), assert(tonumber(y)), assert(tonumber(w)), assert(tonumber(h))
end

local function inside(a: TestApp, name: string, width: number)
	local x, _, w = box(a, name)
	expect(x >= 0 and w > 0 and x + w <= width).to_be(true)
end

test("window budget keeps the page between the docks and restores both widths", function()
	local a = mount()
	a:resize(1580, 640)
	a:set_state("kite.sidebar_width", 480)
	a:set_state(panelKey, 660)
	a:frames(18)
	local lx, rx = box(a, left), box(a, right)
	expect(lx + 4).to_be(480)
	expect(rx + 4).to_be(1580 - 660)
	for _, width in { 1100, 900, 740, 640 } do
		a:resize(width, 420)
		a:frames(16)
		local x, y, w, h = box(a, web)
		expect(x >= 160 and w >= 158 and x + w <= width - 320).to_be(true)
		expect(y > 0 and h > 0 and y + h <= 420).to_be(true)
		inside(a, close, width)
		inside(a, message, width)
	end
	-- Pressing a constrained edge without dragging must not replace a wider saved size.
	a:click(left)
	a:frames(10)
	expect(a:state("kite.sidebar_width")).to_be(480)
	a:resize(960, 520)
	a:frames(18)
	a:click(right)
	a:frames(10)
	expect(a:state(panelKey)).to_be(660)
	a:resize(640, 420)
	a:frames(18)
	a:command("split_tabs")
	a:frames(16)
	local top = a:tree(address)
	for _ = 1, 4 do
		a:command("toggle_sidebar")
		for _ = 1, 5 do
			a:frames(1)
			local x, _, w = box(a, web)
			expect(w >= 158 and x + w <= 320).to_be(true)
			expect(a:tree(address)).to_be(top)
		end
	end
	a:frames(18)
	inside(a, '"Split divider"', 640)
	a:click(close)
	a:frames(16)
	expect(a:state("kite.panel")).to_be(false)
	a:command("toggle_panel")
	a:frames(16)
	inside(a, close, 640)
	a:resize(1580, 640)
	a:frames(16)
	expect(a:state("kite.sidebar_width")).to_be(480)
	expect(a:state(panelKey)).to_be(660)
	expect(box(a, left)).to_be(lx)
	expect(box(a, right)).to_be(rx)
	expect(a:error()).to_be_nil()
end)

test("window budget uses temporary drawers at high zoom, not a persisted fold", function()
	local a = mount()
	a:set_state("kite.sidebar_width", 480)
	local pin = 'role:button "Calendar"'
	for _, width in { 639, 480, 426, 320 } do
		a:resize(width, 420)
		a:frames(18)
		inside(a, close, width)
		local _, _, w = box(a, web)
		expect(w >= 150).to_be(true)
		expect(box(a, pin) < 0).to_be(true)
		a:click('role:button "Toggle sidebar"')
		a:frames(16)
		inside(a, pin, width)
		inside(a, close, width)
		a:command("toggle_sidebar")
		a:frames(16)
		expect(box(a, pin) < 0).to_be(true)
		a:click(close)
		a:frames(16)
		inside(a, pin, width)
		inside(a, web, width)
		a:command("toggle_panel")
		a:frames(16)
	end
	a:resize(1440, 640)
	a:frames(16)
	expect(a:state("kite.sidebar")).to_be(true)
	expect(a:state("kite.sidebar_width")).to_be(480)
	expect(box(a, left) + 4).to_be(480)
	expect(a:error()).to_be_nil()
end)

test("window budget keeps full-screen chat, its drawers, and Exit in reach", function()
	local a = mount()
	local exit = 'role:button "Leave full screen"'
	local chats = 'role:button "Chats and projects"'
	local page = 'role:button "Show or hide the page"'
	local live = 'role:tab "Live"'
	local list = 'role:button "Archived"'
	a:resize(1440, 720)
	a:set_state("kite.sidebar_width", 480)
	a:command("agent_fullscreen")
	a:frames(30)
	inside(a, live, 1440)
	a:fill(message, "unsubmitted")
	for _, width in { 640, 426, 320 } do
		a:resize(width, 420)
		a:frames(18)
		inside(a, exit, width)
		inside(a, message, width)
		a:click(chats)
		a:frames(10)
		inside(a, list, width)
		a:click(page)
		a:frames(10)
		inside(a, live, width)
		expect(a:has(list)).to_be(false)
		a:click(page)
		a:frames(10)
		expect(a:has(live)).to_be(false)
		expect(a:tree(message)).to_contain("unsubmitted")
	end
	a:resize(1440, 720)
	a:frames(18)
	inside(a, live, 1440)
	inside(a, list, 1440)
	a:resize(640, 420)
	a:frames(18)
	a:click(exit)
	a:frames(28)
	expect(#a:state("kite.fullscreen")).to_be(0)
	inside(a, close, 640)
	expect(a:error()).to_be_nil()
end)
