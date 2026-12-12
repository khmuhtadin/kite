--!strict
-- The mock host's agent panel extras (contract.luau "Agent panel: loadouts, effort, per-chat confirmation,
-- history"): loadouts, efforts, chat previews, a long conversation, and the gallery's panel scenarios.
return function(H: any, mock: { [string]: any })
	local EFFORTS = { "low", "medium", "high", "max" }
	H.agents:update(function(list)
		for _, a in list do
			a.efforts = if a.kind == "claude" or a.kind == "codex" then table.clone(EFFORTS)
				elseif a.id == "acp:agy" then { "low", "medium", "high", "xhigh" }
				else {}
			if a.kind == "codex" then
				a.efforts_by_model = {
					["gpt-5-codex"] = table.clone(EFFORTS),
					["gpt-5"] = { "low", "medium", "high", "xhigh", "ultra" },
					["gpt-5-mini"] = { "low", "medium" },
				}
			elseif a.id == "acp:agy" then
				a.name = "Antigravity"
			end
		end
	end)
	-- The last one names a model Claude Code no longer lists (its editor warns).
	H.loadouts:set({
		{ name = "Opus", agent = "claude-code", model = "claude-opus-5-5", effort = "high" },
		{ name = "Sonnet", agent = "claude-code", model = "claude-sonnet-5-5", effort = "medium" },
		{ name = "Codex", agent = "codex", model = "gpt-5-codex", effort = "high" },
		{ name = "Codex Mini", agent = "codex", model = "gpt-5-mini", effort = "low" },
		{ name = "Gemini", agent = "acp:agy", model = "gemini-4-hydrogen-xhigh", effort = "xhigh" },
		{ name = "Opus 4.1", agent = "claude-code", model = "claude-opus-4-1", effort = "high" },
	})
	local PREVIEWS: { [number]: string } = {
		[7] = "Here's the summary of Q3-report.pdf (14 pages): revenue grew 18% quarter over quarter, to $4.2M. Churn fell from 3.1% to 2.4%.",
		[6] = "Done: flights.csv has 12 rows. The cheapest is TAP, €182 on Mar 14.",
		[5] = "The login test waits on a 300 ms animation. I replaced the sleep with a wait for the button to be enabled.",
		[4] = "Here's a draft: “Hi Maya, April works for us. Lisbon or Porto?”",
		[3] = "Moved 214 files into Archive/2025 and deleted 38 duplicates (1.2 GB).",
	}
	H.chats:update(function(list)
		for _, c in list do
			c.preview = PREVIEWS[c.id]
		end
	end)

	local function editChat(fn: (any) -> ())
		local chat = H.chat:peek()
		if chat then
			local c = table.clone(chat) :: any
			fn(c)
			H.chat:set(c)
		end
	end

	mock.refresh_agent_models = function() end
	mock.set_chat_model = function(arg: { agent: string, model: string?, effort: string? })
		local a = H.agent(arg.agent)
		if arg.model then
			local valid = false
			for _, m in (if a then a.models else {}) do
				if m.id == arg.model then
					valid = true
					break
				end
			end
			if not valid then
				H.notice:set({ id = os.clock(), text = (if a then a.name else arg.agent) .. " no longer offers " .. arg.model, kind = "info" })
				return
			end
		end
		if H.chat:peek() == nil then
			mock.new_chat({ agent = arg.agent })
		end
		local first = if a and #a.models > 0 then a.models[1].id else nil
		editChat(function(c)
			c.agent, c.model, c.effort = arg.agent, arg.model, arg.effort
			c.model_used = arg.model or first
		end)
	end
	mock.set_effort = function(effort: string?)
		editChat(function(c)
			c.effort = effort
		end)
	end
	mock.set_chat_full_access = function(on: boolean)
		editChat(function(c)
			c.chat_full_access = on
			c.full_access = on or H.permission_mode:peek() == "full"
		end)
	end
	mock.save_loadouts = function(list: { any })
		H.loadouts:set(list)
	end
	mock.agent_fullscreen = mock.agent_fullscreen or function() end

	-- A long conversation: the panel opens at its end.
	local function longConversation(): { any }
		local msgs = {}
		local id = 0
		local function add(m: any)
			id += 1
			m.id = id
			table.insert(msgs, m)
		end
		for i = 1, 6 do
			add({ role = "user", text = "Step " .. i .. ": check the next airline for Lisbon flights in March" })
			add({ role = "tool", tool = "mcp__kite__open", text = "https://www.airline" .. i .. ".com/flights", detail = "url: https://www.airline" .. i .. ".com/flights" })
			add({ role = "tool", tool = "mcp__kite__read", text = "page text", detail = "→ 4,210 characters" })
			add({ role = "assistant", text = "Airline " .. i .. ": the cheapest direct flight is **€" .. (180 + i * 7) .. "** on Mar " .. (10 + i) .. "." })
		end
		add({ role = "user", text = "Which one is best overall?" })
		add({ role = "assistant", text = "**TAP on Mar 14** at €187: direct, 2h40, and a checked bag is included. I added it to `flights.csv`." })
		return msgs
	end

	local before = mock.scenario
	mock.scenario = function(name: string)
		local width = tonumber(name)
		if width then
			before("working")
			return
		elseif name == "history" then
			before("conversation")
			editChat(function(c)
				c.title = "Compare flight prices to Lisbon"
				c.messages = longConversation()
			end)
			return
		elseif string.sub(name, 1, 8) == "loadouts" then
			-- "loadouts" (High) or "loadouts-low", "loadouts-max"…: the popover at that effort; "loadouts-models":
			-- its models view.
			before("empty")
			local effort = string.match(name, "^loadouts%-(%a+)$")
			editChat(function(c)
				c.model, c.model_used = "claude-opus-5-5", "claude-opus-5-5"
				c.effort = if effort and effort ~= "models" then effort else "high"
			end)
			return
		end
		before(name)
		editChat(function(c)
			c.effort = if c.agent == "claude-code" then "high" else nil
			c.model = if c.agent == "claude-code" then "claude-opus-5-5" else c.model
			c.model_used = c.model
		end)
	end
end
