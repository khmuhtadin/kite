--!strict
-- Settings › MCP servers (Kite's own server other agents can use, one-click setup for Claude Code and Codex, and the
-- user's own MCP servers over stdio or http) and Settings › Import (everything from another browser, with what came over).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Field = require("../kit/field")
local Segmented = require("../kit/segmented")
local Toast = require("../kit/toast")
local H = require("../host")
local Names = require("./agent/names")
local K = require("./settings_kit")
local Profiles = require("./profiles")
local Icons = require("../kit/icons")
local Orb = require("../kit/orb")

local C, M = T.color, T.motion
local P = {}

P.MCP_LINE = "claude mcp add kite -- kite mcp"

local function externalRow(id: string, name: string): any
	local on = ui.computed(function()
		return H.external:get()[id] == true
	end)
	return K.row {
		lead = Names.chip(H.agent(id) or { id = id, name = name, kind = "acp", models = {} }, 34, C.card),
		title = "Use Kite with " .. name,
		note = function()
			return if on:get()
				then "It drives your tabs through Kite and asks you here."
				else "Adds Kite's MCP bridge and browser skill to its config."
		end,
		control = ui.show(on, function()
			return ui.row {
				gap = 8,
				items = "center",
				K.pill("Connected", C.done, C.orb_done),
				B.button { "Disconnect", tone = "ghost", size = "sm", on_click = function()
					H.act("disconnect_external", { agent = id })
				end },
			}
		end, function()
			return B.button { "Connect", size = "sm", icon = "link", on_click = function()
				H.act("connect_external", { agent = id })
			end }
		end),
	}
end

local server = {
	name = ui.state("mcp_name", ""),
	kind = ui.state("mcp_kind", "stdio"),
	target = ui.state("mcp_target", ""),
	env = ui.state("mcp_env", ""),
}

local function serverRow(s: { name: string, command: string, url: string, env_keys: { string } }): any
	local http = s.command == ""
	local keys = {}
	for _, k in s.env_keys do
		table.insert(keys, ui.text {
			k,
			px = 6,
			h = 20,
			rounded = T.radius.xs,
			bg = C.inset,
			border = 1,
			border_color = C.line_subtle,
			font = T.font.mono,
			text_size = 11,
			color = C.text_secondary,
		})
	end
	return ui.row {
		px = 16,
		py = 13,
		gap = 14,
		items = "center",
		K.iconTile(if http then "globe" else "terminal", C.accent_text, C.accent_wash),
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 5,
			ui.row {
				gap = 8,
				items = "center",
				ui.text { s.name, weight = 500, text_size = T.type.label.size + 0.5 },
				K.pill(if http then "http" else "stdio", C.text_muted, C.raised),
			},
			ui.text { if http then s.url else s.command, color = C.text_muted, text_size = T.type.small.size, truncate = true, font = T.font.mono },
			if #keys > 0 then ui.row { gap = 4, table.unpack(keys) } else nil,
		},
		B.icon { icon = "trash", tooltip = "Remove", size = 15, on_click = function()
			H.act("remove_mcp_server", s.name)
			Toast.show("Removed " .. s.name)
		end },
	}
end

local function saveServer()
	local name = server.name:peek()
	local target = server.target:peek()
	if not string.match(name, "^[%w_%-]+$") or target == "" then
		Toast.show("A name (letters, digits, - and _) and a command or URL", { kind = "error" })
		return
	end
	local env: { [string]: string } = {}
	for line in string.gmatch(server.env:peek(), "[^\n]+") do
		local k, v = string.match(line, "^%s*([%w_]+)%s*=%s*(.-)%s*$")
		if k then
			env[k] = v
		end
	end
	local http = server.kind:peek() == "http"
	H.act("save_mcp_server", { name = name, command = if http then nil else target, url = if http then target else nil, env = env })
	Toast.show("Saved " .. name, { kind = "success" })
	server.name:set("")
	server.target:set("")
	server.env:set("")
end

