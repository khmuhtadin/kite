--!strict
-- kite-perm categories as the interface shows them: a short label, an icon, a tint ("danger" red, "warning" gold,
-- "info" blue, nil neutral), and a line for Settings › Permissions. Shared by the approval card and Settings.
local T = require("../../kit/tokens")

local C = T.color
local Cat = {}

export type Info = { label: string, icon: string, tint: string?, title: string, note: string }

Cat.list = {
	read = { label = "Read", icon = "eye", title = "Reading files", note = "Files in the project folder." },
	read_outside = { label = "Read · outside project", icon = "eye", tint = "info", title = "Reading outside the project", note = "Any file elsewhere on this Mac." },
	write_in_project = { label = "Write · project", icon = "pencil", title = "Writing in the project folder", note = "Creating and editing files in the chat's folder." },
	write_outside = { label = "Write · outside project", icon = "pencil", tint = "warning", title = "Writing outside the project", note = "Files anywhere else on this Mac." },
	write_config = { label = "Config", icon = "gear", tint = "danger", title = "Changing agent, git or shell settings", note = "~/.zshrc, ~/.gitconfig, ~/.claude and the like." },
	shell = { label = "Shell", icon = "terminal", title = "Running commands", note = "Commands in a shell, in the project folder." },
	shell_destructive = { label = "Destructive", icon = "warning", tint = "danger", title = "Destructive commands", note = "rm -rf, force push, dropping data." },
	send = { label = "Send", icon = "mail", tint = "warning", title = "Sending messages, posts and emails", note = "Anything other people will see." },
	pay = { label = "Payment", icon = "card", tint = "danger", title = "Payments", note = "Checkout, transfers, subscriptions." },
	signin = { label = "Sign in", icon = "key", tint = "info", title = "Signing in", note = "Using your saved sign-ins on a site." },
	browse = { label = "Browse", icon = "globe", title = "Browsing", note = "Opening and reading pages in tabs." },
	script = { label = "Page script", icon = "terminal", tint = "warning", title = "Running JavaScript in pages", note = "Code in a signed-in page can do what you can." },
	request = { label = "Request", icon = "link", tint = "warning", title = "Web requests", note = "Calling a site or API directly, outside a tab." },
	upload = { label = "Upload", icon = "arrow_up", tint = "warning", title = "Uploading project files", note = "Files from the project folder put on a site, asked once per site." },
	submit_new_site = { label = "New site", icon = "globe", tint = "warning", title = "Forms on new sites", note = "Submitting a form on a site you never visited before today." },
	kite_settings = { label = "Kite settings", icon = "kite", tint = "warning", title = "Changing Kite", note = "Providers, imports and Kite's own settings." },
	computer = { label = "Computer use", icon = "pointer", tint = "danger", title = "Controlling other apps", note = "Pressing, typing and reading in other Mac apps." },
	tasks = { label = "Outside task", icon = "terminal", tint = "info", title = "Tasks from outside Kite", note = "The kite command or another agent starting chats here." },
} :: { [string]: Info }

function Cat.info(category: string): Info
	return Cat.list[category] or { label = category, icon = "shield", title = category, note = "" }
end

-- Read from the tokens at each call, so a theme switch recolours the card.
function Cat.tint(category: string): { ink: string, wash: string, line: string, surface: string }
	local tint = Cat.info(category).tint
	if tint == "danger" then
		return { ink = C.danger_text, wash = C.danger_wash, line = C.danger_line, surface = C.danger_surface }
	elseif tint == "warning" then
		return { ink = C.warning, wash = C.warning_wash, line = C.warning_line, surface = C.warning_surface }
	elseif tint == "info" then
		return {
			ink = C.question,
			wash = T.oklch(0.74, 0.12, 240, 0.12),
			line = T.oklch(0.74, 0.12, 240, 0.36),
			surface = if T.dark then T.oklch(0.225, 0.025, 240) else T.oklch(0.965, 0.02, 240),
		}
	end
	return { ink = C.accent_text, wash = C.accent_wash, line = C.line, surface = C.elevated }
end

return Cat
