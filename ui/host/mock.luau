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

	-- Rust registers these when live. A headless host has no font registry;
	-- allow its system fallback, but surface missing or broken assets.
	for _, name in { "Urbanist-Regular.ttf", "Urbanist-Medium.ttf", "Urbanist-SemiBold.ttf" } do
		ui.load_font("assets/fonts/" .. name):after(nil, function(err)
			if not string.find(err.message, "no fonts are added here", 1, true) then
				error(err.message)
			end
		end)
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
				id = nextTab, title = title or url or "New Tab", url = url or "about:blank", favicon = nil,
				loading = false, progress = 1, active = true, can_back = false, can_forward = false,
				sleeping = false, screenshot = nil,
				space = H.space:peek(), pinned = false, folder = nil, visible = true, folded = false, used = os.time(), preview = nil,
			} :: any)
		end)
	end
	mock.new_tab = openTab
	mock.open_bookmark = function(a: any)
		openTab(a.url)
	end
	-- Out of the split, which closes with one tab left.
	mock.unsplit_tab = function(id: number)
		local rest = {}
		for _, t in H.split:peek().tabs do
			if t ~= id then
				table.insert(rest, t)
			end
		end
		if #rest < 2 then
			H.split:set({ tabs = {}, ratios = {}, shown = false, gap = 6 })
		elseif #rest < #H.split:peek().tabs then
			local ratios = table.create(#rest, 1 / #rest)
			H.split:set({ tabs = rest, ratios = ratios, shown = H.split:peek().shown, gap = 6 })
		end
	end
	mock.close_tab = function(id: number?)
		for _, t in H.tabs:peek() do
			if t.id == id or (id == nil and t.active) then
				mock.unsplit_tab(t.id)
				-- A pinned tab only unloads; the focus goes to a tab of the space.
				if (t :: any).pinned then
					H.tabs:update(function(tabs)
						local next = nil
						for _, o in tabs :: { any } do
							if o.id == t.id then
								o.sleeping, o.screenshot = true, nil
							elseif not o.pinned and o.visible ~= false and next == nil then
								next = o
							end
						end
						if t.active and next then
							for _, o in tabs do
								o.active = o == next
							end
						end
					end)
					return
				end
			end
		end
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
	-- Names and versions as Rust publishes them: `--version`'s first line, raw.
	H.agents:set({
		{ id = "claude-code", name = "Claude Code", version = "2.1.337 (Claude Code)", signed_in = true, kind = "claude", models = {
			{ id = "claude-fable-5-2", name = "Fable 5.2" },
			{ id = "claude-opus-5-5", name = "Opus 5.5" },
			{ id = "claude-sonnet-5-5", name = "Sonnet 5.5" },
			{ id = "claude-haiku-5-5", name = "Haiku 5.5" },
		} },
		{ id = "codex", name = "Codex", version = "codex-cli 0.171.0", signed_in = true, kind = "codex", models = {
			{ id = "gpt-5-codex", name = "GPT-5 Codex" },
			{ id = "gpt-5", name = "GPT-5" },
			{ id = "gpt-5-mini", name = "GPT-5 Mini" },
		} },
		{ id = "acp:agy", name = "agy", version = "1.5.25", signed_in = true, kind = "acp", models = {
			{ id = "gemini-4-hydrogen-high", name = "Gemini 4 Hydrogen (High)" },
			{ id = "gemini-4-hydrogen-xhigh", name = "Gemini 4 Hydrogen (XHigh)" },
			{ id = "gemini-4-hydrogen-medium", name = "Gemini 4 Hydrogen (Medium)" },
			{ id = "gemini-4-hydrogen-low", name = "Gemini 4 Hydrogen (Low)" },
		} },
		{ id = "acp:opencode", name = "opencode", version = "1.0.14", signed_in = true, kind = "acp", models = {} },
		{ id = "acp:kimi", name = "kimi", version = "kimi, version 1.5", signed_in = true, kind = "acp", models = {} },
		{ id = "acp:gemini", name = "gemini", version = "0.9.1", signed_in = false, kind = "acp", models = {} },
		{ id = "openai:OpenRouter", name = "OpenRouter", version = "anthropic/claude-sonnet-4.5", signed_in = true, kind = "openai", models = { { id = "anthropic/claude-sonnet-4.5", name = "anthropic/claude-sonnet-4.5" } } },
	})
	H.providers:set({
		{ name = "OpenRouter", base_url = "https://openrouter.ai/api/v1", model = "anthropic/claude-sonnet-4.5", has_key = true },
		{ name = "Ollama", base_url = "http://localhost:11434/v1", model = "qwen3:14b", has_key = false },
	})
	H.mcp:set({ port = 47615, running = true })
	H.write_in_project:set("allow")
	H.browsers:set({
		{ id = "chrome", name = "Chrome", cookies = true }, { id = "arc", name = "Arc", cookies = true },
		{ id = "aside", name = "Aside", cookies = true }, { id = "safari", name = "Safari", cookies = false },
		{ id = "brave", name = "Brave", cookies = true }, { id = "firefox", name = "Firefox", cookies = false },
	})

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
		{ id = 6, title = "Compare flight prices to Lisbon", agent = "codex", updated = now - 3600 * 3, origin = "CLI" },
		{ id = 5, title = "Fix the flaky login test", agent = "claude-code", updated = now - 86400 },
		{ id = 4, title = "Draft a reply to Maya about the offsite", agent = "acp:opencode", updated = now - 86400 * 2 },
		{ id = 3, title = "Clean up ~/Downloads", agent = "acp:kimi", updated = now - 86400 * 6 },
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
			rows = { { label = "Command", value = "npm install --save-dev vitest", key = "command" }, { label = "In", value = "~/Projects/web" } } },
		shell_destructive = { id = "a-shd", category = "shell_destructive", headline = "Run a destructive command", rememberable = false,
			bin = true, rows = { { label = "Command", value = "rm -rf old-builds", key = "command" }, { label = "In", value = "~/Downloads" } } },
		send = { id = "a-send", category = "send", headline = "Send an email", rememberable = false,
			rows = { { label = "To", value = "maya@studio.co" }, { label = "Subject", value = "Re: Offsite in April" }, { label = "From", value = "Gmail · me@hey.com" } } },
		pay = { id = "a-pay", category = "pay", headline = "Pay on amazon.com", rememberable = false,
			rows = { { label = "Amount", value = "$48.20" }, { label = "Merchant", value = "Amazon.com" }, { label = "Card", value = "Visa ···· 4242" } } },
		card = { id = "a-card", category = "pay", headline = "Pay with Card for Oracle Cloud?", rememberable = true,
			rows = { { label = "Agent", value = "claude-code" }, { label = "Site", value = "https://www.oracle.com" },
				{ label = "Card", value = "Visa •••• 4242" }, { label = "Expires", value = "12/26" } } },
		signin = { id = "a-signin", category = "signin", headline = "Sign in to github.com", rememberable = true,
			rows = { { label = "Site", value = "github.com" }, { label = "Account", value = "me@hey.com" } } },
		click = { id = "a-click", category = "send", headline = "Send", rememberable = false, target = "Post reply",
			rows = { { label = "URL", value = "https://x.com/home" }, { label = "Element", value = "Post reply" },
				{ label = "Text", value = "Congrats on the launch!", key = "text" } } },
		click_preview = { id = "a-clickp", category = "send", headline = "Click “Post reply” on x.com", rememberable = false,
			preview = "host:preview_a-clickp", target = "button “Post reply”",
			rows = { { label = "Site", value = "x.com/home" }, { label = "Text", value = "Congrats on the launch! The design looks great.", key = "text" } } },
		read_outside = { id = "a-ro", category = "read_outside", headline = "Read a file outside the project", rememberable = true,
			rows = { { label = "File", value = "~/Documents/contracts/lease-2026.pdf" } } },
		write_config = { id = "a-wc", category = "write_config", headline = "Change your shell settings", rememberable = false,
			rows = { { label = "File", value = "~/.zshrc" }, { label = "Add", value = "alias k=\"kite\"", key = "content" } } },
		script = { id = "a-script", category = "script", headline = "Run JavaScript on mail.google.com", rememberable = true,
			rows = { { label = "Site", value = "mail.google.com" }, { label = "Script", value = "document.querySelectorAll('tr.zA').length", key = "script" } } },
		request = { id = "a-req", category = "request", headline = "Call an API", rememberable = true,
			rows = { { label = "Request", value = "POST https://api.linear.app/graphql" }, { label = "Tool", value = "linear · create_issue" } } },
		tasks = { id = "a-tasks", category = "tasks", headline = "Let Claude Code run tasks in Kite?", rememberable = false,
			rows = { { label = "Agent", value = "Claude Code" }, { label = "Tool", value = "run_task" },
				{ label = "task", value = "Find the cheapest flight to Lisbon in March" } } },
		kite_settings = { id = "a-ks", category = "kite_settings", headline = "Add a provider to Kite", rememberable = false,
			rows = { { label = "Provider", value = "OpenRouter" }, { label = "Model", value = "anthropic/claude-sonnet-4.5", key = "model" } } },
		upload = { id = "a-up", category = "upload", headline = "Upload files to a site", rememberable = true,
			rows = { { label = "URL", value = "https://drive.example.com/upload" }, { label = "Path", value = "~/Kite/report.pdf" } } },
		submit_new_site = { id = "a-new", category = "submit_new_site", headline = "Submit a form on a site you never visited", rememberable = true,
			rows = { { label = "URL", value = "https://signup.newshop.example/join" }, { label = "Element", value = "Continue" } } },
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

	mock.send_message = function(arg: any)
		-- A string, or { text, context } with what went with it (contract: Composer context).
		local text: string = if type(arg) == "table" then arg.text else arg
		local context = nil
		if type(arg) == "table" then
			context = {}
			for _, a in arg.context do
				table.insert(context, { kind = a.kind, title = a.title })
			end
		end
		if H.chat:peek() == nil then
			mock.new_chat({ agent = "claude-code" })
		end
		-- While the agent works the message steers the run (contract: Message.steer).
		if H.status() == "working" then
			addMessage({ role = "user", text = text, steer = true, context = context })
			return
		end
		cancelAll()
		addMessage({ role = "user", text = text, context = context })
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
	mock.set_permission_mode = function(v: string)
		H.permission_mode:set(if v == "full" then "full" else "guard")
	end
	mock.hold_pages = function() end
	mock.toggle_sidebar = function()
		H.sidebar:set(not H.sidebar:peek())
	end
	mock.set_model = function(model: string?)
		edit(function(chat)
			chat.model = model
			chat.model_used = model
		end)
	end
	local notices = 0
	mock.import_browser = function(arg: { from: string })
		ui.after(600, function()
			notices += 1
			H.notice:set({ id = notices, text = "Imported 214 bookmarks and 8,412 history entries from " .. arg.from, kind = "success" })
		end)
	end

	-- ── Safety, Bin, appearance, dictation ──────────────────────────────────────────────────────────────────────
	local CHECKS = { "read_outside", "write_in_project", "write_outside", "write_config", "shell", "shell_destructive",
		"send", "pay", "signin", "browse", "script", "request", "upload", "submit_new_site", "kite_settings" }
	local checks = {}
	for _, c in CHECKS do
		table.insert(checks, {
			category = c,
			check = if c == "browse" or c == "write_in_project" then "never" else "always",
			warn = c == "pay" or c == "shell_destructive" or c == "write_config",
		})
	end
	H.checks:set(checks)
	mock.set_check = function(arg: { category: string, check: string })
		H.checks:update(function(list)
			for _, c in list do
				if c.category == arg.category then
					c.check = arg.check
				end
			end
		end)
	end
	H.bin:set({
		{ id = "2026-12-04/1796400000-0-old-builds", name = "old-builds", original = "~/Downloads/old-builds", deleted_at = now - 3600 },
		{ id = "2026-11-20/1795200000-1-draft.md", name = "draft.md", original = "~/Projects/notes/draft.md", deleted_at = now - 15 * 86400 },
	})
	mock.bin_refresh = function() end
	mock.bin_restore = function(id: string)
		H.bin:update(function(list)
			for i, item in list do
				if item.id == id then
					table.remove(list, i)
					return
				end
			end
		end)
	end
	mock.bin_empty = function()
		H.bin:set({})
	end
	mock.set_show_click_target = function(on: boolean)
		H.show_click_target:set(on)
	end
	mock.set_appearance = function(arg: { [string]: any })
		H.appearance:update(function(a)
			for k, v in arg do
				a[k] = v
			end
		end)
	end
	-- Settings › General's browser prefs (`kite.browser`).
	mock.set_browser_prefs = function(arg: { [string]: any })
		H.browser:patch(arg)
	end
	mock.choose_download_folder = function()
		H.browser:set_key("download_dir", "/Users/you/Desktop/Downloads")
	end
	mock.open_downloads_folder = function() end
	local PRESETS = { "kite", "arc", "chrome", "safari" }
	local function presetKeys(p: string): { [string]: string }
		local keys = { new_tab = "cmd+t", close_tab = "cmd+w", focus_omnibox = "cmd+l", reload = "cmd+r", back = "cmd+[",
			forward = "cmd+]", toggle_panel = "cmd+e", new_chat = "cmd+shift+e", toggle_sidebar = "cmd+s" }
		if p ~= "kite" then
			keys.toggle_panel = "cmd+shift+a"
		end
		if p == "arc" then
			keys.new_chat = "cmd+option+n"
		elseif p == "chrome" then
			keys.toggle_sidebar = "cmd+option+s"
		elseif p == "safari" then
			keys.toggle_sidebar = "cmd+shift+l"
		end
		return keys
	end
	H.shortcuts:set({ preset = "kite", presets = PRESETS, keys = presetKeys("kite") })
	mock.set_shortcut_preset = function(p: string)
		H.shortcuts:set({ preset = p, presets = PRESETS, keys = presetKeys(p) })
	end
	mock.import_cookies = function(arg: { from: string })
		ui.after(600, function()
			notices += 1
			H.notice:set({ id = notices, text = "Imported 1,284 cookies from " .. arg.from .. ": sites stay signed in", kind = "success" })
		end)
	end
	local SPOKEN = "Find me a window seat on the Friday flight to Lisbon"
	local stopListening: (() -> ())? = nil
	local dictationTarget = "composer"
	mock.dictation_start = function(arg: any?)
		local at = 0
		dictationTarget = if arg and arg.target then arg.target else "composer"
		H.dictation:set({ state = "listening", text = "", final = false, error = nil, target = dictationTarget })
		stopListening = ui.every(120, function()
			at = math.min(#SPOKEN, at + 6)
			H.dictation:set({ state = "listening", text = string.sub(SPOKEN, 1, at), final = false, error = nil, target = dictationTarget })
		end)
	end
	mock.dictation_stop = function()
		if stopListening then
			stopListening()
			stopListening = nil
		end
		H.dictation:set({ state = "idle", text = SPOKEN, final = true, error = nil, target = dictationTarget })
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

	-- ── Pages: ad blocking, boosts, downloads, dialogs, zoom, private tabs ─────────────────────────────────────────
	local function activeId(): number?
		local t = H.active()
		return if t then t.id else nil
	end
	local function site(url: string): string
		local host = string.match(url, "^%a+://([^/?#]+)") or ""
		return (string.gsub(string.lower(host), "^www%.", ""))
	end
	H.adblock:set({ off = {}, blocked = { { tab = 101, count = 23 } }, rules = 71240 })
	H.boosts:set({ { host = "news.ycombinator.com", css = "body { font-size: 15px }", js = "", enabled = true } })
	H.downloads:set({
		{ id = 2, name = "kite-0.2.dmg", path = "~/Downloads/kite-0.2.dmg", url = "https://kite.dev/kite-0.2.dmg", received = 41e6, total = 96e6, state = "progress" },
		{ id = 1, name = "Q3 report.pdf", path = "~/Downloads/Q3 report.pdf", url = "https://example.com/q3.pdf", received = 2.4e6, total = 2.4e6, state = "done" },
	})
	mock.toggle_adblock = function(host: string?)
		local t = H.active()
		local s = host or (if t then site(t.url) else "")
		H.adblock:update(function(a)
			local i = table.find(a.off, s)
			if i then
				table.remove(a.off, i)
			else
				table.insert(a.off, s)
			end
		end)
	end
	mock.save_boost = function(b: { host: string, css: string, js: string })
		mock.remove_boost(b.host)
		H.boosts:update(function(list)
			table.insert(list, { host = b.host, css = b.css, js = b.js, enabled = true })
		end)
	end
	mock.remove_boost = function(host: string)
		H.boosts:update(function(list)
			for i, b in list do
				if b.host == host then
					table.remove(list, i)
					return
				end
			end
		end)
	end
	mock.toggle_boost = function(host: string)
		H.boosts:update(function(list)
			for _, b in list do
				if b.host == host then
					b.enabled = not b.enabled
				end
			end
		end)
	end
	local function setDownload(id: number, state: string)
		H.downloads:update(function(list)
			for _, d in list do
				if d.id == id then
					d.state = state
				end
			end
		end)
	end
	mock.cancel_download = function(id: number)
		setDownload(id, "canceled")
	end
	mock.open_download = function(_id: number) end
	mock.reveal_download = function(_id: number) end
	mock.clear_downloads = function()
		H.downloads:update(function(list)
			for i = #list, 1, -1 do
				if list[i].state ~= "progress" then
					table.remove(list, i)
				end
			end
		end)
	end
	mock.respond_dialog = function(arg: { tab: number, accept: boolean, text: string?, password: string? })
		H.dialogs:update(function(list)
			for i, d in list do
				if d.tab == arg.tab then
					table.remove(list, i)
					return
				end
			end
		end)
	end
	-- A sample dialog on the active tab (gallery: `H.mock.dialog("confirm")`).
	function mock.dialog(kind: string)
		local id = activeId()
		if id then
			H.dialogs:set({ { tab = id, kind = kind, message = "Leave this page? Changes you made may not be saved.", default = "", url = "https://example.com/" } })
		end
	end
	local STEPS = { 25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500 }
	local APP_STEPS = { 67, 75, 80, 90, 100, 110, 125, 150, 175, 200 }
	-- The step after `now` in `steps`: in (1), out (-1), or 100 (0); the last one at either end.
	local function nextStep(steps: { number }, now: number, dir: number): number
		if dir > 0 then
			for _, p in steps do
				if p > now then
					return p
				end
			end
			return now
		elseif dir < 0 then
			for i = #steps, 1, -1 do
				if steps[i] < now then
					return steps[i]
				end
			end
			return now
		end
		return 100
	end
	local function pageZoomBy(dir: number)
		local t = H.active()
		if not t then
			return
		end
		local s = site(t.url)
		H.zoom:update(function(z)
			local next = nextStep(STEPS, z.sites[s] or 100, dir)
			z.sites[s] = if next == 100 then nil else next
		end)
	end
	local function appZoomBy(dir: number)
		H.zoom:set_key("ui", nextStep(APP_STEPS, math.round(H.zoom:peek().ui * 100), dir) / 100)
	end
	mock.zoom_in = function()
		appZoomBy(1)
	end
	mock.zoom_out = function()
		appZoomBy(-1)
	end
	mock.zoom_reset = function()
		appZoomBy(0)
	end
	mock.page_zoom_in = function()
		pageZoomBy(1)
	end
	mock.page_zoom_out = function()
		pageZoomBy(-1)
	end
	mock.page_zoom_reset = function()
		pageZoomBy(0)
	end
	mock.set_ui_zoom = function(z: number)
		H.zoom:set_key("ui", math.clamp(z, 0.67, 2))
	end
	mock.new_private_tab = function(url: string?)
		openTab(url, "Private tab")
		H.private:update(function(p)
			table.insert(p.tabs, nextTab)
		end)
	end
	mock.unlock_private = function()
		H.private:update(function(p)
			p.locked = false
		end)
	end
	-- ── Spaces, pins, folders, archive, split, peek, switcher (contract: feat/tabs) ─────────────────────────────────
	H.spaces:set({
		{ id = 1, name = "Personal", icon = "home", color = "blue" },
		{ id = 2, name = "Work", icon = "briefcase", color = "green" },
	})
	H.space:set(1)
	H.folders:set({
		{ id = 10, name = "Daily", space = 1, pinned = true, parent = nil, color = nil, open = true },
		{ id = 11, name = "Reading", space = 1, pinned = false, parent = nil, color = "orange", open = true },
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
				t.visible = t.space == space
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
					t.pinned = f.pinned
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
	for _, name in { "new_folder", "delete_folder", "move_tab", "move_folder", "quit", "split_tabs", "split_beside", "split_preview", "split_new_tab", "set_divider", "switch_tab", "switch_tab_back", "tidy_tabs" } do
		mock[name] = function() end
	end
	-- ── Agent UX (contract "Agent UX") ──────────────────────────────────────────────────────────────────────────
	local DAY = 86400
	H.automations:set({
		{ id = 1, name = "Morning news", prompt = "Summarize the top 5 Hacker News stories.", agent = "claude-code", cwd = nil,
			schedule = "daily 08:00", enabled = true, proposed = false, next_run = now + DAY, last_run = now - 3600,
			last_status = "done", last_chat = 3 },
		{ id = 2, name = "Price watch", prompt = "Check the price of the Sony WH-1000XM6 on Tokopedia.", agent = "codex",
			cwd = "~/Projects/notes", schedule = "every 6 hours", enabled = false, proposed = false, next_run = nil,
			last_run = nil, last_status = nil, last_chat = nil,
			trigger = { kind = "page_change", url = "https://www.tokopedia.com/sony/wh-1000xm6", selector = ".price", login = false },
			trigger_state = "9f2c41d07ab3e815" },
		{ id = 3, name = "Weekend plan", prompt = "Suggest three things to do this weekend in Jakarta.", agent = "claude-code",
			cwd = nil, schedule = "every 2 hours", enabled = true, proposed = false, next_run = now + 3600,
			trigger = { kind = "check", prompt = "Is it Friday after 17:00?" }, trigger_state = "no" },
	})
	H.mcp_servers:set({
		{ name = "github", command = "npx -y @modelcontextprotocol/server-github", url = "", env_keys = { "GITHUB_TOKEN" } },
	})
	H.skills:set({
		{ name = "kite-browser", description = "How to use Kite's browser and memory tools.", enabled = true, builtin = true },
		{ name = "site-gmail", description = "Site knowledge for Gmail (mail.google.com).", enabled = true, builtin = true },
		{ name = "site-amazon", description = "Site knowledge for Amazon.", enabled = false, builtin = true },
	})
	-- Memory: Markdown files (path → text), newest change first.
	local memoryFiles: { [string]: string } = {
		["MEMORY.md"] = "# Memory\n\n## About\n- Lives in Lisbon, works on Kite (projects/kite.md).\n\n## Preferences\n- Aisle seats, direct flights (preferences.md).\n- Reports go in ~/Reports.\n\n## People\n- Ana: designer, reviews the weekly report (people/ana.md).\n",
		["preferences.md"] = "- Prefers aisle seats on short flights.\n- Reports go in ~/Reports.\n- Writes in British English.\n",
		["people/ana.md"] = "# Ana\n\n## Work\nDesigner at Acme. Reviews the weekly report on Fridays.\n",
		["projects/kite.md"] = "# Kite\n\nAn AI browser in Rust and Luau.\n\n## Decisions\n- Memory is Markdown files, SQLite only indexes them.\n",
		["sites/github.com.md"] = "- Signs in with SSO.\n- Work repositories live under the acme organisation.\n",
		["episodic/2026-12-04.md"] = "- Compared three flights to Berlin; booked none.\n",
		["episodic/2026-12-05.md"] = "- Summarised the Q3 report into ~/Reports/q3.md.\n- Booked seat 12C to Berlin for 14 Dec.\n",
	}
	local memoryState = { enabled = true, retention = 0, open = nil :: string? }
	local memoryChanges: { any } = {
		{ id = 4, file = "episodic/2026-12-05.md", kind = "edited", at = now - 180, chat = 1, chat_title = "Flights to Berlin",
			removed = {}, added = { "- Booked seat 12C to Berlin for 14 Dec." }, more = 0 },
		{ id = 3, file = "preferences.md", kind = "edited", at = now - 180, chat = 1, chat_title = "Flights to Berlin",
			removed = { "- Prefers window seats." }, added = { "- Prefers aisle seats on short flights." }, more = 0 },
		{ id = 2, file = "people/ana.md", kind = "created", at = now - DAY, chat = 2, chat_title = "Summarise the Q3 report",
			removed = {}, added = { "# Ana", "## Work", "Designer at Acme. Reviews the weekly report on Fridays." }, more = 0 },
		{ id = 1, file = "sites/amazon.de.md", kind = "deleted", at = now - 3 * DAY, removed = { "- Ships to the office address." }, added = {}, more = 0 },
	}
	local function showMemory()
		local files = {}
		for file, text in memoryFiles do
			table.insert(files, { file = file, size = #text, modified = now - (#text % 7) * DAY - 600 })
		end
		table.sort(files, function(x: any, y: any)
			return x.file < y.file
		end)
		local open = memoryState.open
		H.memory:set({
			enabled = memoryState.enabled,
			retention = memoryState.retention,
			files = files,
			open = if open and memoryFiles[open] then { file = open, text = memoryFiles[open] } else nil,
			changes = table.clone(memoryChanges),
		})
	end
	showMemory()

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
	local queued = 0
	mock.queue_message = function(text: string)
		if H.status() ~= "working" then
			mock.send_message(text)
			return
		end
		queued += 1
		edit(function(chat)
			local c = chat :: any
			c.queue = c.queue or {}
			table.insert(c.queue, { id = queued, text = text })
		end)
	end
	mock.unqueue_message = function(id: number)
		edit(function(chat)
			local c = chat :: any
			local kept = {}
			for _, q in c.queue or {} do
				if q.id ~= id then
					table.insert(kept, q)
				end
			end
			c.queue = kept
		end)
	end
	mock.set_notifications = function(on: boolean)
		H.notifications:set(on)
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
				schedule = arg.schedule, enabled = arg.enabled ~= false, proposed = false, next_run = now + 3600,
				trigger = if arg.trigger then arg.trigger else nil })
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
	local function logMemory(file: string, kind: string, removed: { string }, added: { string })
		table.insert(memoryChanges, 1, { id = #memoryChanges + 1, file = file, kind = kind, at = os.time(), removed = removed, added = added, more = 0 })
	end
	mock.memory_open = function(file: string)
		memoryState.open = file
		showMemory()
	end
	mock.memory_save = function(arg: { file: string, text: string })
		logMemory(arg.file, if memoryFiles[arg.file] then "edited" else "created", {}, string.split(arg.text, "\n"))
		memoryFiles[arg.file] = arg.text
		memoryState.open = arg.file
		showMemory()
	end
	mock.memory_delete = function(file: string)
		logMemory(file, "deleted", string.split(memoryFiles[file] or "", "\n"), {})
		memoryFiles[file] = nil
		showMemory()
	end
	mock.memory_revert = function(id: number)
		for _, c in memoryChanges do
			if c.id == id then
				logMemory(c.file, "edited", c.added, c.removed)
			end
		end
		showMemory()
	end
	mock.memory_forget_all = function()
		table.clear(memoryFiles)
		table.clear(memoryChanges)
		memoryState.open = nil
		showMemory()
	end
	mock.set_memory_enabled = function(on: boolean)
		memoryState.enabled = on
		showMemory()
	end
	mock.set_memory_retention = function(days: number)
		memoryState.retention = days
		showMemory()
	end
	-- Context awareness: on in the gallery's "settings:awareness", off in "settings:awareness-off".
	local awareness = {
		enabled = false, paused_until = 0, desktop = false, accessibility = "not_asked", summary = false, retention = 7,
		blocklist = { "bca.co.id", "klikbca.com", "bni.co.id", "bri.co.id", "*mandiri*", "paypal.com", "dashboard.stripe.com",
			"accounts.google.com", "*.bank", "localhost", "127.0.0.1", "0.0.0.0", "[::1]", "*.local" },
		skip_profiles = {}, today = 0, bytes = 0,
	}
	local capturesDeleted = false
	local function showAwareness()
		local some = awareness.enabled and not capturesDeleted
		awareness.today = if some then 48 else 0
		awareness.bytes = if some then 218_400 else 0
		H.awareness:set(table.clone(awareness))
	end
	showAwareness()
	mock.set_awareness = function(on: boolean)
		awareness.enabled = on
		awareness.paused_until = 0
		awareness.desktop = on
		showAwareness()
	end
	mock.pause_awareness = function(secs: number)
		awareness.paused_until = if secs > 0 then os.time() + secs else 0
		showAwareness()
	end
	mock.set_awareness_desktop = function(on: boolean)
		awareness.desktop = on
		showAwareness()
	end
	mock.request_accessibility = function()
		awareness.accessibility = "denied"
		showAwareness()
	end
	mock.open_accessibility_settings = function()
		awareness.accessibility = "granted"
		showAwareness()
	end
	mock.set_awareness_summary = function(on: boolean)
		awareness.summary = on
		showAwareness()
	end
	mock.set_awareness_retention = function(days: number)
		awareness.retention = days
		showAwareness()
	end
	mock.set_awareness_blocklist = function(list: { string })
		awareness.blocklist = list
		showAwareness()
	end
	mock.set_awareness_profile = function(arg: { profile: string, capture: boolean })
		local skip = {}
		for _, p in awareness.skip_profiles do
			if p ~= arg.profile then
				table.insert(skip, p)
			end
		end
		if not arg.capture then
			table.insert(skip, arg.profile)
		end
		awareness.skip_profiles = skip
		showAwareness()
	end
	mock.delete_all_captures = function()
		capturesDeleted = true
		showAwareness()
	end
	mock.set_chat_memory = function(remember: boolean)
		H.chat:update(function(c: any)
			if c then
				c.remember = remember
			end
		end)
	end
	-- The `@` picker: open tabs, a few history pages, memory and project files matching the text.
	local HISTORY = {
		{ "Alfama walking tour · Lisbon Lux", "https://www.lisbonlux.com/lisbon/alfama-walking-tour.html" },
		{ "Rust 1.92 release notes", "https://blog.rust-lang.org/2026/12/04/Rust-1.92.0.html" },
		{ "Kite flying in strong wind — a guide", "https://kiteguide.example.com/strong-wind" },
	}
	local FILES = { "notes/q3-report.md", "notes/hiring.csv", "src/composer.rs", "README.md", "flights.csv" }
	mock.mention_search = function(q: string)
		local items = {}
		local function hit(s: string): boolean
			return string.find(string.lower(s), string.lower(q), 1, true) ~= nil
		end
		for _, t in H.tabs:peek() do
			if #items < 5 and hit(t.title .. " " .. t.url) and not table.find(H.private:peek().tabs, t.id) then
				table.insert(items, { kind = "tab", ref = tostring(t.id), title = t.title, detail = string.match(t.url, "^%a+://([^/?#]+)") })
			end
		end
		for _, h in HISTORY do
			if hit(h[1] .. " " .. h[2]) then
				table.insert(items, { kind = "history", ref = h[2], title = h[1], detail = string.match(h[2], "^%a+://([^/?#]+)") })
			end
		end
		for file, text in memoryFiles do
			for line in string.gmatch(text, "[^\n]+") do
				if q ~= "" and #items < 9 and hit(line) then
					table.insert(items, { kind = "memory", ref = line, title = line, detail = file })
				end
			end
		end
		if q ~= "" then
			for _, f in FILES do
				if hit(f) then
					table.insert(items, { kind = "file", ref = "~/Projects/notes/" .. f, title = string.match(f, "[^/]+$") :: string, detail = f })
				end
			end
		end
		H.mentions:set({ q = q, items = items })
	end
	-- Summarize / Translate on a page selection: a new chat answers it.
	mock.selection_action = function(arg: { kind: string, text: string })
		mock.new_chat({ agent = "claude-code" })
		local ask = if arg.kind == "translate" then "Translate to Indonesian" else "Summarize"
		edit(function(chat)
			chat.title = ask .. ": " .. string.sub(arg.text, 1, 40)
		end)
		addMessage({ role = "user", text = ask .. ":\n\n“" .. arg.text .. "”", context = { { kind = "selection", title = "Selected text" } } })
		setStatus("working")
		after(700, function()
			stream(if arg.kind == "translate"
				then "Layang-layang yang baik membutuhkan rangka yang ringan — bambu adalah yang terbaik."
				else "- A good kite needs a **light frame**\n- Bamboo works best", function()
				setStatus("idle")
			end)
		end)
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


	-- ── Projects, subagents, agent tabs ─────────────────────────────────────────────────────────────────────────
	-- Chat 6 is in the "Lisbon trip" project and started two subagents (10 working, 11 done); 10 opened a tab.
	local projects = ui.shared("kite.projects", {} :: { contract.Project })
	projects:set({
		{ id = 1, name = "Lisbon trip", folder = "~/Kite/Projects/Lisbon trip", instructions = "Budget €1,500. Prefer direct flights.",
			created = now - 86400 * 3, open = false, chats = { 6, 10, 11 },
			notes = { { id = 1, text = "Dates: Mar 12–19.", created = now - 86400 * 3 }, { id = 2, text = "flights.csv is in the project folder.", created = now - 3600 } } },
		{ id = 2, name = "Kite", folder = "~/Projects/kite", instructions = "", created = now - 86400 * 9, open = false, chats = { 5 }, notes = {} },
	})
	store({ id = 10, title = "Find hotels in Alfama under €150", agent = "claude-code", cwd = "~/Kite/Projects/Lisbon trip",
		status = "working", pending = nil, messages = {
			{ id = 1, role = "user", text = "Find hotels in Alfama under €150 a night for Mar 12–19" },
			{ id = 2, role = "tool", tool = "open", text = "https://www.booking.com/", detail = "url: https://www.booking.com/" },
		} })
	store({ id = 11, title = "Check train options Porto → Lisbon", agent = "codex", cwd = "~/Kite/Projects/Lisbon trip",
		status = "done", pending = nil, messages = {
			{ id = 1, role = "user", text = "Check train options Porto → Lisbon on Mar 15" },
			{ id = 2, role = "assistant", text = "Alfa Pendular, 2h49, from €24.90. Posted to the board." },
		} })
	for id, extra in { ["6"] = { project = 1, children = {
		{ id = 10, title = "Find hotels in Alfama under €150", agent = "claude-code", status = "working", children = {} },
		{ id = 11, title = "Check train options Porto → Lisbon", agent = "codex", status = "done", children = {} },
	} }, ["10"] = { project = 1, parent = 6, children = {} }, ["11"] = { project = 1, parent = 6, children = {} } } do
		local chat: any = chats[id]
		for k, v in extra do
			chat[k] = v
		end
	end
	H.chats:update(function(list)
		for _, c in list do
			if c.id == 6 then
				c.project = 1
			end
		end
		table.insert(list, { id = 10, title = "Find hotels in Alfama under €150", agent = "claude-code", updated = now - 60, project = 1, parent = 6 })
		table.insert(list, { id = 11, title = "Check train options Porto → Lisbon", agent = "codex", updated = now - 300, project = 1, parent = 6 })
	end)
	H.tabs:update(function(tabs)
		for _, t in tabs do
			if t.agent_chat then
				return
			end
		end
		nextTab += 1
		table.insert(tabs, {
			id = nextTab, title = "Hotels in Alfama · Booking.com", url = "https://www.booking.com/", favicon = nil,
			loading = false, progress = 1, active = false, can_back = false, can_forward = false, sleeping = false,
			screenshot = nil, agent_chat = 10, agent_done = false, agent_group = 6,
		})
	end)

	-- Running chats: subagent 10 works, chat 5 waits for an approval.
	ui.shared("kite.running", {} :: { contract.RunningChat }):set({
		{ chat = 5, title = "Fix the flaky login test", agent = "claude-code", status = "waiting", pending_approval = true },
		{ chat = 10, title = "Find hotels in Alfama under €150", agent = "claude-code", status = "working", pending_approval = false },
		{ chat = 6, title = "Compare flight prices to Lisbon", agent = "codex", status = "working", pending_approval = false, origin = "CLI" },
	})
	ui.shared("kite.pending_count", 0):set(1)

	local nextProject = 2
	mock.new_project = function(arg: { name: string, folder: string? })
		nextProject += 1
		projects:update(function(list)
			for _, p in list do
				p.open = false
			end
			table.insert(list, 1, { id = nextProject, name = arg.name, folder = arg.folder or ("~/Kite/Projects/" .. arg.name),
				instructions = "", created = os.time(), open = true, chats = {}, notes = {} })
		end)
	end
	mock.open_project = function(id: number?)
		projects:update(function(list)
			for _, p in list do
				p.open = p.id == id
			end
		end)
	end
	mock.set_project_instructions = function(arg: { id: number, instructions: string })
		projects:update(function(list)
			for _, p in list do
				if p.id == arg.id then
					p.instructions = arg.instructions
				end
			end
		end)
	end
	mock.move_chat_to_project = function(arg: { chat: number, project: number? })
		projects:update(function(list)
			for _, p in list do
				local at = table.find(p.chats, arg.chat)
				if at then
					table.remove(p.chats, at)
				end
				if p.id == arg.project then
					table.insert(p.chats, arg.chat)
				end
			end
		end)
		H.chats:update(function(list)
			for _, c in list do
				if c.id == arg.chat then
					c.project = arg.project
				end
			end
		end)
		edit(function(chat)
			if chat.id == arg.chat then
				chat.project = arg.project
			end
		end)
	end

	-- Board of project 1 (the open chat 6 is in it); a cancelled subagent and its subagents stop.
	H.board:set({ project = 1, posts = {
		{ id = 1, chat = 11, agent = "codex", to = nil, text = "Alfa Pendular Porto → Lisbon on Mar 15: 2h49, from €24.90.", at = now - 300 },
		{ id = 2, chat = 10, agent = "claude-code", to = 11, text = "Which station does it arrive at? I'm picking hotels near it.", at = now - 120 },
		{ id = 3, chat = 11, agent = "codex", to = 10, text = "Santa Apolónia, 10 minutes' walk from Alfama.", at = now - 60 },
	} })
	mock.take_tab = function(arg: { tab: number })
		H.tabs:update(function(tabs)
			for _, t in tabs do
				if t.id == arg.tab then
					t.agent_chat = nil
					t.agent_done = nil;
					(t :: any).agent_group = nil
				end
			end
		end)
	end
	-- Every tab of agent group `chat`.
	mock.close_agent_tabs = function(arg: { chat: number })
		for _, t in H.tabs:peek() do
			if (t :: any).agent_group == arg.chat then
				mock.close_tab(t.id)
			end
		end
	end
	mock.cancel_subagent = function(arg: { chat: number })
		local function mark(list: { any }, under: boolean)
			for _, c in list do
				local hit = under or c.id == arg.chat
				if hit and c.status == "working" then
					c.status = "cancelled"
				end
				mark(c.children or {}, hit)
			end
		end
		edit(function(chat)
			mark(chat.children or {}, false)
		end)
		H.running:update(function(list)
			for i = #list, 1, -1 do
				if list[i].chat == arg.chat then
					table.remove(list, i)
				end
			end
		end)
	end

	-- ── Outside agents, more scenarios (agent panel redesign) ───────────────────────────────────────────────────
	H.external:set({ ["claude-code"] = false, codex = false })
	mock.connect_external = function(arg: { agent: string })
		H.external:update(function(e)
			e[arg.agent] = true
		end)
		notices += 1
		H.notice:set({ id = notices, text = "Kite is set up in " .. arg.agent .. ". Restart it to pick it up.", kind = "success" })
	end
	mock.install_cli = function()
		H.cli_installed:set(true)
		notices += 1
		H.notice:set({ id = notices, text = "Installed ~/.local/bin/kite (it must be in your PATH)", kind = "success" })
	end
	mock.set_cli_full_access = function(on: boolean)
		H.cli_full_access:set(on)
	end
	mock.disconnect_external = function(arg: { agent: string })
		H.external:update(function(e)
			e[arg.agent] = false
		end)
	end

	local RICH = {
		{ kind = "comparison", data = { title = "Noise-cancelling headphones", columns = { "Sony WH-1000XM5", "Bose QC45" },
			rows = { { label = "Price", values = { "$279", "$199" } }, { label = "Battery", values = { "30 h", "24 h" } },
				{ label = "Weight", values = { "250 g", "238 g" } }, { label = "Multipoint", values = { "Yes", "Yes" } } } } },
		{ kind = "products", data = { items = {
			{ title = "Sony WH-1000XM5", url = "https://www.amazon.com/dp/B09XS7JWHH", price = "$279", rating = "4.6", note = "Best noise cancelling" },
			{ title = "Bose QuietComfort 45", url = "https://www.amazon.com/dp/B098FKXT8L", price = "$199", rating = "4.5", note = "Lightest" },
		} } },
		{ kind = "sources", data = { items = {
			{ title = "The best noise-cancelling headphones", url = "https://www.rtings.com/headphones/reviews/best/noise-cancelling", snippet = "Sony leads on isolation; Bose on comfort." },
			{ title = "Sony WH-1000XM5 review", url = "https://www.theverge.com/sony-wh-1000xm5-review" },
		} } },
		{ kind = "checklist", data = { title = "Before you buy", items = {
			{ text = "Compare prices on 3 sites", done = true }, { text = "Check return window", done = true }, { text = "Look for a coupon" } } } },
		{ kind = "table", data = { columns = { "Store", "Price", "Ships" },
			rows = { { "Amazon", "$279", "Tomorrow" }, { "Best Buy", "$299", "Pickup today" }, { "B&H", "$278", "3 days" } } } },
		{ kind = "automation", data = { id = 3, name = "Price drop alert", prompt = "Check the XM5 price daily and tell me if it drops under $250.", schedule = "daily 09:00" } },
	}

	local baseScenario = mock.scenario
	mock.scenario = function(name: string)
		H.page_summary:set(nil)
		H.timeline:set({})
		if name == "timeline" then
			baseScenario("streaming")
			H.timeline:set({
				{ id = 1, tool = "Read", summary = "~/Projects/notes/q3-report.md", at = now - 240 },
				{ id = 2, tool = "mcp__kite__open", summary = "https://notion.so/q3-report", at = now - 205, shot = "mock" },
				{ id = 3, tool = "mcp__kite__click", summary = "e41", at = now - 180, shot = "mock" },
				{ id = 4, tool = "mcp__kite__fill", summary = "e52", at = now - 171, shot = "mock" },
				{ id = 5, tool = "Bash", summary = "wc -w q3-report.md", at = now - 96 },
				{ id = 6, tool = "mcp__kite__scroll", summary = "mcp__kite__scroll", at = now - 40, shot = "mock" },
			})
			return
		end
		H.dictation:set({ state = "idle", text = "", final = false, error = nil })
		if name == "subagents" then
			mock.open_chat(6)
			edit(function(chat)
				chat.status = "working"
				table.insert(chat.messages, { id = 4, role = "tool", tool = "spawn", text = "2 subagents: hotels, trains", detail = "subagent 10: Find hotels in Alfama under €150\nsubagent 11: Check train options Porto → Lisbon" })
			end)
			H.panel:set(true)
			return
		elseif name == "project" then
			baseScenario("conversation")
			return
		elseif name == "newproject" then
			baseScenario("conversation")
			return
		elseif name == "profile" then
			baseScenario("conversation")
			mock.set_chat_profile("ig-us")
			return
		elseif name == "forgetful" then
			baseScenario("conversation")
			mock.set_chat_memory(false)
			return
		elseif name == "rich" then
			baseScenario("rich")
			edit(function(chat)
				chat.messages[7].blocks = RICH
			end)
			return
		elseif name == "takeover" then
			baseScenario("taken_over")
			return
		elseif name == "summary" then
			baseScenario("empty")
			H.page_summary:set({ tab = 103, url = "https://news.ycombinator.com/", title = "Hacker News", status = "done",
				text = "- A news aggregator for tech and startups\n- Top story: **Rust 1.92** ships async closures\n- 3 Show HN posts on local-first apps" })
			return
		elseif name == "working" then
			baseScenario("streaming")
			edit(function(chat)
				table.insert(chat.messages, { id = 6, role = "user", text = "Also add the hiring numbers", steer = true })
			end)
			return
		elseif name == "context" then
			baseScenario("conversation")
			edit(function(chat)
				chat.messages[1].context = { { kind = "tab", title = "Q3 report · Notion" }, { kind = "file", title = "hiring.csv" } }
			end)
			return
		elseif name == "selection" then
			baseScenario("empty")
			mock.selection_action({ kind = "translate", text = "A good kite needs a light frame — bamboo works best." })
			return
		elseif name == "dictation" then
			baseScenario("empty")
			H.dictation:set({ state = "listening", text = "Find me a window seat on the Friday", final = false, error = nil, target = "composer" } :: any)
			return
		end
		baseScenario(name)
	end

	-- ── Browser sample (pinned grid, nested groups, private and agent tabs) and its gallery scenarios ─────────────
	local function peekActive(): any
		for _, t in H.tabs:peek() do
			if t.active then
				return t
			end
		end
		return nil
	end
	local function sampleTab(fields: { [string]: any })
		nextTab += 1
		local t: { [string]: any } = {
			id = nextTab, title = "", url = "", favicon = nil, loading = false, progress = 1, active = false,
			can_back = false, can_forward = false, sleeping = false, screenshot = nil, space = 1, pinned = false,
			folder = nil, visible = true, folded = false, used = now - 600, preview = nil,
		}
		for k, v in fields do
			t[k] = v
		end
		H.tabs:update(function(tabs)
			table.insert(tabs, t :: any)
		end)
		return nextTab
	end
	-- The mock runs again on a full reload (shared state is kept): add the sample once, and go on from its ids.
	for _, t in H.tabs:peek() do
		nextTab = math.max(nextTab, t.id)
	end
	local privateTab = 0
	for _, t in H.tabs:peek() do
		if t.title == "Private search" then
			privateTab = t.id
		end
	end
	if not H.folder(12) then
		H.folders:update(function(folders)
			table.insert(folders, { id = 12, name = "Lisbon trip", space = 1, pinned = false, parent = nil, color = "blue", open = true })
			table.insert(folders, { id = 13, name = "Hotels", space = 1, pinned = false, parent = 12, color = nil, open = true })
			table.insert(folders, { id = 14, name = "Later", space = 1, pinned = false, parent = nil, color = nil, open = false })
		end)
	end
	if privateTab == 0 then
		for _, p in {
			{ "Gmail", "https://mail.google.com/mail/u/0/" }, { "Calendar", "https://calendar.google.com/" },
			{ "Linear", "https://linear.app/kite/inbox" }, { "Figma", "https://www.figma.com/files" },
			{ "Notion", "https://www.notion.so/" },
		} do
			sampleTab { title = p[1], url = p[2], pinned = true }
		end
		sampleTab { title = "TAP Air Portugal · Flights to Lisbon", url = "https://www.flytap.com/en-us/", folder = 12 }
		sampleTab { title = "Memmo Alfama Hotel", url = "https://www.memmohotels.com/alfama/", folder = 13, sleeping = true }
		sampleTab { title = "Trains Porto → Lisbon · CP", url = "https://www.cp.pt/", agent_chat = 11, agent_done = true, agent_group = 6 }
		sampleTab { title = "Read later: The Kite Runner", url = "https://example.com/later", folder = 14 }
		privateTab = sampleTab { title = "Private search", url = "https://duckduckgo.com/?q=gift+ideas" }
		sampleTab { title = "Instagram", url = "https://www.instagram.com/", profile = "ig-us", folder = 11 }

	end
	H.private:set({ tabs = { privateTab }, locked = false })
	H.adblock:update(function(a)
		local t = peekActive()
		if t then
			table.insert(a.blocked, { tab = t.id, count = 23 })
		end
	end)

	-- ── Profiles (contract: Profiles) ───────────────────────────────────────────────────────────────────────────
	H.profiles:set({
		{ id = "default", name = "Default", color = "gray" },
		{ id = "ig-us", name = "IG US", color = "pink" },
		{ id = "work", name = "Work", color = "green" },
	})
	H.tabs:update(function(tabs)
		for _, t in tabs :: { any } do
			if t.title == "Linear" or t.title == "Figma" then
				t.profile = "work"
			end
			t.profile = t.profile or "default"
		end
	end)
	chats["6"].profile = "ig-us"
	chats["6"].origin = "CLI"
	H.chat:update(function(c)
		if c then
			(c :: any).profile = (c :: any).profile or "default"
		end
	end)
	mock.new_profile = function(a: { name: string, color: string?, open: boolean? })
		local base = string.gsub(string.gsub(string.lower(a.name), "[^%w]+", "-"), "^%-*(.-)%-*$", "%1")
		base = if base == "" then "profile" else base
		local id, n = base, 2
		while H.profile(id) do
			id = base .. "-" .. n
			n += 1
		end
		H.profiles:update(function(list)
			table.insert(list, { id = id, name = if a.name == "" then id else a.name, color = a.color or "blue" })
		end)
		if a.open then
			mock.new_tab_in_profile(id)
		end
	end
	mock.edit_profile = function(a: { id: string, name: string?, color: string? })
		H.profiles:update(function(list)
			for _, p in list do
				if p.id == a.id then
					p.name = if a.name and a.name ~= "" then a.name else p.name
					p.color = a.color or p.color
				end
			end
		end)
	end
	mock.delete_profile = function(id: string)
		if id == "default" then
			return
		end
		H.profiles:update(function(list)
			for i, p in list do
				if p.id == id then
					table.remove(list, i)
					return
				end
			end
		end)
		for _, t in H.tabs:peek() do
			if (t :: any).profile == id then
				mock.close_tab(t.id)
			end
		end
		H.chat:update(function(c)
			if c and (c :: any).profile == id then
				(c :: any).profile = "default"
			end
		end)
	end
	mock.new_tab_in_profile = function(a: any)
		local profile = if type(a) == "string" then a else a.profile
		openTab(if type(a) == "table" then a.url else nil, "New Tab")
		H.tabs:update(function(tabs)
			(tabs[#tabs] :: any).profile = profile
		end)
	end
	mock.set_chat_profile = function(id: string)
		if not H.chat:peek() then
			mock.new_chat({ agent = "claude-code" })
		end
		H.chat:update(function(c)
			if c then
				(c :: any).profile = id
			end
		end)
	end

	-- Before tab `before` (or after tab `after`), taking its folder and pin.
	mock.move_tab = function(a: { tab: number, before: number?, after: number? })
		H.tabs:update(function(tabs)
			local moved, to = nil, nil
			for i, t in tabs do
				if t.id == a.tab then
					moved = table.remove(tabs, i)
					break
				end
			end
			for i, t in tabs do
				if t.id == a.before then
					to = i
				elseif t.id == a.after then
					to = i + 1
				end
			end
			if moved and to then
				local dst = tabs[if a.after then to - 1 else to] :: any
				(moved :: any).folder = dst.folder;
				(moved :: any).pinned = dst.pinned
				table.insert(tabs, to, moved)
			elseif moved then
				table.insert(tabs, moved)
			end
		end)
	end
	local nextFolder = 20
	mock.new_folder = function(a: any)
		nextFolder += 1
		local id = nextFolder
		H.folders:update(function(folders)
			table.insert(folders, { id = id, name = a.name or "Folder", space = H.space:peek(), pinned = a.pinned == true,
				parent = a.parent, color = a.color, open = true })
		end)
		for _, tab in a.tabs or {} do
			mock.move_to_folder({ tab = tab, folder = id })
		end
	end
	mock.delete_folder = function(id: number)
		local parent = nil
		H.folders:update(function(folders)
			for i, f in folders do
				if f.id == id then
					parent = f.parent
					table.remove(folders, i)
					break
				end
			end
		end)
		H.tabs:update(function(tabs)
			for _, t in tabs :: { any } do
				if t.folder == id then
					t.folder = parent
				end
			end
		end)
	end
	mock.split_tabs = function(ids: { number }?)
		local list = ids
		if not list then
			local active = peekActive()
			list = {}
			if active then
				table.insert(list :: { number }, active.id)
			end
			for _, t in H.tabs:peek() do
				if #(list :: { number }) < 2 and not t.active then
					table.insert(list :: { number }, t.id)
				end
			end
		end
		local n = #(list :: { number })
		local ratios = {}
		for _ = 1, n do
			table.insert(ratios, 1 / n)
		end
		H.split:set({ tabs = list :: { number }, ratios = ratios, shown = true, gap = 6 })
	end
	mock.set_divider = function(a: { index: number, at: number })
		H.split:update(function(s)
			local before = 0
			for k = 1, a.index do
				before += s.ratios[k]
			end
			local pair = s.ratios[a.index + 1] + s.ratios[a.index + 2]
			local left = math.clamp(a.at - before, 0.08, pair - 0.08)
			s.ratios[a.index + 1], s.ratios[a.index + 2] = left, pair - left
		end)
	end
	-- A split is one entry (Rust: switcher_order).
	local function mru(): { number }
		local ids = {}
		local split, seen = H.split:peek().tabs, false
		for _, t in H.tabs:peek() do
			if (t :: any).visible ~= false then
				if table.find(split, t.id) then
					if seen then
						continue
					end
					seen = true
				end
				table.insert(ids, t.id)
			end
		end
		return ids
	end
	-- The split's tabs just before tab `before` (as move_tab), grid tabs staying.
	mock.move_split = function(a: { before: number })
		for _, id in H.split:peek().tabs do
			local t = H.tab(id) :: any
			if t and not (t.pinned and t.folder == nil) then
				mock.move_tab({ tab = id, before = a.before })
			end
		end
	end
	mock.switch_tab = function()
		local s = H.switcher:peek()
		if s then
			H.switcher:set({ tabs = s.tabs, index = (s.index + 1) % #s.tabs })
		else
			H.switcher:set({ tabs = mru(), index = 1 })
		end
	end
	mock.switch_tab_back = function()
		local s = H.switcher:peek()
		if s then
			H.switcher:set({ tabs = s.tabs, index = (s.index - 1) % #s.tabs })
		end
	end
	mock.tidy_tabs = function()
		H.tidying:set(true)
		ui.after(2500, function()
			H.tidying:set(false)
		end)
	end

	-- ── Agent activity (contract: Agent activity) ───────────────────────────────────────────────────────────────
	mock.toggle_activity = function()
		H.activity_open:set(not H.activity_open:peek())
	end
	mock.focus_agent_tab = function(a: { tab: number })
		H.activity_open:set(false)
		mock.select_tab(a.tab)
	end
	-- The Activity view for the gallery: "live" (three agent tabs), "empty", or "closed".
	function mock.activity(name: string)
		H.activity_open:set(name ~= "closed")
		if name ~= "live" then
			H.activity:set({})
			return
		end
		local checkout = 0
		for _, t in H.tabs:peek() :: { any } do
			if t.title == "Checkout · TAP Air Portugal" then
				checkout = t.id
			end
		end
		if checkout == 0 then
			sampleTab { title = "Checkout · TAP Air Portugal", url = "https://www.flytap.com/checkout", agent_chat = 6, agent_done = false, profile = "ig-us", agent_group = 6 }
		end
		local list = {}
		for _, t in H.tabs:peek() :: { any } do
			if t.agent_chat == 10 then
				table.insert(list, { tab = t.id, chat = 10, title = "Find hotels in Alfama under €150", agent = "claude-code", profile = "default",
					step = "click e41", status = "working", frame = nil, steps = {
						{ id = 1, tool = "mcp__kite__open", summary = "https://www.booking.com/", at = now - 95 },
						{ id = 2, tool = "mcp__kite__fill", summary = "e12", at = now - 60 },
						{ id = 3, tool = "mcp__kite__click", summary = "e41", at = now - 8 },
					} })
			elseif t.agent_chat == 6 then
				table.insert(list, { tab = t.id, chat = 6, title = "Compare flight prices to Lisbon", agent = "codex", profile = "ig-us",
					step = "click e77", status = "waiting", frame = nil, steps = {
						{ id = 1, tool = "mcp__kite__navigate", summary = "https://www.flytap.com/checkout", at = now - 30 },
						{ id = 2, tool = "mcp__kite__click", summary = "e77", at = now - 4 },
					} })
			elseif t.agent_chat == 11 then
				table.insert(list, { tab = t.id, chat = 11, title = "Check train options Porto → Lisbon", agent = "codex", profile = "default",
					step = "text", status = "done", frame = nil, steps = {
						{ id = 1, tool = "open", summary = "https://www.cp.pt/", at = now - 320 },
						{ id = 2, tool = "text", summary = "text", at = now - 300 },
					} })
			end
		end
		H.activity:set(list)
	end

	-- A browser scenario for the gallery: "plain" clears them all.
	function mock.browser(name: string)
		H.dialogs:set({})
		H.peek:set(nil)
		H.switcher:set(nil)
		H.tidying:set(false)
		H.split:set({ tabs = {}, ratios = {}, shown = false, gap = 6 })
		H.private:update(function(p)
			p.locked = false
		end)
		H.zoom:update(function(z)
			z.sites = {}
		end)
		for _, t in H.tabs:peek() do
			if t.title == "Hacker News" and not t.active then
				mock.select_tab(t.id)
			end
		end
		local function titled(title: string): number
			for _, t in H.tabs:peek() do
				if t.title == title then
					return t.id
				end
			end
			return 0
		end
		local code, trains, private = titled("anthropics/claude-code: Claude Code"), titled("Trains Porto → Lisbon · CP"), privateTab
		if name == "split2" or name == "split3" or name == "splitpinned" or name == "pinclosed" then
			-- Sidebar splits: two tabs, three, and a pinned tab with one of the space (it focused).
			local panes = if name == "split2" then { code, trains }
				elseif name == "split3" then { code, trains, private }
				elseif name == "splitpinned" then { titled("Inbox (12) - maya@kite.dev - Gmail"), code } else {}
			if #panes > 0 then
				mock.select_tab(panes[if name == "split3" then 2 else 1])
				mock.split_tabs(panes)
			end
		end
		-- The space's groups folded for the splits, so their rows show without scrolling.
		local splitting = string.sub(name, 1, 5) == "split" and name ~= "split"
		mock.edit_folder({ id = 11, open = not splitting })
		mock.edit_folder({ id = 12, open = not splitting })
		mock.edit_folder({ id = 10, open = not splitting })
		-- "pinclosed": a pinned tab closed with ⌘W, still in the grid, its page unloaded.
		H.tabs:update(function(tabs)
			for _, t in tabs do
				if t.title == "Linear" then
					t.sleeping = name == "pinclosed"
				end
			end
		end)
		local active = peekActive()
		if name == "split" then
			mock.split_tabs({ (active :: any).id, privateTab - 4, privateTab - 2 })
		elseif name == "peek" then
			H.peek:set({ id = 999, url = "https://en.wikipedia.org/wiki/Alfama", title = "Alfama — Wikipedia", loading = true })
		elseif name == "switcher" then
			H.switcher:set({ tabs = mru(), index = 2 })
		elseif name == "locked" then
			mock.select_tab(privateTab)
			H.private:update(function(p)
				p.locked = true
			end)
		elseif name == "private" then
			mock.select_tab(privateTab)
		elseif string.sub(name, 1, 7) == "dialog:" and active then
			local kind = string.sub(name, 8)
			local messages = {
				alert = "Your session will expire in 5 minutes. Save your work to keep it.",
				confirm = "Delete the draft “Offsite agenda”? This can’t be undone.",
				prompt = "Name this board",
				beforeunload = "",
			}
			H.dialogs:set({ { tab = active.id, kind = kind, message = messages[kind] or "", url = active.url,
				default = if kind == "prompt" then "Lisbon trip" else "" } })
		elseif name == "profiles" then
			for _, t in H.tabs:peek() do
				if t.title == "Instagram" then
					mock.select_tab(t.id)
				end
			end
		elseif name == "tidying" then
			H.tidying:set(true)
		elseif name == "zoom" and active then
			H.zoom:update(function(z)
				z.sites[(string.gsub(string.match(active.url, "^%a+://([^/?#]+)") or "", "^www%.", ""))] = 125
			end)
		end
	end

	-- ── Passwords (wc/vault): saved logins, the autofill chip, a save offer, Settings › Passwords ───────────────
	H.passwords:set({
		secure = {},
		entries = {
			{ id = 1, origin = "https://accounts.google.com", username = "maya.kite@gmail.com", note = "", created = now - 86400 * 200, updated = now - 86400 * 30, last_used = now - 3600 },
			{ id = 2, origin = "https://github.com", username = "maya-kite", note = "", created = now - 86400 * 90, updated = now - 86400 * 90, last_used = now - 86400 * 2 },
			{ id = 3, origin = "https://*.atlassian.net", username = "maya@kite.dev", note = "Work SSO", created = now - 86400 * 40, updated = now - 86400 * 40, last_used = now - 86400 * 9 },
			{ id = 4, origin = "https://www.flytap.com", username = "maya.kite@gmail.com", note = "", created = now - 86400 * 12, updated = now - 86400 * 12, last_used = 0 },
			{ id = 5, origin = "https://linear.app", username = "maya@kite.dev", note = "", created = now - 86400 * 70, updated = now - 86400 * 5, last_used = now - 600 },
			{ id = 6, origin = "https://news.ycombinator.com", username = "mayak", note = "", created = now - 86400 * 400, updated = now - 86400 * 400, last_used = 0 },
		},
		never = { "https://www.facebook.com" },
		touch_id = true,
	})
	local nextLogin = 6
	local function updatePasswords(f: (any) -> ())
		H.passwords:update(f)
	end
	local function notify(text: string, kind: string?)
		notices += 1
		H.notice:set({ id = notices, text = text, kind = kind or "success" })
	end
	mock.autofill_fill = function(arg: { tab: number, id: number })
		updatePasswords(function(p)
			for _, e in p.entries do
				if e.id == arg.id then
					e.last_used = os.time()
				end
			end
		end)
	end
	mock.save_login_answer = function(choice: string)
		local offer = H.save_login:peek()
		H.save_login:set(nil)
		if not offer then
			return
		end
		if choice == "save" and not offer.update then
			nextLogin += 1
			updatePasswords(function(p)
				table.insert(p.entries, { id = nextLogin, origin = offer.origin, username = offer.username, note = "", created = os.time(), updated = os.time(), last_used = 0 })
			end)
			notify("Saved the login for " .. string.gsub(offer.origin, "^%a+://", ""))
		elseif choice == "save" then
			notify("Updated the password for " .. string.gsub(offer.origin, "^%a+://", ""))
		elseif choice == "never" then
			updatePasswords(function(p)
				table.insert(p.never, offer.origin)
			end)
		end
	end
	mock.passwords_refresh = function() end
	mock.secure_credential_replace = function() notify("Secure input requires the native app") end
	mock.secure_credential_delete = function() notify("Secure input requires the native app") end
	local revealed = 0
	mock.password_reveal = function(id: number)
		revealed += 1
		local mine = revealed
		H.password_revealed:set({ id = id, secret = "correct-horse-battery-staple" })
		ui.after(30000, function()
			if revealed == mine then
				H.password_revealed:set(nil)
			end
		end)
	end
	mock.password_hide = function()
		revealed += 1
		H.password_revealed:set(nil)
	end
	mock.password_save = function(arg: { id: number?, origin: string, username: string, password: string?, note: string? })
		updatePasswords(function(p)
			if arg.id then
				for _, e in p.entries do
					if e.id == arg.id then
						e.origin, e.username, e.note, e.updated = arg.origin, arg.username, arg.note or "", os.time()
					end
				end
			else
				nextLogin += 1
				table.insert(p.entries, { id = nextLogin, origin = arg.origin, username = arg.username, note = arg.note or "", created = os.time(), updated = os.time(), last_used = 0 })
			end
		end)
	end
	mock.password_delete = function(id: number)
		updatePasswords(function(p)
			for i, e in p.entries do
				if e.id == id then
					table.remove(p.entries, i)
					return
				end
			end
		end)
	end
	mock.passwords_import_csv = function()
		notify("Imported 41 new and 3 updated logins from the file")
	end
	mock.passwords_import_browser = function(arg: { from: string })
		notify("Imported 128 new and 0 updated logins from " .. arg.from)
	end
	mock.passwords_export = function()
		notify("Exported " .. #H.passwords:peek().entries .. " logins. The file is not encrypted: delete it when done.")
	end
	mock.set_autofill_touch_id = function(on: boolean)
		updatePasswords(function(p)
			p.touch_id = on
		end)
	end
	mock.password_never_remove = function(origin: string)
		updatePasswords(function(p)
			local i = table.find(p.never, origin)
			if i then
				table.remove(p.never, i)
			end
		end)
	end
	-- Gallery: "autofill" (the active page has a login form and two saved logins), "savelogin" (a login was just
	-- sent there).
	local browserBefore = mock.browser
	function mock.browser(name: string)
		browserBefore(name)
		H.autofill:set({})
		H.save_login:set(nil)
		local active = nil
		for _, t in H.tabs:peek() do
			if t.active then
				active = t
			end
		end
		if not active then
			return
		end
		local origin = string.match(active.url, "^(%a+://[^/?#]+)") or active.url
		if name == "autofill" then
			H.autofill:set({ { tab = active.id, origin = origin, logins = {
				{ id = 1, username = "maya.kite@gmail.com" },
				{ id = 7, username = "maya@kite.dev" },
			} } })
		elseif name == "savelogin" then
			H.save_login:set({ tab = active.id, origin = origin, username = "maya.kite@gmail.com", update = false })
		end
	end
	-- ── New tab and the search palette (fx/newtab) ─────────────────────────────────────────────────────────────
	H.closed:set({
		{ url = "https://www.figma.com/files/recent", title = "Recent files – Figma", profile = "default", closed = now - 300 },
		{ url = "https://platform.claude.com/", title = "Sign in successful | Claude Platform", profile = "default", closed = now - 1800 },
		{ url = "https://lobste.rs/", title = "Lobsters", profile = "default", closed = now - 7200 },
	})
	local closeBefore = mock.close_tab
	mock.close_tab = function(id: number?)
		for _, t in H.tabs:peek() do
			if (t.id == id or (id == nil and t.active)) and t.url ~= "about:blank" then
				H.closed:update(function(list)
					table.insert(list, 1, { url = t.url, title = t.title, profile = "default", closed = os.time() })
				end)
			end
		end
		closeBefore(id)
	end
	mock.reopen_closed = function(index: number?)
		local c = H.closed:peek()[(index or 0) + 1]
		if c then
			H.closed:update(function(list)
				table.remove(list, (index or 0) + 1)
			end)
			openTab(c.url, c.title)
		end
	end
	mock.open_palette = function()
		H.open_palette:set(H.open_palette:peek() + 1)
	end
	local function matches(q: string, text: string): boolean
		for word in string.gmatch(string.lower(q), "%S+") do
			if not string.find(string.lower(text), word, 1, true) then
				return false
			end
		end
		return true
	end
	mock.palette_search = function(arg: { q: string })
		local q = arg.q
		local empty = string.match(q, "^%s*$") ~= nil
		local r = { q = q, tabs = {}, closed = {}, chats = {}, bookmarks = {}, history = {} }
		for _, t in H.tabs:peek() do
			if not t.active and t.url ~= "about:blank" and #r.tabs < (if empty then 4 else 6) and matches(q, t.title .. " " .. t.url) then
				table.insert(r.tabs, { id = t.id, title = t.title, url = t.url })
			end
		end
		for i, c in H.closed:peek() do
			if #r.closed < 4 and matches(q, c.title .. " " .. c.url) then
				table.insert(r.closed, { index = i - 1, title = c.title, url = c.url, closed = c.closed })
			end
		end
		for _, c in H.chats:peek() do
			if #r.chats < (if empty then 3 else 5) and matches(q, c.title) then
				table.insert(r.chats, { id = c.id, title = c.title, agent = c.agent, updated = c.updated })
			end
		end
		if not empty then
			for _, s in LIBRARY do
				if matches(q, s.title .. " " .. s.url) then
					table.insert(if s.kind == "bookmark" then r.bookmarks else r.history, { title = s.title, url = s.url })
				end
			end
		end
		H.palette:set(r)
	end
	-- Gallery: "newtab" puts a new tab in front.
	local browserNewtab = mock.browser
	function mock.browser(name: string)
		browserNewtab(name)
		if name == "newtab" then
			for _, t in H.tabs:peek() do
				if t.url == "about:blank" then
					mock.select_tab(t.id)
					return
				end
			end
			openTab()
		end
	end
	-- Sleeping tabs, memory mode, duplicates (contract: settings phase 2, group b).
	mock.set_tab_sleep = function(a: any)
		H.tab_sleep:update(function(t)
			for k, v in a do
				t[k] = v
			end
		end)
	end
	mock.sleep_other_tabs = function()
		H.tabs:update(function(tabs)
			for _, t in tabs do
				if not t.active and not (H.tab_sleep:peek().keep_pinned and (t :: any).pinned) then
					t.sleeping = true
				end
			end
		end)
	end
	mock.close_duplicate_tabs = function()
		H.notice:set({ id = os.time(), text = "No duplicate tabs", kind = "success" })
	end
	require("./mock_computer")(H, mock)
	require("./mock_fullagent")(H, mock)
	require("./mock_panel")(H, mock)
	require("./mock_sidebar")(H, mock)
	require("./mock_platform")(H, mock)
	require("./mock_import")(H, mock)
	require("./mock_working")(H, mock)
	require("./mock_settings_ai")(H, mock)
	-- Privacy and About (settings-c).
	H.version:set("0.1.0")
	H.adblock:update(function(a)
		table.insert(a.off, "nytimes.com")
	end)
	mock.set_privacy = function(arg: { [string]: boolean })
		H.privacy:update(function(p: any)
			for k, v in arg do
				p[k] = v
			end
		end)
	end
	mock.clear_browsing_data = function(arg: { history: boolean?, cookies: boolean?, cache: boolean? })
		H.notice:set({ id = os.clock(), text = "Cleared browsing data", kind = "success" })
	end
	return mock
end
