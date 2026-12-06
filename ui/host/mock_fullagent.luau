--!strict
-- The mock host's full-screen chat and live subagents (contract: Full-screen chat and live subagents): the action and
-- the gallery's "subagents-live" scenario, a chat whose agent split "research n8n" across four subagents (running,
-- waiting for an approval, done, failed) that browse in their own tabs. Called by mock.luau with its `mock` table.
return function(H: any, mock: { [string]: any })
	local now = os.time()

	mock.agent_fullscreen = function(on: boolean?)
		local chat = H.chat:peek()
		if not chat then
			return
		end
		H.fullscreen:update(function(list)
			local at = table.find(list, chat.id)
			local want = if on == nil then at == nil else on
			if at and not want then
				table.remove(list, at)
			elseif not at and want then
				table.insert(list, chat.id)
			end
		end)
	end

	-- A chat opened from a full-screen chat is full-screen too.
	for _, name in { "open_chat", "new_chat" } do
		local before = mock[name]
		mock[name] = function(arg: any)
			local from = H.chat:peek()
			local full = from ~= nil and table.find(H.fullscreen:peek(), from.id) ~= nil
			before(arg)
			local to = H.chat:peek()
			if full and to and table.find(H.fullscreen:peek(), to.id) == nil then
				H.fullscreen:update(function(list)
					table.insert(list, to.id)
				end)
			end
		end
	end

	local TABS = {
		{ chat = 21, title = "n8n Pricing · Plans for every team", url = "https://n8n.io/pricing/" },
		{ chat = 22, title = "Docker | n8n Docs", url = "https://docs.n8n.io/hosting/installation/docker/" },
		{ chat = 22, title = "n8n-io/n8n · GitHub", url = "https://github.com/n8n-io/n8n" },
	}
	-- The agent tabs' ids, once added (a reload keeps the shared tabs).
	local function tabIds(): { number }
		local ids = {}
		for _, t in H.tabs:peek() do
			for _, s in TABS do
				if (t :: any).agent_chat == s.chat and t.url == s.url then
					table.insert(ids, t.id)
				end
			end
		end
		return ids
	end
	local function addTabs()
		if #tabIds() > 0 then
			return
		end
		H.tabs:update(function(tabs)
			local id = 900
			for _, s in TABS do
				id += 1
				table.insert(tabs, {
					id = id, title = s.title, url = s.url, favicon = nil, loading = false, progress = 1, active = false,
					can_back = false, can_forward = false, sleeping = false, screenshot = nil, space = 1, pinned = false,
					folder = nil, visible = true, folded = false, used = now - 60, preview = nil, agent_chat = s.chat,
					agent_done = false,
				} :: any)
			end
		end)
	end

	local RESULT = "**Community nodes** worth a look:\n\n"
		.. "- `n8n-nodes-puppeteer`: browser automation, 120k installs\n"
		.. "- `n8n-nodes-text-manipulation`: string helpers, 60k installs\n"
		.. "- `@devlikeapro/n8n-nodes-waha`: WhatsApp, 40k installs\n\n"
		.. "Install from Settings › Community nodes (self-hosted only)."

	local function scenario()
		addTabs()
		local ids = tabIds()
		-- Running, waiting for an approval, done and failed, each on another model, with their run times.
		local ms = ui.now()
		local children = {
			{ id = 21, title = "n8n pricing plans", agent = "claude-code", status = "working", model = "Opus High",
				started_at = ms - 163000, step = "open https://n8n.io/pricing/", tabs = { ids[1] }, children = {} },
			{ id = 22, title = "Self-host n8n with Docker", agent = "claude-code", status = "waiting", model = "Sonnet Medium",
				started_at = ms - 95000, step = "Bash docker compose up -d", tabs = { ids[2], ids[3] }, children = {} },
			{ id = 23, title = "Popular community nodes", agent = "codex", status = "done", model = "Codex High",
				started_at = ms - 200000, ended_at = ms - 128000, step = "web_read https://www.npmjs.com/search?q=n8n-nodes",
				summary = "Community nodes worth a look: puppeteer, text-manipulation, WhatsApp (waha)", tabs = {}, children = {} },
			{ id = 24, title = "n8n GitHub activity", agent = "codex", status = "error", model = "Gpt 5 Codex Max",
				started_at = ms - 60000, ended_at = ms - 41000, step = "open https://github.com/n8n-io/n8n/pulse",
				summary = "github.com answered 429 Too Many Requests", tabs = {}, children = {} },
		}
		H.chats:update(function(list)
			for _, c in list do
				if c.id == 20 then
					return
				end
			end
			table.insert(list, 1, { id = 20, title = "Use multiple agents to research n8n", agent = "claude-code", updated = now })
			for _, c in children do
				table.insert(list, { id = c.id, title = c.title, agent = c.agent, updated = now - 30, parent = 20 })
			end
		end)
		H.chat:set({
			id = 20, title = "Use multiple agents to research n8n", agent = "claude-code", cwd = "~/Kite", status = "working",
			pending = nil, children = children,
			messages = {
				{ id = 1, role = "user", text = "Use multiple agents to search for n8n information: pricing, self-hosting and community nodes" },
				{ id = 2, role = "assistant", text = "I'll split this across four subagents, each browsing in its own tabs." },
				{ id = 3, role = "tool", tool = "agents_start", text = "4 subagents",
					detail = "tasks: pricing plans · self-hosting with Docker · community nodes · GitHub activity\n\nResult:\nstarted subagents [21, 22, 23, 24]" },
				{ id = 4, role = "assistant", text = "", blocks = { { kind = "subagent", data = { id = 23,
					title = "Popular community nodes", agent = "codex", status = "done", result = RESULT } } } },
				{ id = 5, role = "tool", tool = "agents_wait", text = "", detail = "ids: [21, 22]" },
				{ id = 6, role = "tool", tool = "Agent", text = "Check n8n's GitHub activity",
					detail = "description: Check n8n's GitHub activity\n\nResult:\n~180 commits last month, release 1.92 on Nov 28.",
					calls = { { tool = "WebSearch", text = "n8n github releases" }, { tool = "WebFetch", text = "https://github.com/n8n-io/n8n/releases" },
						{ tool = "Read", text = "CHANGELOG.md" } } },
			},
		})
		H.running:set({
			{ chat = 20, title = "Use multiple agents to research n8n", agent = "claude-code", status = "working", pending_approval = false },
			{ chat = 21, title = "n8n pricing plans", agent = "claude-code", status = "working", pending_approval = false },
			{ chat = 22, title = "Self-host n8n with Docker", agent = "claude-code", status = "working", pending_approval = true },
		})
		if ids[1] then
			mock.select_tab(ids[1])
		end
	end

	local before = mock.scenario
	mock.scenario = function(name: string)
		if name == "subagents-live" then
			before("conversation")
			scenario()
			return
		end
		before(name)
	end
end
