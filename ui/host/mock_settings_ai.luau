--!strict
-- The mock host's remembered answers and skills folder actions (contract: "Remembered answers", "Skills folder"). Called by mock.luau with its `mock` table.
return function(H: any, mock: { [string]: any })
	H.remembered:set({
		{ category = "shell", subject = "npm test", allow = true },
		{ category = "upload", subject = "https://drive.google.com", allow = true },
		{ category = "write_outside", subject = "~/Downloads/report.pdf", allow = false },
	})
	mock.forget_rule = function(arg: { category: string, subject: string })
		H.remembered:update(function(list)
			for i = #list, 1, -1 do
				if list[i].category == arg.category and list[i].subject == arg.subject then
					table.remove(list, i)
				end
			end
		end)
	end
	-- A skill of the user's own, beside the built-in ones.
	H.skills:insert(1, { name = "weekly-report", description = "Turn the week's chats and tabs into a short report in ~/Reports.", enabled = true, builtin = false })
	mock.skills_refresh = function() end
	mock.skills_reveal = function() end
end
