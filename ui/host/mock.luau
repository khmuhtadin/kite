--!strict
-- The mock host: publishes every `kite.*` key (contract.luau) with sample data and implements every action, so the
-- shell and the gallery run without Rust. A sent message plays a short scripted run: a tool row, a streamed reply,
-- and an approval when the prompt asks for something that needs one ("delete", "pay", "send", "push", "approve").
-- `mock.scenario(name)` puts the open chat in a named state for the gallery and snapshots.
local contract = require("./contract")
type Chat = contract.Chat
type Message = contract.Message
type Approval = contract.Approval

return function(H: any): { [string]: any }
	local mock: { [string]: any } = {}
	local now = os.time()

	-- The app's fonts (Rust registers them when live).
	for _, name in { "Geist-Regular.ttf", "Geist-Medium.ttf", "Geist-SemiBold.ttf" } do
		ui.load_font("assets/fonts/" .. name)
	end

	-- ── Tabs ────────────────────────────────────────────────────────────────────────────────────────────────────
	local nextTab = 100
	local function openTab(url: string?, title: string?)
		nextTab += 1
		H.tabs:update(function(tabs)
			for _, t in tabs do
				t.active = false
			end
			table.insert(tabs, {
				id = nextTab, title = title or url or "New Tab", url = url or "https://www.google.com/", favicon = nil,
				loading = false, progress = 1, active = true, can_back = false, can_forward = false,
				sleeping = false, screenshot = nil,
			})
		end)
	end
	mock.new_tab = openTab
	mock.close_tab = function(id: number?)
		H.tabs:update(function(tabs)
			for i, t in tabs do
				if t.id == id or (id == nil and t.active) then
					table.remove(tabs, i)
					if t.active and #tabs > 0 then
						tabs[math.min(i, #tabs)].active = true
					end
					return
				end
			end
		end)
	end
	mock.select_tab = function(id: number)
		H.tabs:update(function(tabs)
			for _, t in tabs do
				t.active = t.id == id
				if t.active then
					t.sleeping, t.screenshot = false, nil
				end
			end
		end)
	end
	mock.navigate = function(text: string)
		H.tabs:update(function(tabs)
			for _, t in tabs do
				if t.active then
					t.url, t.title = text, text
				end
			end
		end)
	end
	for _, name in { "back", "forward", "reload", "stop", "focus_page" } do
		mock[name] = function() end
	end

	-- ── Sample data ─────────────────────────────────────────────────────────────────────────────────────────────
	H.agents:set({
		{ id = "claude-code", name = "Claude Code", version = "2.1.4", signed_in = true, kind = "claude", models = { "opus", "sonnet", "haiku" } },
		{ id = "codex", name = "Codex", version = "0.48.0", signed_in = true, kind = "codex", models = { "gpt-5-codex", "gpt-5", "gpt-5-mini" } },
		{ id = "acp:gemini", name = "Gemini CLI", version = "0.9.1", signed_in = false, kind = "acp", models = {} },
		{ id = "acp:opencode", name = "OpenCode", version = "0.15.2", signed_in = true, kind = "acp", models = {} },
		{ id = "openai:OpenRouter", name = "OpenRouter", version = nil, signed_in = true, kind = "openai", models = { "anthropic/claude-sonnet-4.5" } },
	})
	H.providers:set({
		{ name = "OpenRouter", base_url = "https://openrouter.ai/api/v1", model = "anthropic/claude-sonnet-4.5", has_key = true },
		{ name = "Ollama", base_url = "http://localhost:11434/v1", model = "qwen3:14b", has_key = false },
	})
	H.mcp:set({ port = 47615, running = true })
	H.write_in_project:set("allow")
	H.browsers:set({ { id = "chrome", name = "Chrome" }, { id = "arc", name = "Arc" }, { id = "aside", name = "Aside" } })

	local REPORT = table.concat({
		"Here's the summary of **Q3-report.pdf** (14 pages):",
		"",
		"## Highlights",
		"- Revenue grew **18%** quarter over quarter, to $4.2M.",
		"- Churn fell from 3.1% to *2.4%* after the onboarding redesign.",
		"- Two hires in support; hiring for infra is paused.",
		"",
		"## Risks",
		"1. Cloud spend is up 31%, mostly from the new `ingest` pipeline.",
		"2. The EU launch slipped to January.",
		"",
		"I saved it to `notes.md` in the project folder.",
	}, "\n")

	local function sampleMessages(): { Message }
		return {
			{ id = 1, role = "user", text = "Summarize the Q3 report PDF in ~/Downloads and save it to notes.md" },
			{
				id = 2, role = "tool", tool = "Read", text = "~/Downloads/Q3-report.pdf",
				detail = "file_path: /Users/me/Downloads/Q3-report.pdf\n\n→ 14 pages, 38 KB of text",
			},
			{
				id = 3, role = "tool", tool = "Bash", text = "pdftotext -layout Q3-report.pdf - | wc -w",
				detail = "$ pdftotext -layout ~/Downloads/Q3-report.pdf - | wc -w\n    6214",
			},
			{
				id = 4, role = "tool", tool = "Write", text = "notes.md",
				detail = "file_path: ~/Projects/notes/notes.md\n\n+ # Q3 report\n+ - Revenue +18% QoQ ($4.2M)\n+ - Churn 3.1% → 2.4%\n+ …",
			},
			{ id = 5, role = "assistant", text = REPORT },
		}
	end

	local chats: { [string]: Chat } = {}
	local function store(chat: Chat)
		chats[tostring(chat.id)] = chat
	end
	store({
		id = 7, title = "Summarize the Q3 report", agent = "claude-code", cwd = "~/Projects/notes", status = "idle",
		messages = sampleMessages(), pending = nil,
	})
	store({
		id = 6, title = "Compare flight prices to Lisbon", agent = "codex", cwd = "~/Kite", status = "idle",
		messages = {
			{ id = 1, role = "user", text = "Find the cheapest flight to Lisbon in March on 3 sites and write a CSV" },
			{ id = 2, role = "tool", tool = "navigate", text = "google.com/travel/flights", detail = "url: https://www.google.com/travel/flights?q=…" },
			{ id = 3, role = "assistant", text = "Done: `flights.csv` has 12 rows. The cheapest is **TAP, €182** on Mar 14." },
		},
		pending = nil,
	})
	H.chats:set({
		{ id = 7, title = "Summarize the Q3 report", agent = "claude-code", updated = now - 120 },
		{ id = 6, title = "Compare flight prices to Lisbon", agent = "codex", updated = now - 3600 * 3 },
		{ id = 5, title = "Fix the flaky login test", agent = "claude-code", updated = now - 86400 },
		{ id = 4, title = "Draft a reply to Maya about the offsite", agent = "acp:opencode", updated = now - 86400 * 2 },
		{ id = 3, title = "Clean up ~/Downloads", agent = "claude-code", updated = now - 86400 * 6 },
	})
	H.chat:set(chats["7"])
	H.panel:set(true)
	if #H.tabs:peek() == 0 then
		openTab("https://kite.dev/", "Kite — a light AI browser")
		openTab("https://github.com/anthropics/claude-code", "anthropics/claude-code: Claude Code")
		openTab("https://news.ycombinator.com/", "Hacker News")
		-- One tab still loading, so its row's wash shows; one asleep, so its row dims.
		H.tabs:update(function(tabs)
			tabs[2].loading, tabs[2].progress = true, 0.45
			tabs[1].sleeping = true
		end)
	end

	-- One sample approval per kite-perm category.
	local APPROVALS: { [string]: Approval } = {
		read = { id = "a-read", category = "read", headline = "Read a file outside the project", rememberable = true,
			rows = { { label = "File", value = "~/Documents/taxes/2025/summary.pdf" } } },
		write_in_project = { id = "a-wip", category = "write_in_project", headline = "Write a file in the project", rememberable = true,
			rows = { { label = "File", value = "~/Projects/notes/notes.md" }, { label = "Change", value = "+42 lines, −3 lines" } } },
		write_outside = { id = "a-wo", category = "write_outside", headline = "Write outside the project folder", rememberable = true,
			rows = { { label = "File", value = "~/.zshrc" }, { label = "Change", value = "+1 line: export PATH=\"$HOME/.bun/bin:$PATH\"" } } },
		shell = { id = "a-sh", category = "shell", headline = "Run a command", rememberable = true,
			rows = { { label = "Command", value = "npm install --save-dev vitest" }, { label = "In", value = "~/Projects/web" } } },
		shell_destructive = { id = "a-shd", category = "shell_destructive", headline = "Run a destructive command", rememberable = false,
			rows = { { label = "Command", value = "rm -rf ~/Downloads/old-builds" }, { label = "In", value = "~/Downloads" } } },
		send = { id = "a-send", category = "send", headline = "Send an email", rememberable = false,
			rows = { { label = "To", value = "maya@studio.co" }, { label = "Subject", value = "Re: Offsite in April" }, { label = "From", value = "Gmail · me@hey.com" } } },
		pay = { id = "a-pay", category = "pay", headline = "Pay on amazon.com", rememberable = false,
			rows = { { label = "Amount", value = "$48.20" }, { label = "Merchant", value = "Amazon.com" }, { label = "Card", value = "Visa ···· 4242" } } },
		signin = { id = "a-signin", category = "signin", headline = "Sign in to github.com", rememberable = true,
			rows = { { label = "Site", value = "github.com" }, { label = "Account", value = "me@hey.com" } } },
		browse = { id = "a-browse", category = "browse", headline = "Open a page in a new tab", rememberable = true,
			rows = { { label = "URL", value = "https://www.lufthansa.com/de/en/flight-search" } } },
	}
	mock.APPROVALS = APPROVALS

	-- ── The scripted run ────────────────────────────────────────────────────────────────────────────────────────
	local cancels: { () -> () } = {}
	local function cancelAll()
		for _, c in cancels do
			c()
		end
		table.clear(cancels)
	end
	local function after(ms: number, fn: () -> ())
		table.insert(cancels, ui.after(ms, fn))
	end
	local function edit(fn: (chat: any) -> ())
		H.chat:update(function(chat)
			if chat then
				fn(chat)
			end
		end)
	end
	local function addMessage(m: any)
		edit(function(chat)
			local last = chat.messages[#chat.messages]
			m.id = (if last then last.id else 0) + 1
			table.insert(chat.messages, m)
		end)
	end
	local function setStatus(status: string)
		edit(function(chat)
			chat.status = status
		end)
	end

	-- Streams `text` into a new assistant message a few characters at a time, then runs `done`.
	local function stream(text: string, done: (() -> ())?)
		addMessage({ role = "assistant", text = "", streaming = true })
		local at = 0
		local stop: () -> ()
		stop = ui.every(30, function()
			at = math.min(#text, at + math.random(2, 7))
			edit(function(chat)
				local m = chat.messages[#chat.messages]
				m.text = string.sub(text, 1, at)
				if at >= #text then
					m.streaming = false
				end
			end)
			if at >= #text then
				stop()
				if done then
					done()
				end
			end
		end)
		table.insert(cancels, stop)
	end

	local REPLY = table.concat({
		"I looked at the page you have open. A few things stand out:",
		"",
		"- The pricing table lists **three plans**; only *Team* includes SSO.",
		"- The FAQ says annual billing saves 20%.",
		"",
		"Want me to put this in a `pricing.md` in the project?",
	}, "\n")

	local pendingAfter: ((allowed: boolean) -> ())? = nil
	local function needsApproval(text: string): string?
		local t = string.lower(text)
		if string.find(t, "delete") or string.find(t, "rm ") then
			return "shell_destructive"
		elseif string.find(t, "pay") or string.find(t, "buy") then
			return "pay"
		elseif string.find(t, "send") or string.find(t, "email") then
			return "send"
		elseif string.find(t, "push") or string.find(t, "approve") then
			return "shell"
		end
		return nil
	end

	mock.send_message = function(text: string)
		if H.chat:peek() == nil then
			mock.new_chat({ agent = "claude-code" })
		end
		-- While the agent works the message steers the run (contract: Message.steer).
		if H.status() == "working" then
			addMessage({ role = "user", text = text, steer = true })
			return
		end
		cancelAll()
		addMessage({ role = "user", text = text })
		setStatus("working")
		edit(function(chat)
			if chat.title == "New chat" then
				chat.title = string.sub(text, 1, 48)
			end
		end)
		after(500, function()
			addMessage({ role = "tool", tool = "snapshot", text = "Hacker News", detail = "tab: 2\nurl: https://news.ycombinator.com/\n\n→ 214 nodes, 30 links" })
		end)
		local category = needsApproval(text)
		after(1100, function()
			if category then
				setStatus("waiting")
				edit(function(chat)
					chat.pending = table.clone(APPROVALS[category])
				end)
				pendingAfter = function(allowed: boolean)
					if allowed then
						local row = APPROVALS[category].rows[1]
						addMessage({ role = "tool", tool = "Bash", text = row.value, detail = "$ " .. row.value .. "\n(done)" })
						stream("Done. Anything else?", function()
							setStatus("idle")
						end)
					else
						addMessage({ role = "error", text = "You denied: " .. APPROVALS[category].headline })
						setStatus("idle")
					end
				end
			else
				stream(REPLY, function()
					setStatus("idle")
				end)
			end
		end)
	end

	mock.stop_agent = function()
		cancelAll()
		pendingAfter = nil
		edit(function(chat)
			for _, m in chat.messages do
				m.streaming = false
			end
			chat.pending = nil
			chat.status = "idle"
		end)
	end

	mock.answer_approval = function(arg: { id: string, allow: boolean, remember: string? })
		local chat = H.chat:peek()
		if not chat or not chat.pending or chat.pending.id ~= arg.id then
			return
		end
		edit(function(c)
			c.pending = nil
			c.status = "working"
		end)
		local next = pendingAfter
		pendingAfter = nil
		if next then
			after(300, function()
				next(arg.allow)
			end)
		else
			ui.after(300, function()
				setStatus("idle")
			end)
		end
	end

	-- ── Chats ───────────────────────────────────────────────────────────────────────────────────────────────────
	local nextChat = 8
	local nextFolder: string? = nil
	mock.toggle_panel = function()
		H.panel:set(not H.panel:peek())
	end
	mock.new_chat = function(arg: { agent: string, cwd: string? })
		cancelAll()
		local current = H.chat:peek()
		if current then
			store(current)
		end
		nextChat += 1
		local chat: Chat = {
			id = nextChat, title = "New chat", agent = arg.agent, cwd = arg.cwd or nextFolder or "~/Kite",
			status = "idle", messages = {}, pending = nil,
		}
		nextFolder = nil
		store(chat)
		H.chat:set(chat)
		H.chats:update(function(list)
			table.insert(list, 1, { id = chat.id, title = chat.title, agent = chat.agent, updated = os.time() })
		end)
		H.panel:set(true)
	end
	mock.open_chat = function(id: number)
		cancelAll()
		local current = H.chat:peek()
		if current then
			store(current)
		end
		local chat = chats[tostring(id)]
		if not chat then
			for _, c in H.chats:peek() do
				if c.id == id then
					chat = { id = id, title = c.title, agent = c.agent, cwd = "~/Kite", status = "idle", pending = nil,
						messages = { { id = 1, role = "user", text = c.title } } }
				end
			end
		end
		if chat then
			H.chat:set(chat)
			H.panel:set(true)
		end
	end
	local FOLDERS = { "~/Projects/kite", "~/Documents/Research", "~/Downloads", "~/Projects/notes" }
	local folderAt = 0
	mock.pick_folder = function()
		folderAt = folderAt % #FOLDERS + 1
		local folder = FOLDERS[folderAt]
		if H.chat:peek() then
			edit(function(chat)
				chat.cwd = folder
			end)
		else
			nextFolder = folder
		end
	end

	-- ── Settings ────────────────────────────────────────────────────────────────────────────────────────────────
	mock.save_provider = function(p: { name: string, base_url: string, model: string, api_key: string? })
		H.providers:update(function(list)
			for _, existing in list do
				if existing.name == p.name then
					existing.base_url, existing.model = p.base_url, p.model
					existing.has_key = existing.has_key or (p.api_key ~= nil and p.api_key ~= "")
					return
				end
			end
			table.insert(list, { name = p.name, base_url = p.base_url, model = p.model, has_key = p.api_key ~= nil and p.api_key ~= "" })
		end)
	end
	mock.remove_provider = function(name: string)
		H.providers:update(function(list)
			for i, p in list do
				if p.name == name then
					table.remove(list, i)
					return
				end
			end
		end)
	end
	mock.set_write_in_project = function(v: string)
		H.write_in_project:set(v)
	end
	mock.set_model = function(model: string?)
		edit(function(chat)
			chat.model = model
		end)
	end
	local notices = 0
	mock.import_browser = function(arg: { from: string })
		ui.after(600, function()
			notices += 1
			H.notice:set({ id = notices, text = "Imported 214 bookmarks and 8,412 history entries from " .. arg.from, kind = "success" })
		end)
	end

	-- ── Omnibox suggestions ─────────────────────────────────────────────────────────────────────────────────────
	local LIBRARY = {
		{ title = "GitHub", url = "https://github.com/", kind = "bookmark" },
		{ title = "anthropics/claude-code: Claude Code", url = "https://github.com/anthropics/claude-code", kind = "history" },
		{ title = "Hacker News", url = "https://news.ycombinator.com/", kind = "bookmark" },
		{ title = "Rust Documentation", url = "https://doc.rust-lang.org/", kind = "history" },
		{ title = "Kite — a light AI browser", url = "https://kite.dev/", kind = "history" },
		{ title = "Google Flights", url = "https://www.google.com/travel/flights", kind = "history" },
	}
	mock.suggest = function(text: string)
		local found = {}
		local t = string.lower(text)
		if t ~= "" then
			for _, s in LIBRARY do
				if string.find(string.lower(s.title .. " " .. s.url), t, 1, true) then
					table.insert(found, table.clone(s))
				end
			end
		end
		H.suggestions:set(found)
	end

	-- ── Agent UX (contract "Agent UX") ──────────────────────────────────────────────────────────────────────────
	local DAY = 86400
	H.automations:set({
		{ id = 1, name = "Morning news", prompt = "Summarize the top 5 Hacker News stories.", agent = "claude-code", cwd = nil,
			schedule = "daily 08:00", enabled = true, proposed = false, next_run = now + DAY, last_run = now - 3600,
			last_status = "done", last_chat = 3 },
		{ id = 2, name = "Price watch", prompt = "Check the price of the Sony WH-1000XM6 on Tokopedia.", agent = "codex",
			cwd = "~/Projects/notes", schedule = "every 6 hours", enabled = false, proposed = false, next_run = nil,
			last_run = nil, last_status = nil, last_chat = nil },
	})
	H.mcp_servers:set({
		{ name = "github", command = "npx -y @modelcontextprotocol/server-github", url = "", env_keys = { "GITHUB_TOKEN" } },
	})
	H.skills:set({
		{ name = "kite-browser", description = "How to use Kite's browser and memory tools.", enabled = true, builtin = true },
		{ name = "site-gmail", description = "Site knowledge for Gmail (mail.google.com).", enabled = true, builtin = true },
		{ name = "site-amazon", description = "Site knowledge for Amazon.", enabled = false, builtin = true },
	})
	local memories = {
		{ id = 2, text = "Reports go in ~/Reports.", tags = "files", created = now - DAY },
		{ id = 1, text = "The user prefers window seats.", tags = "travel", created = now - 9 * DAY },
	}
	H.memory:set({ query = "", entries = table.clone(memories) })

	mock.take_over = function()
		mock.stop_agent()
		edit(function(chat)
			chat.taken_over = true
		end)
	end
	mock.hand_back = function(note: string?)
		edit(function(chat)
			chat.taken_over = false
		end)
		mock.send_message(if note and note ~= "" then "I took over the browser and did: " .. note else "I'm handing the browser back.")
	end
	mock.summarize_page = function()
		local tab = H.active()
		local base = { tab = if tab then tab.id else 0, url = if tab then tab.url else "", title = if tab then tab.title else "" }
		H.page_summary:set({ tab = base.tab, url = base.url, title = base.title, status = "working", text = "" })
		H.panel:set(true)
		ui.after(900, function()
			H.page_summary:set({ tab = base.tab, url = base.url, title = base.title, status = "done",
				text = "- A news aggregator for tech and startups\n- Top story: a new Rust release\n\nYou can read, vote and comment." })
		end)
	end
	mock.ask_about_page = function(q: string)
		H.panel:set(true)
		mock.send_message("About the active tab: " .. q)
	end
	local function findAutomation(id: number, fn: (a: any) -> ())
		H.automations:update(function(list)
			for _, a in list do
				if a.id == id then
					fn(a)
				end
			end
		end)
	end
	mock.create_automation = function(arg: any)
		H.automations:update(function(list)
			local id = 1
			for _, a in list do
				id = math.max(id, a.id + 1)
			end
			table.insert(list, { id = id, name = arg.name, prompt = arg.prompt, agent = arg.agent or "claude-code", cwd = arg.cwd,
				schedule = arg.schedule, enabled = arg.enabled ~= false, proposed = false, next_run = now + 3600 })
		end)
	end
	mock.update_automation = function(arg: any)
		findAutomation(arg.id, function(a)
			for k, v in arg do
				a[k] = v
			end
		end)
	end
	mock.pause_automation = function(arg: { id: number, paused: boolean })
		findAutomation(arg.id, function(a)
			a.enabled = not arg.paused
		end)
	end
	mock.run_automation_now = function(id: number)
		findAutomation(id, function(a)
			a.last_status, a.last_run = "running", os.time()
		end)
		ui.after(1500, function()
			findAutomation(id, function(a)
				a.last_status = "done"
			end)
		end)
	end
	mock.delete_automation = function(id: number)
		H.automations:update(function(list)
			for i, a in list do
				if a.id == id then
					table.remove(list, i)
					return
				end
			end
		end)
	end
	mock.confirm_automation = function(id: number)
		findAutomation(id, function(a)
			a.proposed, a.enabled = false, true
		end)
	end
	mock.save_mcp_server = function(arg: any)
		mock.remove_mcp_server(arg.name)
		local keys = {}
		for k in arg.env or {} do
			table.insert(keys, k)
		end
		H.mcp_servers:update(function(list)
			table.insert(list, { name = arg.name, command = arg.command or "", url = arg.url or "", env_keys = keys })
		end)
	end
	mock.remove_mcp_server = function(name: string)
		H.mcp_servers:update(function(list)
			for i, m in list do
				if m.name == name then
					table.remove(list, i)
					return
				end
			end
		end)
	end
	mock.set_skill_enabled = function(arg: { name: string, enabled: boolean })
		H.skills:update(function(list)
			for _, sk in list do
				if sk.name == arg.name then
					sk.enabled = arg.enabled
				end
			end
		end)
	end
	local function showMemory(q: string)
		local found = {}
		for _, m in memories do
			if q == "" or string.find(string.lower(m.text .. " " .. m.tags), string.lower(q), 1, true) then
				table.insert(found, table.clone(m))
			end
		end
		H.memory:set({ query = q, entries = found })
	end
	mock.memory_list = function(q: string?)
		showMemory(q or "")
	end
	mock.memory_add = function(arg: { text: string, tags: string? })
		table.insert(memories, 1, { id = #memories + 10, text = arg.text, tags = arg.tags or "", created = os.time() })
		showMemory(H.memory:peek().query)
	end
	mock.memory_edit = function(arg: { id: number, text: string, tags: string })
		for _, m in memories do
			if m.id == arg.id then
				m.text, m.tags = arg.text, arg.tags
			end
		end
		showMemory(H.memory:peek().query)
	end
	mock.memory_delete = function(id: number)
		for i, m in memories do
			if m.id == id then
				table.remove(memories, i)
				break
			end
		end
		showMemory(H.memory:peek().query)
	end
	mock.set_ai_enabled = function(on: boolean)
		H.ai_enabled:set(on)
		if not on then
			mock.stop_agent()
			H.panel:set(false)
		end
	end

	-- ── Scenarios (gallery, snapshots) ──────────────────────────────────────────────────────────────────────────
	function mock.scenario(name: string)
		cancelAll()
		pendingAfter = nil
		local base: Chat = {
			id = 7, title = "Summarize the Q3 report", agent = "claude-code", cwd = "~/Projects/notes", status = "idle",
			messages = sampleMessages(), pending = nil,
		}
		if name == "empty" then
			base.title, base.messages = "New chat", {}
		elseif name == "streaming" then
			base.status = "working"
			local last = base.messages[#base.messages]
			last.text = string.sub(REPORT, 1, 210)
			last.streaming = true
		elseif name == "rich" then
			table.insert(base.messages, { id = 6, role = "user", text = "Only the ones under $300", steer = true })
			table.insert(base.messages, { id = 7, role = "assistant", text = "", blocks = {
				{ kind = "products", data = { items = {
					{ title = "Sony WH-1000XM5", url = "https://www.amazon.com/dp/B09XS7JWHH", price = "$279", rating = "4.6" },
					{ title = "Bose QuietComfort 45", url = "https://www.amazon.com/dp/B098FKXT8L", price = "$199", rating = "4.5" },
				} } },
			} })
			local tex = "The area is $\\pi r^2$, and $$\\sum_{i=1}^n i = \\frac{n(n+1)}{2}$$"
			table.insert(base.messages, { id = 8, role = "assistant", text = tex,
				math = { { start = 13, stop = 21, display = false }, { start = 28, stop = #tex, display = true } } })
		elseif name == "taken_over" then
			base.taken_over = true
		elseif name == "error" then
			base.status = "error"
			table.insert(base.messages, { id = 6, role = "error", text = "Claude Code exited: rate limit reached. Try again in 4 minutes." })
		elseif string.sub(name, 1, 9) == "approval:" then
			local category = string.sub(name, 10)
			base.status = "waiting"
			base.pending = table.clone(APPROVALS[category])
			table.remove(base.messages)
			table.insert(base.messages, { id = 5, role = "assistant", text = "I need your OK for the next step." })
		end
		H.chat:set(base)
		H.panel:set(true)
	end

	return mock
end
