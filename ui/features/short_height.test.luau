--!strict
local function frame(app: TestApp, target: string): (number, number)
	local y, h = string.match(app:tree(target), "%-?%d+,(%-?%d+) %d+x(%d+)")
	return assert(tonumber(y)), assert(tonumber(h))
end

test("short sidebar scrolls from pins through CHATS to the tabs and footer at high zoom", function()
	local app = mount()
	app:set_state("kite.panel", false)
	local scroll = "role:scroll[1]"
	local thread = 'role:button "Compare flight prices to Lisbon"'
	for _, size in { { 428, 280 }, { 366, 240 }, { 320, 210 } } do
		app:resize(size[1], size[2])
		app:frames(20)
		local y, h = frame(app, scroll)
		expect(h > 0 and y + h <= size[2]).to_be(true)
		local function reveal(target: string)
			local top, row = frame(app, target)
			app:scroll(scroll, top - y - 12)
			app:frames(8)
			local after = frame(app, target)
			expect(after >= y and after + row <= y + h).to_be(true)
		end
		reveal(thread)
		reveal('role:button "Kite — a light AI browser"')
		reveal('role:button "Spaces"')
		app:scroll(scroll, -3000)
		app:frames(10)
		expect(app:error()).to_be_nil()
	end
	local y = frame(app, scroll)
	app:scroll(scroll, frame(app, thread) - y - 12)
	app:frames(8)
	app:click(thread)
	expect(app:state("kite.chat").id).to_be(6)
	app:resize(1024, 768)
	app:frames(20)
	expect(app:error()).to_be_nil()
end)