local function serverForm(): any
	return K.card({
		ui.column {
			px = 16,
			py = 16,
			gap = 14,
			ui.row {
				gap = 12,
				items = "end",
				Field { label = "Name", value = server.name, placeholder = "github", mono = true, grow = 1 },
				Segmented {
					label = "Transport",
					value = function()
						return server.kind:get()
					end,
					on_pick = function(v: any)
						server.kind:set(v)
					end,
					options = { { "stdio", "Command" }, { "http", "HTTP" } },
				},
			},
			ui.switch(function()
				return server.kind:get()
			end, {
				stdio = function()
					return Field { label = "Command", value = server.target, placeholder = "npx -y @modelcontextprotocol/server-github", mono = true }
				end,
				http = function()
					return Field { label = "URL", value = server.target, placeholder = "https://mcp.example.com/mcp", mono = true }
				end,
			}),
			ui.column {
				gap = 7,
				ui.text { "Environment", color = C.text_secondary, text_size = T.type.label.size, weight = T.type.label.weight },
				K.textarea { label = "Environment", value = server.env, placeholder = "GITHUB_TOKEN=ghp_…", h = 64, mono = true },
				ui.text { "One KEY=value a line. Values stay on this Mac and are never shown again.", color = C.text_muted, text_size = T.type.small.size },
			},
		},
		ui.row {
			px = 16,
			py = 12,
			justify = "end",
			bg = C.window,
			B.button { "Add server", tone = "primary", icon = "plus", on_click = saveServer },
		},
	})
end

function P.mcp(): any
	return K.page(
		"MCP servers",
		"Kite serves its tabs to other agents, and gives its own agents the MCP servers you add. Their tools ask before each use.",
		K.label("Kite's server"),
		K.card({
			K.row {
				lead = K.iconTile("kite", C.accent_text, C.accent_wash),
				title = "Kite MCP",
				mono_note = true,
				note = function()
					local m = H.mcp:get()
					return if m.running then "127.0.0.1:" .. m.port .. "  ·  token in mcp.json" else "Starts with Kite (off while Kite AI is off)"
				end,
				control = ui.switch(function()
					return if H.mcp:get().running then "on" else "off"
				end, {
					on = K.pill("Listening", C.done, C.orb_done),
					off = K.pill("Not running", C.text_muted, C.raised),
				}),
			},
			K.row {
				lead = K.iconTile("terminal"),
				title = "The kite command",
				mono_note = true,
				note = "kite \"task\"  ·  kite session list",
				control = ui.show(H.cli_installed, function()
					return K.pill("Installed", C.done, C.orb_done)
				end, function()
					return B.button { "Install kite command", size = "sm", icon = "terminal", on_click = function()
						H.act("install_cli")
					end }
				end),
			},
			externalRow("claude-code", "Claude Code"),
			externalRow("codex", "Codex"),
			ui.column {
				px = 16,
				py = 14,
				gap = 8,
				ui.text { "Or by hand, for any MCP client", text_size = T.type.small.size, color = C.text_secondary, weight = 500 },
				ui.row {
					h = 40,
					pl = 14,
					pr = 5,
					gap = 10,
					items = "center",
					rounded = T.radius.md,
					bg = C.inset,
					border = 1,
					border_color = C.line_subtle,
					ui.text { "$", color = C.accent_text, font = T.font.mono, text_size = T.type.mono.size },
					ui.text { P.MCP_LINE, grow = 1, font = T.font.mono, text_size = T.type.mono.size, selectable = true, truncate = true },
					B.button { "Copy", size = "sm", icon = "copy", on_click = function()
						ui.clipboard.write(P.MCP_LINE)
						Toast.show("Copied to the clipboard", { kind = "success" })
					end },
				},
			},
		}),
		K.label("Your servers"),
		ui.show(function()
			return #H.mcp_servers:get() > 0
		end, function()
			return K.listCard(H.mcp_servers, serverRow, function(s: any)
				return s.name
			end)
		end, function()
			return K.emptyNote("No servers yet", "Add one below: a command Kite starts (stdio) or an http URL.")
		end),
		K.label("Add a server"),
		serverForm()
	)
end

-- ── Import ──────────────────────────────────────────────────────────────────────────────────────────────────────
-- The profile imported sign-ins go to.
local importProfile = ui.state("import_profile", "default")

local STEPS: { [string]: string } = {
	bookmarks = "Bookmarks…",
	history = "History…",
	extensions = "Extensions…",
	passwords = "Passwords · macOS asks for the Keychain…",
	cookies = "Sign-ins…",
}
-- (kind, one, many, its name when it failed).
local KINDS = {
	{ "bookmarks", "new bookmark", "new bookmarks", "Bookmarks" },
	{ "history", "new history entry", "new history entries", "History" },
	{ "passwords", "new password", "new passwords", "Passwords" },
	{ "cookies", "sign-in cookie", "sign-in cookies", "Sign-ins" },
	{ "extensions", "extension found", "extensions found", "Extensions" },
}

