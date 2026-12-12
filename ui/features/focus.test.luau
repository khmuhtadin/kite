--!strict
-- The real command handlers and mounted fields on the synthetic host. A transition's
-- delayed autofocus must lose to a later explicit focus, not merely the first frame.
local address = 'role:textbox "Address and search"'
local home = 'role:textbox "Search or type a URL"'
local message = 'role:textbox "Message"'

test("autofocus: Home respects a later address shortcut, including when address already owns focus", function()
	local app = mount()
	app:frames(18)
	for _ = 1, 2 do
		app:command("new_tab")
		app:command("focus_omnibox")
		expect(app:tree(address)).to_contain("focused")
		app:frames(12)
		expect(app:tree(address)).to_contain("focused")
	end
	app:command("new_tab")
	app:frames(12)
	expect(app:tree(home)).to_contain("focused")
	expect(app:error()).to_be_nil()
end)

test("autofocus: Full-Screen Chat never takes a newer address draft, before or after it mounts", function()
	local app = mount()
	app:frames(18)
	for _, delay in { 0, 4, 8 } do
		app:command("agent_fullscreen")
		if delay > 0 then app:frames(delay) end
		app:command("focus_omnibox")
		app:fill(address, "draft.test/q")
		expect(app:tree(address)).to_contain("focused")
		app:frames(24)
		expect(app:tree(address)).to_contain("focused")
		expect(app:tree(address)).to_contain("draft.test/q")
		app:command("agent_fullscreen")
		app:frames(24)
	end
	-- Older focus is not a veto: without a new request the composer takes focus.
	app:command("agent_fullscreen")
	app:frames(24)
	expect(app:tree(message)).to_contain("focused")
	app:key("Escape")
	app:frames(24)
	expect(#app:state("kite.fullscreen")).to_be(0)
	expect(app:error()).to_be_nil()
end)

test("autofocus: a pointer press in the address during Full-Screen Chat wins without a shortcut", function()
	local app = mount()
	app:frames(18)
	app:command("focus_omnibox")
	app:command("agent_fullscreen")
	app:frames(4)
	app:click(address)
	app:frames(24)
	expect(app:tree(address)).to_contain("focused")
	expect(app:error()).to_be_nil()
end)

test("autofocus: Home and New Chat respect a later click into another field", function()
	local app = mount()
	app:frames(18)
	app:command("new_tab")
	app:click(message)
	app:frames(12)
	expect(app:tree(message)).to_contain("focused")
	app:command("new_chat")
	app:click(address)
	app:frames(12)
	expect(app:tree(address)).to_contain("focused")
	expect(app:error()).to_be_nil()
end)
