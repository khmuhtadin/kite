--!strict
-- kite-perm categories as the interface shows them: a short label, an icon, a tint ("danger" red for the
-- destructive ones, nil the accent), and a line for Settings › Permissions. Shared by the approval card and Settings.
local T = require("../../kit/tokens")

local C = T.color
local Cat = {}

export type Info = { label: string, icon: string, tint: string?, title: string, note: string }

Cat.list = {
	read = { label = "Read", icon = "eye", title = "Reading files", note = "Files in the project folder." },
	read_outside = { label = "Read · outside project", icon = "eye", title = "Reading outside the project", note = "Any file elsewhere on this Mac." },
	write_in_project = { label = "Write · project", icon = "pencil", title = "Writing in the project folder", note = "Creating and editing files in the chat's folder." },
	write_outside = { label = "Write · outside project", icon = "pencil", title = "Writing outside the project", note = "Files anywhere else on this Mac." },
	write_config = { label = "Config", icon = "gear", tint = "danger", title = "Changing agent, git or shell settings", note = "~/.zshrc, ~/.gitconfig, ~/.claude and the like." },
	shell = { label = "Shell", icon = "terminal", title = "Running commands", note = "Commands in a shell, in the project folder." },
	shell_destructive = { label = "Destructive", icon = "warning", tint = "danger", title = "Destructive commands", note = "rm -rf, force push, dropping data." },
	send = { label = "Send", icon = "mail", tint = "danger", title = "Sending messages, posts and emails", note = "Anything other people will see." },
	pay = { label = "Payment", icon = "card", tint = "danger", title = "Payments", note = "Checkout, transfers, subscriptions." },
	signin = { label = "Sign in", icon = "key", title = "Signing in", note = "Using your saved sign-ins on a site." },
	browse = { label = "Browse", icon = "globe", title = "Browsing", note = "Opening and reading pages in tabs." },
	script = { label = "Page script", icon = "terminal", title = "Running JavaScript in pages", note = "Code in a signed-in page can do what you can." },
	request = { label = "Request", icon = "link", title = "Web requests", note = "Calling a site or API directly, outside a tab." },
	upload = { label = "Upload", icon = "arrow_up", title = "Uploading project files", note = "Files from the project folder put on a site, asked once per site." },
	submit_new_site = { label = "New site", icon = "globe", title = "Forms on new sites", note = "Submitting a form on a site you never visited before today." },
	kite_settings = { label = "Kite settings", icon = "kite", title = "Changing Kite", note = "Providers, imports and Kite's own settings." },
	computer = { label = "Computer use", icon = "pointer", tint = "danger", title = "Controlling other apps", note = "Pressing, typing and reading in other Mac apps." },
	tasks = { label = "Outside task", icon = "terminal", title = "Tasks from outside Kite", note = "The kite command or another agent starting chats here." },
} :: { [string]: Info }

function Cat.info(category: string): Info
	return Cat.list[category] or { label = category, icon = "shield", title = category, note = "" }
end

-- Read from the tokens at each call, so a theme switch recolours the card.
function Cat.tint(category: string): { ink: string, wash: string, line: string, surface: string }
	if Cat.info(category).tint == "danger" then
		return { ink = C.danger, wash = C.danger_wash, line = C.danger, surface = C.elevated }
	end
	return { ink = C.text_muted, wash = C.accent_wash, line = C.accent_line, surface = C.elevated }
end

return Cat