-- 9250 → "9,250".
local function thousands(n: number): string
	local s = tostring(math.floor(n))
	while true do
		local found
		s, found = string.gsub(s, "^(%d+)(%d%d%d)", "%1,%2")
		if found == 0 then
			return s
		end
	end
end

local function importing(id: string): boolean
	local i = H.import:get()
	return i ~= nil and i.running and i.from == id
end

local function browserRow(b: { id: string, name: string, cookies: boolean? }): any
	return K.row {
		lead = K.iconTile(if b.id == "safari" then "compass" else "globe"),
		title = b.name,
		note = function()
			if importing(b.id) then
				return STEPS[(H.import:get() :: any).step] or "Importing…"
			end
			return if b.id == "safari" then "Bookmarks and history · needs Full Disk Access"
				elseif b.cookies then "Bookmarks, history, passwords, sign-ins and extensions, every profile"
				else "Bookmarks and history, every profile"
		end,
		control = ui.show(function()
			return importing(b.id)
		end, function()
			return Orb { status = "working", size = 18 }
		end, function()
			return B.button {
				"Import",
				size = "sm",
				icon = "download",
				opacity = function()
					local i = H.import:get()
					return if i and i.running then 0.4 else 1
				end,
				on_click = function()
					local i = H.import:peek()
					if i and i.running then
						return
					end
					H.act("import_all", { from = b.id, profile = importProfile:peek() })
				end,
			}
		end),
	}
end

-- What the last import brought over: a count per kind, why a kind was skipped, the extensions it found.
local function summary(): any
	return ui.show(function()
		local i = H.import:get()
		return i ~= nil and not i.running
	end, function()
		local i = H.import:peek() :: any
		local rows = {}
		for _, k in KINDS do
			local n = i.counts[k[1]]
			local err = i.errors[k[1]]
			if n ~= nil or err ~= nil then
				table.insert(rows, ui.row {
					px = 16,
					py = 10,
					gap = 12,
					items = "start",
					ui.div {
						mt = 2,
						color = if err then C.warning else C.done,
						Icons.icon(if err then "warning" else "check", 14),
					},
					ui.column {
						grow = 1,
						min_w = 0,
						gap = 3,
						ui.text {
							if n ~= nil then thousands(n) .. " " .. (if n == 1 then k[2] else k[3]) else k[4] .. " not imported",
							weight = 500,
						},
						if err then ui.text { err, color = C.text_muted, text_size = T.type.small.size, wrap = true, line_height = 18 } else nil,
					},
				})
			end
		end
		if #i.extensions > 0 then
			local names = {}
			for _, e in i.extensions do
				table.insert(names, e.name)
			end
			table.insert(rows, ui.column {
				px = 16,
				py = 12,
				gap = 4,
				ui.text { "Extensions in " .. i.name, color = C.text_muted, text_size = T.type.small.size },
				ui.text { table.concat(names, " · "), wrap = true, line_height = 19 },
				ui.text { "Kite can't run extensions yet; install these again when it can.", color = C.text_faint, text_size = T.type.small.size, wrap = true },
			})
		end
		return ui.column {
			gap = 22,
			K.label("Last import · " .. i.name),
			K.card(rows),
		}
	end)
end

function P.import(): any
	return K.page(
		"Import",
		"Bring another browser over from this Mac: bookmarks, history, saved passwords and sign-ins, from every profile. Your other browser is only read, never changed.",
		ui.show(function()
			return #H.profiles:get() > 1
		end, function()
			return K.card({ K.row {
				title = "Sign-ins go to",
				note = "The Kite profile that gets the imported cookies",
				control = Profiles.picker {
					open = ui.state("import_profile_open", false),
					current = function()
						return importProfile:get()
					end,
					pick = function(id: string)
						importProfile:set(id)
					end,
					tooltip = "Profile for imported sign-ins",
				},
			} })
		end),
		ui.show(function()
			return #H.browsers:get() > 0
		end, function()
			return K.listCard(H.browsers, browserRow, function(b: any)
				return b.id
			end)
		end, function()
			return K.emptyNote("No other browser found", "Kite reads Chrome, Arc, Brave, Edge, Vivaldi, Opera, Dia, Comet, Helium, Zen, Firefox, Safari, Aside and Ask.")
		end),
		summary(),
		K.callout("Passwords and sign-ins come from Chromium browsers. macOS asks once for that browser's Keychain password; Kite shows counts, never the values.")
	)
end

return P
