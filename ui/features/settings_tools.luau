--!strict
-- Settings › MCP servers (the user's own MCP servers over stdio or http, and Kite's own server other agents can use,
-- with one-click setup for Claude Code and Codex).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Field = require("../kit/field")
local Segmented = require("../kit/segmented")
local Toast = require("../kit/toast")
local H = require("../host")
local Names = require("./agent/names")
local K = require("./settings_kit")

local C, M = T.color, T.motion
local P = {}

P.MCP_LINE = "claude mcp add kite -- kite mcp"

local function externalRow(id: string, name: string): any
	local on = ui.computed(function()
		return H.external:get()[id] == true
	end)
	return K.row {
		lead = Names.chip(H.agent(id) or { id = id, name = name, kind = "acp", models = {} }, 28, C.card),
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

local adding = ui.state("mcp_adding", false)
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
		gap = 12,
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

-- The line to add Kite to any MCP client by hand, with Copy.
local function manualLine(): any
	return ui.column {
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
	adding:set(false)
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
			gap = 8,
			justify = "end",
			bg = C.window,
			B.button { "Cancel", tone = "ghost", on_click = function()
				adding:set(false)
			end },
			B.button { "Add server", tone = "primary", icon = "plus", on_click = saveServer },
		},
	})
end

function P.mcp(): any
	return K.page(
		"MCP servers",
		"Tools from other apps that Kite's agents can use in chats, and Kite's own server for agents outside Kite. Their tools ask before each use.",
		K.section {
			title = "Added",
			action = ui.show(adding, function()
				return K.hint("A command Kite starts, or an http URL")
			end, function()
				return K.link { label = "Add server", on_click = function()
					adding:set(true)
				end }
			end),
			ui.show(adding, serverForm),
			ui.show(function()
				return #H.mcp_servers:get() > 0
			end, function()
				return K.listCard(H.mcp_servers, serverRow, function(s: any)
					return s.name
				end)
			end, function()
				return K.emptyNote("No servers yet", "Add one with Add server: a command Kite starts (stdio) or an http URL.")
			end),
		},
		K.section {
			title = "Kite's server",
			action = K.hint("Your tabs, for agents outside Kite"),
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
				externalRow("claude-code", "Claude Code"),
				externalRow("codex", "Codex"),
				manualLine(),
			}),
		}
	)
end

return P
