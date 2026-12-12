--!strict
-- Synthetic tabs only. Rust's tab_row test verifies the native snapshot; use that
-- same locked shape here to verify layout, public interaction and unlock routing.
local function frame(app: TestApp, target: string): (number, number)
	local x, w = string.match(app:tree(target), "(%-?%d+),%-?%d+ (%d+)x%d+")
	return assert(tonumber(x)), assert(tonumber(w))
end

local address = 'role:textbox "Address and search"'
local left = 'role:button "Unlock private pane 1"'
local middle = 'role:button "Unlock private pane 2"'
local right = 'role:button "Unlock private pane 3"'

test("private split locks follow every pane, including inactive panes, without covering the public page", function()
	local app = mount()
	app:resize(1200, 680)
	app:set_state("kite.panel", false)
	local tabs = table.clone(app:state("kite.tabs"))
	local active = 0
	for _, t in tabs do
		if t.active then active = t.id end
	end
	local function hidden(id: number)
		local t = table.clone(tabs[1])
		t.id, t.title, t.url = id, "Locked private tab", ""
		t.active, t.pinned, t.loading = false, false, false
		t.preview, t.screenshot, t.favicon, t.badge = nil, nil, nil, nil
		t.folder, t.agent_chat, t.agent_group = nil, nil, nil
		table.insert(tabs, t)
		return t
	end
	local first, last = hidden(4901), hidden(4902)
	local split = { tabs = { first.id, active, last.id }, ratios = { 0.2, 0.5, 0.3 }, shown = true, gap = 6 }
	app:set_state("kite.tabs", tabs)
	app:set_state("kite.split", split)
	app:set_state("kite.private", { tabs = { first.id, last.id }, locked = true })
	app:frames(15)
	expect(app:has(left)).to_be(true)
	expect(app:has(middle)).to_be(false)
	expect(app:has(right)).to_be(true)
	expect(app:has('role:button "Unlock with Touch ID"')).to_be(false)
	local x1, w1 = frame(app, left)
	local x3, w3 = frame(app, right)
	local public = frame(app, 'role:text "NEWS.YCOMBINATOR.COM"')
	expect(x1 + w1 < public and public < x3).to_be(true)
	expect(math.abs(w1 * 3 - w3 * 2) <= 4).to_be(true)
	app:command("focus_omnibox")
	expect(app:tree(address)).to_contain("news.ycombinator.com")
	split.ratios = { 0.4, 0.5, 0.1 }
	app:set_state("kite.split", split)
	app:resize(780, 440)
	app:frames(10)
	local _, newLeft = frame(app, left)
	local _, newRight = frame(app, right)
	expect(newRight > 0 and math.abs(newLeft - newRight * 4) <= 4).to_be(true)
	app:set_state("kite.switcher", { tabs = { active, first.id }, index = 0 })
	app:frames(1)
	expect(app:has(left)).to_be(false)
	app:set_state("kite.switcher", nil)
	app:frames(2)
	expect(app:has(right)).to_be(true)
	app:click(right)
	app:frames(2)
	expect(app:state("kite.private").locked).to_be(false)
	expect(app:has(left)).to_be(false)
	expect(app:has(right)).to_be(false)
	expect(app:error()).to_be_nil()
end)

test("active private split hides its address and page prompts while the public neighbour remains visible", function()
	local app = mount()
	app:resize(1100, 630)
	app:set_state("kite.panel", false)
	local active, public = 0, 0
	for _, tab in app:state("kite.tabs") do
		if tab.active then active = tab.id end
		if tab.title == "Calendar" then public = tab.id end
	end
	expect(active > 0 and public > 0).to_be(true)
	app:set_state("kite.split", { tabs = { public, active }, ratios = { 0.5, 0.5 }, shown = true, gap = 6 })
	app:set_state("kite.dialogs", { { tab = active, kind = "alert", message = "Synthetic prompt", default = "", url = "https://fixture.invalid" } })
	app:frames(15)
	expect(app:has('role:text "Synthetic prompt"')).to_be(true)
	app:set_state("kite.private", { tabs = { active }, locked = true })
	app:frames(2)
	expect(app:has(address)).to_be(false)
	expect(app:has(left)).to_be(false)
	expect(app:has(middle)).to_be(true)
	expect(app:has('role:text "Synthetic prompt"')).to_be(false)
	expect(app:has('role:text "CALENDAR.GOOGLE.COM"')).to_be(true)
	app:set_state("kite.split", { tabs = {}, ratios = {}, shown = false, gap = 6 })
	app:frames(2)
	expect(app:has(middle)).to_be(false)
	expect(app:has('role:button "Unlock with Touch ID"')).to_be(true)
	app:set_state("kite.private", { tabs = { active }, locked = false })
	app:frames(12)
	expect(app:has(address)).to_be(true)
	expect(app:has('role:text "Synthetic prompt"')).to_be(true)
	expect(app:error()).to_be_nil()
end)

test("private monogram on a mounted row follows redaction and unlock", function()
	local app = mount()
	local tabs = table.clone(app:state("kite.tabs"))
	local row = table.clone(tabs[1])
	row.id, row.url, row.title = 7012, "https://zebra.invalid", "Zebra private"
	row.active, row.pinned, row.loading = false, false, false
	row.favicon, row.folder, row.badge, row.agent_chat, row.agent_group = nil, nil, nil, nil, nil
	table.insert(tabs, row)
	app:set_state("kite.tabs", tabs)
	app:set_state("kite.private", { tabs = { row.id }, locked = false })
	app:frames(10)
	expect(app:has('role:button "Zebra private"')).to_be(true)
	expect(app:has('role:text "Z"')).to_be(true)
	row.url, row.title = "", "Locked private tab"
	app:set_state("kite.tabs", tabs)
	app:set_state("kite.private", { tabs = { row.id }, locked = true })
	app:frames(1)
	expect(app:has('role:button "Zebra private"')).to_be(false)
	expect(app:has('role:text "Z"')).to_be(false)
	row.url, row.title = "https://zebra.invalid", "Zebra private"
	app:set_state("kite.tabs", tabs)
	app:set_state("kite.private", { tabs = { row.id }, locked = false })
	app:frames(8)
	expect(app:has('role:text "Z"')).to_be(true)
	expect(app:error()).to_be_nil()
end)
