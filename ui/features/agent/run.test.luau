--!strict
local indexRuns = require("./run_index")

test("run boundaries keep rich answers, steers, errors and a new prompt outside the process", function()
	local input = {
		{ id = 1, role = "user", text = "Summarize" },
		{ id = 2, role = "assistant", text = "Checking" },
		{ id = 3, role = "tool", tool = "agents_start" },
		{ id = 4, role = "user", text = "And compare", steer = true },
		{ id = 5, role = "tool", tool = "read" },
		{ id = 6, role = "assistant", text = "", blocks = { { kind = "table" } } },
		{ id = 7, role = "user", text = "Retry" },
		{ id = 8, role = "tool", tool = "read" },
		{ id = 9, role = "error", text = "Stopped" },
		{ id = 10, role = "user", text = "Next" },
	}
	local index = indexRuns(input)
	expect(index.rows).to_equal({ "day", 1, "r2", 4, "r5", 6, 7, "r8", 9, 10 })
	expect(index.runs[2].ids).to_equal({ 2, 3 })
	expect(index.owner).to_be(2)
	expect(index.runs[2].turn.answer).to_be(true)
	expect(index.runs[5].turn.answer).to_be(true)
	expect(index.runs[8].turn.failed).to_be(true)
	expect(index.current).to_be_nil()
	expect(indexRuns({}).rows).to_equal({})
end)

test("completed history reveals its tool details and folds from the keyboard without hiding the result", function()
	local app = mount()
	app:frames(20)
	local summary, step = 'role:button "3 steps"', 'role:button "Wrote notes.md"'
	expect(app:has(summary)).to_be(true)
	expect(app:has(step)).to_be(false)
	app:click(summary)
	expect(app:wait(step)).to_be(true)
	app:key("Space")
	expect(app:wait(step, { gone = true })).to_be(true)
	app:key("Enter")
	expect(app:wait(step)).to_be(true)
	app:click(step)
	expect(app:wait('~"file_path: ~/Projects/notes/notes.md"')).to_be(true)
	expect(app:has('role:heading "Highlights"')).to_be(true)
	expect(#app:state("kite.chat").messages).to_be(5)
	expect(app:error()).to_be_nil()
end)

test("scripted agent streams, folds once on completion, and a new approval and denial stay visible", function()
	local app = mount()
	app:command("new_chat")
	app:frames(20)
	app:fill('role:textbox "Message"', "Research the page")
	app:key("Enter")
	local step = 'role:button "Snapshot Hacker News"'
	expect(app:wait(step)).to_be(true)
	expect(app:state("kite.chat").status).to_be("working")
	expect(app:wait('role:button "1 step"')).to_be(true)
	expect(app:state("kite.chat").status).to_be("idle")
	expect(app:has(step)).to_be(false)
	expect(app:has('~"I looked at the page"')).to_be(true)
	app:fill('role:textbox "Message"', "Send it")
	app:key("Enter")
	expect(app:wait('role:button "Waiting for approval"')).to_be(true)
	expect(app:count(step)).to_be(1)
	expect(app:has('role:button "1 step"')).to_be(true)
	app:frames(16)
	app:key("Escape")
	expect(app:wait('~"You denied:"')).to_be(true)
	expect(app:count(step)).to_be(1)
	expect(app:error()).to_be_nil()
end)

test("last child finishing folds the process; tray jump restores it and a fresh question opens it", function()
	local app = mount()
	local chat: any = table.clone(app:state("kite.chat"))
	chat.id = 90
	chat.messages = {
		{ id = 31, role = "user", text = "Compare" },
		{ id = 32, role = "tool", text = "Review", tool = "agents_start", kind = "subagents" },
		{ id = 33, role = "assistant", text = "First result" },
	}
	chat.children = { { id = 91, title = "Review", agent = "codex", status = "working", children = {} } }
	app:set_state("kite.chat", chat)
	app:frames(20) -- the previous chat leaves before the new transcript mounts
	local group = 'role:button "Subagents"'
	expect(app:wait(group)).to_be(true)
	chat.children[1].status = "done"
	app:set_state("kite.chat", chat)
	expect(app:wait(group, { gone = true })).to_be(true)
	expect(app:has('"First result"')).to_be(true)
	app:click('role:button "Show the subagents"')
	expect(app:wait(group)).to_be(true)
	chat.title = "Updated title"
	app:set_state("kite.chat", chat)
	app:frames(10)
	expect(app:has(group)).to_be(true)
	app:click('role:button "1 step"')
	expect(app:wait(group, { gone = true })).to_be(true)
	chat.question = { id = "pick", questions = { { question = "Which?", options = { "A", "B" }, allow_text = false } } }
	chat.status = "waiting"
	app:set_state("kite.chat", chat)
	expect(app:wait('role:button "Question for you"')).to_be(true)
	expect(app:has(group)).to_be(true)
	expect(app:has('role:dialog "Question"')).to_be(true)
	expect(app:error()).to_be_nil()
end)
