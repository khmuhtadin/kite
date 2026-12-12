--!strict
test("private input has no chat answer path and the draft returns on cancel", function()
	local app = mount()
	app:frames(20)
	local message = 'role:textbox "Message"'
	app:fill(message, "Keep this draft")
	local chat: any = table.clone(app:state("kite.chat"))
	chat.status = "waiting"
	chat.question = { id = "secure-test", secure = { state = "ready" }, questions = {} }
	app:set_state("kite.chat", chat)
	local review = 'role:button "Review privately"'
	expect(app:wait(review)).to_be(true)
	expect(app:has(message)).to_be(false)
	expect(app:has('role:dialog "Private input"')).to_be(true)
	expect(app:has('role:dialog "Question"')).to_be(false)
	app:click(review)
	expect(app:wait(review, { gone = true })).to_be(true)
	expect(app:state("kite.chat").question.secure.state).to_be("working")
	chat.question.secure.state = "selecting"
	app:set_state("kite.chat", chat)
	expect(app:wait('~"protected Gmail tab"')).to_be(true)
	expect(app:has(message)).to_be(false)
	app:click('role:button "Cancel"')
	expect(app:wait(message)).to_be(true)
	expect(app:state("composer_draft")).to_be("Keep this draft")
	expect(app:error()).to_be_nil()
end)
