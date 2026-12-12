--!strict
-- The mock host's agent at work (contract: The agent at work): the question and chat-switch actions, and the
-- gallery's scenes of a chat researching cat and goat food with three subagents that browse two Google tabs, run
-- after the gallery's other mock calls by `mock.working(entry)`.
return function(H: any, mock: { [string]: any })
	local now = os.time()

	local function editChat(fn: (any) -> ())
		local chat = H.chat:peek()
		if chat then
			local c = table.clone(chat) :: any
			fn(c)
			H.chat:set(c)
		end
	end

	mock.secure_input_action = function(arg: { id: string, action: string })
		editChat(function(c: any)
			local q = c.question
			if not (q and q.id == arg.id and q.secure) then
				return
			end
			if arg.action == "cancel" and q.secure.state ~= "committing" then
				c.question = nil
				c.status = "working"
			elseif arg.action == "open" and q.secure.state == "ready" then
				c.question = { id = q.id, questions = {}, secure = { state = "working" } }
			end
		end)
	end
	mock.answer_question = function(arg: { id: string, answers: { any } })
		editChat(function(c)
			if c.question and not c.question.secure and c.question.id == arg.id then
				c.question = nil
				c.status = "working"
			end
		end)
	end
	mock.set_chat_temporary = function(on: boolean)
		editChat(function(c)
			c.temporary = on
			c.remember = not on
		end)
	end
	mock.set_chat_personalization = function(on: boolean)
		editChat(function(c)
			c.personalization = on
		end)
	end
	mock.archive_chat = function(arg: { chat: number, archived: boolean? })
		H.chats:update(function(list)
			for _, c in list do
				if c.id == arg.chat then
					c.archived = arg.archived ~= false
				end
			end
		end)
	end

	local TABS = {
		{ chat = 31, title = "kambing - Google Search", url = "https://www.google.com/search?q=kambing" },
		{ chat = 30, title = "kucing - Google Search", url = "https://www.google.com/search?q=kucing" },
	}
	local function tabIds(): { number }
		local ids = {}
		for _, s in TABS do
			for _, t in H.tabs:peek() do
				if (t :: any).agent_chat == s.chat and t.url == s.url then
					table.insert(ids, t.id)
				end
			end
		end
		return ids
	end
	local function addTabs(): { number }
		if #tabIds() == 0 then
			H.tabs:update(function(tabs)
				local id = 950
				for _, s in TABS do
					id += 1
					table.insert(tabs, {
						id = id, title = s.title, url = s.url, favicon = nil, loading = false, progress = 1, active = false,
						can_back = true, can_forward = false, sleeping = false, screenshot = nil, space = 1, pinned = false,
						folder = nil, visible = true, folded = false, used = now - 30, preview = nil, agent_chat = s.chat,
						agent_done = false,
					} :: any)
				end
			end)
		end
		return tabIds()
	end

	local QUESTIONS = {
		{ question = "Which animal's food do you mean? The active tab shows cats, but there is a goat tab too.",
			options = { "Cat", "Goat", "Cat and goat" }, allow_text = true },
		{ question = "Should I compare prices as well?", options = { "Yes, in rupiah", "No, nutrition only" }, allow_text = true },
	}

	local FORM = {
		title = "Oracle Cloud billing address", kind = "address", site = "oracle.com", saved = false,
		fields = {
			{ key = "first_name", label = "First name", optional = false, value = "" },
			{ key = "last_name", label = "Last name", optional = false, value = "" },
			{ key = "street", label = "Street address", optional = false, value = "" },
			{ key = "street2", label = "Apt, suite", optional = true, value = "" },
			{ key = "city", label = "City", optional = false, value = "Batam" },
			{ key = "region", label = "State or region", optional = false, value = "" },
			{ key = "postal_code", label = "ZIP or postal code", optional = false, value = "" },
			{ key = "country", label = "Country", optional = false, value = "Indonesia" },
			{ key = "phone", label = "Phone", optional = true, value = "" },
		},
	}

	local CARD_FORM = {
		title = "Card to verify your Oracle Cloud account", kind = "card", site = "oracle.com", saved = false, private = true,
		fields = {
			{ key = "number", label = "Card number", optional = false, value = "", secure = false },
			{ key = "expiry", label = "Expiry (MM/YY)", optional = false, value = "", secure = false },
			{ key = "cvc", label = "Security code", optional = false, value = "", secure = true },
			{ key = "holder", label = "Name on card", optional = false, value = "", secure = false },
			{ key = "name", label = "Name for this card", optional = true, value = "", secure = false },
		},
	}

	local function messages(upto: string): { any }
		local msgs = {
			{ id = 1, role = "user", text = "Use several agents to research the food of this animal",
				context = { { kind = "tab", title = "kucing - Google Search", detail = "google.com" } } },
			{ id = 2, role = "tool", tool = "snapshot", kind = "read", text = "google.com/search?q=kucing",
				detail = "tab: kucing - Google Search\n\nResult:\nheading \"Cat (Kucing)\" · Mammal · Wikipedia …" },
			{ id = 3, role = "tool", tool = "ask_user", kind = "question", text = "Which animal's food do you mean?",
				detail = "questions: Which animal's food do you mean? · Should I compare prices as well?\n\nResult:\nQ: Which animal's food do you mean?\nA: Cat and goat\n\nQ: Should I compare prices as well?\nA: No, nutrition only" },
		}
		if upto == "question" then
			return msgs
		end
		for _, m in {
			{ id = 4, role = "assistant", text = "Cat and goat it is. I'll give each animal its own subagent and a third one to compare labels." },
			{ id = 5, role = "tool", tool = "agents_start", kind = "subagents", text = "3 subagents",
				detail = "tasks: cat food safety · goat feed safety · compare cat foods\n\nResult:\nstarted subagents [31, 32, 33]" },
			{ id = 6, role = "tool", tool = "web_search", kind = "search", text = "goat feed label from producers",
				detail = "query: goat feed label from producers\n\nResult:\n8 results" },
			{ id = 7, role = "tool", tool = "open", kind = "browse", text = "https://fermenfeed.com/produk/fermenfeed-pro/",
				detail = "url: https://fermenfeed.com/produk/fermenfeed-pro/\n\nResult:\nopened tab 953" },
			{ id = 8, role = "tool", tool = "web_read", kind = "read", text = "fermenfeed.com/produk/fermenfeed-pro/",
				detail = "url: https://fermenfeed.com/produk/fermenfeed-pro/" },
		} do
			table.insert(msgs, m)
		end
		return msgs
	end

	local function children(ids: { number }): { any }
		local ms = ui.now()
		return {
			{ id = 31, title = "Research the nutrition and safety of goat feed", agent = "acp:kimi", status = "working", model = "Kimi",
				started_at = ms - 38000, step = "web_read five primary sources on goat feed", tabs = { ids[1] }, children = {} },
			{ id = 32, title = "Research the nutrition and safety of cat food", agent = "acp:opencode", status = "working", model = "OpenCode",
				started_at = ms - 36000, step = "Bash python3 compare_labels.py", tabs = {}, children = {} },
			{ id = 33, title = "Compare a few cat foods sold in Indonesia", agent = "codex", status = "done", model = "Codex High",
				started_at = ms - 40000, ended_at = ms - 9000, step = "open https://www.royalcanin.com/id",
				summary = "Three products compared from their makers' pages; results saved to agents/65a4.json", tabs = {}, children = {} },
		}
	end

	-- The gallery's scenes: "panel:working-run", "panel:question", "panel:form", "panel:card", "panel:control", "page:control-bar",
	-- "fullscreen:working", "sidebar:working-pill", "pop:project-menu". Anything else: nothing.
	function mock.working(entry: string)
		local scenes = {
			["panel:working-run"] = "run", ["panel:control"] = "run", ["page:control-bar"] = "run", ["fullscreen:working"] = "run",
			["sidebar:working-pill"] = "run", ["panel:question"] = "question", ["panel:form"] = "form", ["panel:card"] = "card", ["pop:project-menu"] = "empty",
		}
		local scene = scenes[entry]
		if not scene then
			return
		end
		if scene == "empty" then
			mock.scenario("empty")
			editChat(function(c)
				c.project = nil
				c.remember = true
				c.personalization = true
				c.temporary = false
			end)
			return
		end
		local ids = addTabs()
		local ms = ui.now()
		local asking = scene == "question" or scene == "form" or scene == "card"
		H.chats:update(function(list)
			for _, c in list do
				if c.id == 30 then
					return
				end
			end
			table.insert(list, 1, { id = 30, title = "Research cat and goat food with several agents", agent = "claude-code", updated = now - 30 })
			for id, agent in { [31] = "acp:kimi", [32] = "acp:opencode", [33] = "codex" } do
				table.insert(list, { id = id, title = "subagent " .. id, agent = agent, updated = now - 20, parent = 30 })
			end
		end)
		H.chat:set({
			id = 30, title = "Research cat and goat food with several agents", agent = "claude-code", cwd = "~/Kite",
			status = if asking then "waiting" else "working", pending = nil, model = "claude-opus-5-5", effort = "high",
			children = if asking then {} else children(ids),
			messages = messages(if asking then "question" else scene),
			run = { started_at = ms - (if asking then 21000 else 44000), ended_at = nil,
				activity = if asking then "ask_user" else "web_read fermenfeed.com/produk/fermenfeed-pro/" },
			question = if scene == "form" then { id = "q2", questions = {}, form = FORM }
				elseif scene == "card" then { id = "q3", questions = {}, form = CARD_FORM }
				elseif asking then { id = "q1", questions = QUESTIONS }
				else nil,
			remember = true, personalization = true, temporary = false,
		})
		H.running:set(if asking
			then { { chat = 30, title = "Research cat and goat food with several agents", agent = "claude-code", status = "waiting", pending_approval = false, question = true } }
			else {
				{ chat = 30, title = "Research cat and goat food with several agents", agent = "claude-code", status = "working", pending_approval = false },
				{ chat = 31, title = "Research the nutrition and safety of goat feed", agent = "acp:kimi", status = "working", pending_approval = false },
				{ chat = 32, title = "Research the nutrition and safety of cat food", agent = "acp:opencode", status = "working", pending_approval = false },
			})
		H.activity:set({
			{ tab = ids[1], chat = 31, title = "Research the nutrition and safety of goat feed", agent = "acp:kimi", profile = "default",
				step = "web_read five primary sources on goat feed", status = "working", frame = nil, steps = {} },
			{ tab = ids[2], chat = 30, title = "Research cat and goat food with several agents", agent = "claude-code", profile = "default",
				step = if asking then "ask_user" else "web_read fermenfeed.com/produk/fermenfeed-pro/", status = if asking then "waiting" else "working",
				frame = nil, steps = {} },
		})
		if ids[2] then
			mock.select_tab(ids[2])
		end
		if entry == "page:control-bar" then
			H.split:set({ tabs = { ids[1], ids[2] }, ratios = { 0.5, 0.5 }, shown = true, gap = 6 })
		end
		if entry == "fullscreen:working" then
			H.fullscreen:set({ 30 })
		end
	end
end
