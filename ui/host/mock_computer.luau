--!strict
-- The mock host's computer use (contract: Computer use): the actions, a sample approval, and the gallery's
-- scenarios. Called by mock.luau with its `mock` table.
return function(H: any, mock: { [string]: any })
	local function set(f: (c: any) -> ())
		H.computer:update(f)
	end

	mock.computer_set_enabled = function(on: boolean)
		set(function(c)
			c.enabled = on
			if on then
				c.accessibility = true
			end
		end)
	end
	mock.computer_permission = function(which: string)
		set(function(c)
			c[which] = true
		end)
	end
	mock.computer_stop = function(_arg: any)
		set(function(c)
			c.active = {}
		end)
		mock.stop_agent()
	end
	mock.computer_deny_add = function(entry: string)
		set(function(c)
			table.insert(c.deny, entry)
		end)
	end
	mock.computer_deny_remove = function(entry: string)
		set(function(c)
			local i = table.find(c.deny, entry)
			if i then
				table.remove(c.deny, i)
			end
		end)
	end
	mock.computer_refresh = function() end

	mock.APPROVALS.computer = { id = "a-computer", category = "computer", headline = "Press “Send” in Mail", rememberable = true,
		preview = "host:preview_a-computer", target = "Send",
		rows = { { label = "Agent", value = "Claude Code" }, { label = "App", value = "Mail (com.apple.mail)" }, { label = "Element", value = "Send" } } }

	-- The gallery: "settings" (on, Screen Recording missing, one addition), "active" (an agent controls Mail), "off".
	function mock.computer(name: string)
		H.computer:set({
			enabled = name ~= "off",
			accessibility = name ~= "off",
			screen_recording = name == "active",
			deny = if name == "settings" then { "com.tinyspeck.slackmacgap", "Messages" } else {},
			active = if name == "active"
				then { { chat = 7, title = "Summarize the Q3 report", app = "Mail", bundle_id = "com.apple.mail", step = "type To", frame = nil } }
				else {},
		})
	end
	mock.computer("off")
end
