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
				space = H.space:peek(), pinned = false, folder = nil, visible = true, folded = false, used = os.time(), preview = nil,
			} :: any)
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

	-- ── Spaces, pins, folders, archive, split, peek, switcher (contract: feat/tabs) ─────────────────────────────────
	H.spaces:set({
		{ id = 1, name = "Personal", icon = "home", color = "blue" },
		{ id = 2, name = "Work", icon = "briefcase", color = "green" },
	})
	H.space:set(1)
	H.folders:set({
		{ id = 10, name = "Daily", space = nil, parent = nil, color = nil, open = true },
		{ id = 11, name = "Reading", space = 1, parent = nil, color = "orange", open = true },
	})
	H.archive:set({
		{ url = "https://www.rust-lang.org/", title = "Rust Programming Language", closed = now - 3600 },
		{ url = "https://lobste.rs/", title = "Lobsters", closed = now - 7200 },
	})
	H.tabs:update(function(tabs)
		local t = tabs :: { any }
		if t[1] then
			t[1].pinned, t[1].folder = true, 10
		end
		if t[3] then
			t[3].folder = 11
		end
	end)
	local nextSpace = 3
	local function setVisible()
		local space = H.space:peek()
		H.tabs:update(function(tabs)
			for _, t in tabs :: { any } do
				t.visible = t.pinned or t.space == space
			end
		end)
	end
	local function eachTab(id: number?, f: (any) -> ())
		H.tabs:update(function(tabs)
			for _, t in tabs :: { any } do
				if t.id == id or (id == nil and t.active) then
					f(t)
				end
			end
		end)
	end
	mock.new_space = function(arg: any?)
		local a = arg or {}
		H.spaces:update(function(spaces)
			table.insert(spaces, { id = nextSpace, name = a.name or ("Space " .. nextSpace), icon = a.icon or "circle", color = a.color or "gray" })
		end)
		nextSpace += 1
		mock.switch_space(nextSpace - 1)
	end
	mock.edit_space = function(a: any)
		H.spaces:update(function(spaces)
			for _, s in spaces do
				if s.id == a.id then
					s.name, s.icon, s.color = a.name or s.name, a.icon or s.icon, a.color or s.color
				end
			end
		end)
	end
	mock.delete_space = function(id: number)
		if #H.spaces:peek() < 2 then
			return
		end
		H.spaces:update(function(spaces)
			for i, s in spaces do
				if s.id == id then
					table.remove(spaces, i)
					break
				end
			end
		end)
		mock.switch_space(H.spaces:peek()[1].id)
	end
	mock.switch_space = function(id: number)
		H.space:set(id)
		setVisible()
	end
	mock.space_step = function(step: number)
		local spaces = H.spaces:peek()
		for i, s in spaces do
			if s.id == H.space:peek() then
				mock.switch_space(spaces[(i - 1 + step) % #spaces + 1].id)
				return
			end
		end
	end
	mock.space_index = function(n: number)
		local s = H.spaces:peek()[n]
		if s then
			mock.switch_space(s.id)
		end
	end
	mock.move_to_space = function(a: any)
		eachTab(a.tab, function(t)
			t.space, t.pinned, t.folder = a.space, false, nil
		end)
		setVisible()
	end
	mock.pin_tab = function(a: any?)
		local arg = a or {}
		eachTab(arg.id, function(t)
			if arg.pinned == nil then
				t.pinned = not t.pinned
			else
				t.pinned = arg.pinned
			end
			t.folder = nil
		end)
		setVisible()
	end
	mock.edit_folder = function(a: any)
		H.folders:update(function(folders)
			for _, f in folders do
				if f.id == a.id then
					f.name = a.name or f.name
					if a.open ~= nil then
						f.open = a.open
					end
					if a.color == false then
						f.color = nil
					elseif a.color then
						f.color = a.color
					end
				end
			end
		end)
	end
	mock.move_to_folder = function(a: any)
		eachTab(a.tab, function(t)
			t.folder = a.folder
			for _, f in H.folders:peek() do
				if f.id == a.folder then
					t.pinned = f.space == nil
				end
			end
		end)
	end
	mock.restore_archived = function(index: number)
		local a = H.archive:peek()[index + 1]
		if a then
			H.archive:update(function(list)
				table.remove(list, index + 1)
			end)
			openTab(a.url, a.title)
		end
	end
	mock.clear_archive = function()
		H.archive:set({})
	end
	mock.set_archive_hours = function(hours: number)
		H.archive_hours:set(hours)
	end
	mock.close_peek = function()
		H.peek:set(nil)
	end
	mock.open_peek = function(url: string)
		H.peek:set({ id = 999, url = url, title = url, loading = false })
	end
	mock.peek_to_tab = function()
		local p = H.peek:peek()
		H.peek:set(nil)
		if p then
			openTab(p.url, p.title)
		end
	end
	mock.close_split = function()
		H.split:set({ tabs = {}, ratios = {}, shown = false, gap = 6 })
	end
	mock.switcher_cancel = function()
		H.switcher:set(nil)
	end
	mock.switcher_pick = function(id: number)
		H.switcher:set(nil)
		mock.select_tab(id)
	end
	-- What needs the real tab model or an agent does nothing here.
	for _, name in { "new_folder", "delete_folder", "move_tab", "split_tabs", "set_divider", "switch_tab", "switch_tab_back", "tidy_tabs" } do
		mock[name] = function() end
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
