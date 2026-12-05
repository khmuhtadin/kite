--!strict
-- Settings, in a dialog: the agents found on this Mac and whether they're signed in, OpenAI-compatible providers
-- (name, base URL, model, API key to the Keychain), permissions (Full Access among them), the local MCP server other
-- agents can use, and importing from other browsers. A list of pages at the left; each page is a title in the
-- display face, a line on what it's for, and cards of rows (a title, a description, the control at the right).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Field = require("../kit/field")
local Toggle = require("../kit/toggle")
local Toast = require("../kit/toast")
local Dialog = require("../kit/dialog")
local H = require("../host")
local Names = require("./agent/names")
local Safety = require("./settings_safety")

local C, M = T.color, T.motion
local Settings = {}

Settings.open = ui.state("settings_open", false)
Settings.page = ui.state("settings_page", "agents")
Settings.MCP_LINE = "claude mcp add kite -- kite mcp"

-- ── Building blocks ─────────────────────────────────────────────────────────────────────────────────────────────

local function page(title: string, note: string, ...: any): any
	return ui.column {
		gap = 22,
		ui.column {
			gap = 6,
			ui.text { title, font = T.font.display, text_size = T.type.heading.size + 3, weight = T.type.heading.weight },
			ui.text { note, color = C.text_muted, wrap = true, line_height = 21, max_w = 500 },
		},
		...,
	}
end

-- A small tracked label over a card.
local function label(text: string): any
	return ui.text {
		string.upper(text),
		color = C.text_muted,
		text_size = T.type.caps.size,
		weight = T.type.caps.weight,
		letter_spacing = 0.8,
		pl = 2,
		mb = -12,
	}
end

-- Rows in a card, a hairline between each.
local function card(rows: { any }): any
	local node: { [any]: any } = {
		rounded = T.radius.lg,
		border = 1,
		border_color = C.line_subtle,
		bg = C.card,
		overflow = "hidden",
	}
	for i, r in rows do
		if i > 1 then
			table.insert(node, ui.div { h = 1, mx = 16, bg = C.line_subtle })
		end
		table.insert(node, r)
	end
	return ui.column(node)
end

-- A list card over a shared list (`ui.each`); each row draws the hairline under itself.
local function listCard(list: any, build: (any) -> any, key: (any) -> any): any
	return ui.column {
		rounded = T.radius.lg,
		border = 1,
		border_color = C.line_subtle,
		bg = C.card,
		overflow = "hidden",
		ui.each(list, function(item: any)
			return ui.column { build(item), ui.div { h = 1, mx = 16, mb = -1, bg = C.line_subtle } }
		end, {
			key = key,
			enter = { opacity = { 0, 1 }, duration = M.medium },
			exit = { opacity = { 1, 0 }, duration = M.exit },
		}),
	}
end

-- A row: an optional lead (icon, chip), its title and description, and the control at the right.
local function row(props: { title: any, note: any?, lead: any?, control: any? }): any
	return ui.row {
		px = 16,
		py = 14,
		gap = 14,
		items = "center",
		props.lead,
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 4,
			ui.text { props.title, weight = 500, text_size = T.type.label.size + 0.5, truncate = true },
			if props.note
				then ui.text { props.note, color = C.text_muted, text_size = T.type.small.size, wrap = true, line_height = 18 }
				else nil,
		},
		props.control,
	}
end

local function iconTile(icon: string, ink: string?, wash: string?): any
	return ui.div {
		w = 34,
		h = 34,
		shrink = 0,
		rounded = T.radius.md,
		items = "center",
		justify = "center",
		bg = wash or C.raised,
		color = ink or C.text_secondary,
		Icons.icon(icon, 17),
	}
end

-- A status pill: a dot and a word.
local function pill(text: string, ink: string, wash: string): any
	return ui.row {
		h = 24,
		px = 9,
		gap = 6,
		shrink = 0,
		items = "center",
		rounded = T.radius.pill,
		bg = wash,
		ui.div { w = 6, h = 6, rounded = T.radius.pill, bg = ink },
		ui.text { text, color = ink, text_size = T.type.small.size, weight = 500 },
	}
end

local function emptyNote(title: string, note: string): any
	return card({
		ui.column {
			px = 18,
			py = 18,
			gap = 5,
			ui.text { title, weight = 500 },
			ui.text { note, color = C.text_muted, text_size = T.type.small.size, wrap = true, line_height = 18 },
		},
	})
end

-- ── Agents ──────────────────────────────────────────────────────────────────────────────────────────────────────
local function agentRow(a: any): any
	local signedIn = a.signed_in ~= false
	local version = Names.version(a)
	return row {
		lead = Names.chip(a, 34, C.card),
		title = Names.name(a),
		note = if a.kind == "openai" then "Provider · " .. version elseif version ~= "" then "Version " .. version else nil,
		control = if signedIn then pill("Ready", C.done, C.orb_done) else pill("Not signed in", C.warning, C.warning_wash),
	}
end

local function agents(): any
	return ui.show(function()
		return #H.agents:get() > 0
	end, function()
		return page(
			"Agents",
			"Installed agents Kite found on this Mac. They work with their own tools; Kite is the one place they ask you.",
			listCard(H.agents, agentRow, function(a: any)
				return a.id
			end),
			ui.text {
				"Signed out? Run the agent once in a terminal (claude, codex, opencode…) and sign in there; Kite picks it up.",
				color = C.text_faint,
				text_size = T.type.small.size,
				wrap = true,
				line_height = 18,
			}
		)
	end, function()
		return page(
			"Agents",
			"Installed agents Kite found on this Mac.",
			emptyNote("No agents found", "Install Claude Code, Codex or an ACP agent such as OpenCode, then reopen Settings. Or add a provider.")
		)
	end)
end

-- ── Providers ───────────────────────────────────────────────────────────────────────────────────────────────────
local form = {
	name = ui.state("provider_name", ""),
	base_url = ui.state("provider_url", ""),
	model = ui.state("provider_model", ""),
	api_key = ui.state("provider_key", ""),
}
local PRESETS = {
	{ name = "OpenRouter", base_url = "https://openrouter.ai/api/v1", model = "anthropic/claude-sonnet-4.5" },
	{ name = "Ollama", base_url = "http://localhost:11434/v1", model = "qwen3:14b" },
	{ name = "LM Studio", base_url = "http://localhost:1234/v1", model = "local-model" },
}
local function fill(p: { name: string, base_url: string, model: string })
	form.name:set(p.name)
	form.base_url:set(p.base_url)
	form.model:set(p.model)
	form.api_key:set("")
end

local function providerRow(p: { name: string, base_url: string, model: string, has_key: boolean }): any
	return ui.row {
		px = 16,
		py = 13,
		gap = 14,
		items = "center",
		iconTile("plug", C.accent_text, C.accent_wash),
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 4,
			ui.row {
				gap = 8,
				items = "center",
				ui.text { p.name, weight = 500, text_size = T.type.label.size + 0.5 },
				if p.has_key then pill("Key in Keychain", C.done, C.orb_done) else pill("No key", C.text_muted, C.raised),
			},
			ui.text { p.model .. "  ·  " .. p.base_url, color = C.text_muted, text_size = T.type.small.size, truncate = true, font = T.font.mono },
		},
		B.icon { icon = "pencil", tooltip = "Edit", size = 15, on_click = function()
			fill(p)
		end },
		B.icon { icon = "trash", tooltip = "Remove", size = 15, on_click = function()
			H.act("remove_provider", p.name)
			Toast.show("Removed " .. p.name)
		end },
	}
end

local function providers(): any
	local canSave = ui.computed(function()
		return form.name:get() ~= "" and form.base_url:get() ~= "" and form.model:get() ~= ""
	end)
	local presets = {}
	for _, p in PRESETS do
		table.insert(presets, B.button { p.name, size = "sm", on_click = function()
			fill(p)
		end })
	end
	return page(
		"Providers",
		"Any OpenAI-compatible endpoint. Kite runs a small agent loop over it with the same file, shell and browser tools.",
		ui.show(function()
			return #H.providers:get() > 0
		end, function()
			return listCard(H.providers, providerRow, function(p: any)
				return p.name
			end)
		end, function()
			return emptyNote("No providers yet", "Add one below: OpenRouter, a local Ollama or LM Studio, or any /v1 endpoint.")
		end),
		label("Add a provider"),
		card({
			ui.row {
				px = 16,
				pt = 14,
				pb = 12,
				gap = 6,
				items = "center",
				ui.text { "Start from", color = C.text_muted, text_size = T.type.small.size, mr = 4 },
				table.unpack(presets),
			},
			ui.column {
				px = 16,
				py = 16,
				gap = 14,
				ui.row {
					gap = 12,
					Field { label = "Name", value = form.name, placeholder = "OpenRouter", grow = 1 },
					Field { label = "Model", value = form.model, placeholder = "provider/model", mono = true, grow = 1 },
				},
				Field { label = "Base URL", value = form.base_url, placeholder = "https://…/v1", mono = true },
				Field { label = "API key", value = form.api_key, placeholder = "sk-…", secure = true, hint = "Kept in the macOS Keychain, never in a file." },
			},
			ui.row {
				px = 16,
				py = 12,
				gap = 8,
				justify = "end",
				bg = C.window,
				B.button { "Clear", tone = "ghost", on_click = function()
					fill({ name = "", base_url = "", model = "" })
				end },
				B.button {
					"Save provider",
					tone = "primary",
					opacity = ui.tween(canSave, { from = 0.4, to = 1, duration = M.fast }),
					on_click = function()
						if not canSave:peek() then
							return
						end
						local key = form.api_key:peek()
						H.act("save_provider", {
							name = form.name:peek(),
							base_url = form.base_url:peek(),
							model = form.model:peek(),
							api_key = if key ~= "" then key else nil,
						})
						Toast.show("Saved " .. form.name:peek(), { kind = "success" })
						fill({ name = "", base_url = "", model = "" })
					end,
				},
			},
		})
	)
end

-- ── Permissions ─────────────────────────────────────────────────────────────────────────────────────────────────
local function permissions(): any
	local full = ui.computed(function()
		return H.permission_mode:get() == "full"
	end)
	return page(
		"Permissions",
		"Reading and writing in the project folder just happen. Reading or writing elsewhere, shell commands, scripts in pages, sending and paying ask you first, on one card. Secrets like ~/.ssh always ask.",
		card({
			row {
				lead = iconTile("pencil"),
				title = "Ask before writing in the project folder",
				note = "Off: the agent edits files in the chat's folder freely. On: every write shows an approval card.",
				control = Toggle {
					label = "Ask before writing in the project folder",
					on = function()
						return H.write_in_project:get() == "ask"
					end,
					on_change = function(on: boolean)
						H.act("set_write_in_project", if on then "ask" else "allow")
					end,
				},
			},
		}),
		label("Danger zone"),
		ui.column {
			rounded = T.radius.lg,
			border = 1,
			border_color = ui.tween(full, { from = C.line_subtle, to = C.danger_line, duration = M.base, ease = M.ease.out }),
			bg = ui.tween(full, { from = C.card, to = C.danger_surface, duration = M.base, ease = M.ease.out }),
			row {
				lead = iconTile("bolt", C.danger_text, C.danger_wash),
				title = "Full Access",
				note = "Agents act without asking. Meant for testing.",
				control = Toggle {
					label = "Full Access",
					tone = "danger",
					on = full,
					on_change = function(on: boolean)
						H.act("set_permission_mode", if on then "full" else "guard")
					end,
				},
			},
			ui.row {
				mx = 16,
				mb = 16,
				px = 12,
				py = 11,
				gap = 10,
				items = "start",
				rounded = T.radius.md,
				bg = C.danger_wash,
				border = 1,
				border_color = C.danger_line,
				color = C.danger_text,
				ui.div { mt = 2, Icons.icon("warning", 15) },
				ui.text {
					"With Full Access on, every agent action runs without your approval: shell commands (rm included), "
						.. "writes anywhere on this Mac, sending messages and payments. Turn it on only in a folder you can lose.",
					grow = 1,
					wrap = true,
					line_height = 19,
					text_size = T.type.small.size,
				},
			},
		}
	)
end

-- ── MCP ─────────────────────────────────────────────────────────────────────────────────────────────────────────
local function mcp(): any
	return page(
		"Browser tools over MCP",
		"Other agents can drive Kite's tabs, signed-in sites included, through its local MCP server. What they do still asks you here.",
		card({
			row {
				lead = iconTile("plug", C.accent_text, C.accent_wash),
				title = "Local MCP server",
				note = function()
					local m = H.mcp:get()
					return if m.running then "127.0.0.1:" .. m.port .. " · token in mcp.json" else "Starts with Kite"
				end,
				control = ui.switch(function()
					return if H.mcp:get().running then "on" else "off"
				end, {
					on = pill("Listening", C.done, C.orb_done),
					off = pill("Not running", C.text_muted, C.raised),
				}),
			},
			ui.column {
				px = 16,
				py = 14,
				gap = 8,
				ui.text { "Add it to Claude Code", text_size = T.type.small.size, color = C.text_secondary, weight = 500 },
				ui.row {
					h = 42,
					pl = 14,
					pr = 5,
					gap = 10,
					items = "center",
					rounded = T.radius.md,
					bg = C.inset,
					border = 1,
					border_color = C.line_subtle,
					ui.text { "$", color = C.accent_text, font = T.font.mono, text_size = T.type.mono.size },
					ui.text { Settings.MCP_LINE, grow = 1, font = T.font.mono, text_size = T.type.mono.size, selectable = true, truncate = true },
					B.button { "Copy", size = "sm", icon = "copy", on_click = function()
						ui.clipboard.write(Settings.MCP_LINE)
						Toast.show("Copied to the clipboard", { kind = "success" })
					end },
				},
			},
		})
	)
end

-- ── Import ──────────────────────────────────────────────────────────────────────────────────────────────────────
local function browserRow(b: { id: string, name: string, cookies: boolean? }): any
	return row {
		lead = iconTile("globe"),
		title = b.name,
		note = "Bookmarks and history, every profile",
		control = ui.row {
			gap = 6,
			items = "center",
			if b.cookies
				then B.button { "Import sign-ins", tone = "ghost", size = "sm", icon = "key", on_click = function()
					H.act("import_cookies", { from = b.id })
					Toast.show("macOS asks once for " .. b.name .. "'s Keychain password…")
				end }
				else nil,
			B.button { "Import", size = "sm", icon = "download", on_click = function()
				H.act("import_browser", { from = b.id })
				Toast.show("Importing from " .. b.name .. "…")
			end },
		},
	}
end

local function import(): any
	return page(
		"Import",
		"Bring bookmarks and history over from another browser on this Mac. The omnibox suggests from them as you type.",
		ui.show(function()
			return #H.browsers:get() > 0
		end, function()
			return listCard(H.browsers, browserRow, function(b: any)
				return b.id
			end)
		end, function()
			return emptyNote("No other browser found", "Kite reads Chrome, Arc, Brave, Aside and Ask profiles on this Mac.")
		end)
	)
end

-- The settings content alone (the gallery shows it outside the dialog too): pages in a list at the left, the chosen
-- one at the right.
local PAGES = {
	{ id = "agents", label = "Agents", icon = "sparkle", build = agents },
	{ id = "providers", label = "Providers", icon = "plug", build = providers },
	{ id = "permissions", label = "Permissions", icon = "shield", build = permissions },
	{ id = "mcp", label = "MCP", icon = "terminal", build = mcp },
	{ id = "import", label = "Import", icon = "download", build = import },
	{ id = "checks", label = "Checks", icon = "shield", build = Safety.checks },
	{ id = "bin", label = "Bin", icon = "trash", build = Safety.bin },
	{ id = "appearance", label = "Appearance", icon = "eye", build = Safety.appearance },
}

function Settings.content(): any
	local nav = {}
	local builders: { [string]: () -> any } = {}
	for _, p in PAGES do
		builders[p.id] = p.build
		local current = ui.computed(function()
			return Settings.page:get() == p.id
		end)
		table.insert(nav, B.pressable {
			press_scale = 1,
			h = 36,
			px = 10,
			gap = 10,
			rounded = T.radius.md,
			focusable = true,
			role = "tab",
			label = p.label,
			color = ui.tween(current, { from = C.text_secondary, to = C.text, duration = M.fast }),
			bg = ui.tween(current, { from = C.clear, to = C.selected, duration = M.fast }),
			hover = { bg = C.raised },
			on_click = function()
				Settings.page:set(p.id)
			end,
			ui.div {
				color = ui.tween(current, { from = C.text_muted, to = C.accent_text, duration = M.fast }),
				Icons.icon(p.icon, 16),
			},
			ui.text { p.label, weight = 500, grow = 1 },
			-- Full Access on: a red dot by Permissions.
			if p.id == "permissions"
				then ui.show(function()
					return H.permission_mode:get() == "full"
				end, function()
					return ui.div { w = 7, h = 7, rounded = T.radius.pill, bg = C.danger }
				end)
				else nil,
		})
	end
	return ui.row {
		grow = 1,
		w_full = true,
		min_h = 0,
		ui.column {
			w = 200,
			shrink = 0,
			px = 10,
			pt = 18,
			pb = 12,
			gap = 2,
			bg = C.window,
			border_sides = { 0, 1, 0, 0 },
			border_color = C.line_subtle,
			role = "tablist",
			ui.row {
				px = 10,
				pb = 18,
				gap = 9,
				items = "center",
				ui.div { color = C.accent, Icons.icon("kite", 20) },
				ui.text { "Settings", font = T.font.display, text_size = T.type.heading.size, weight = T.type.heading.weight },
			},
			table.unpack(nav),
		},
		ui.column {
			grow = 1,
			min_w = 0,
			relative = true,
			ui.presence(Settings.page, function(id: string)
				return ui.scroll {
					grow = 1,
					ui.column { px = 30, pt = 30, pb = 30, builders[id]() },
				}
			end, {
				grow = 1,
				mode = "wait",
				enter = { opacity = { 0, 1 }, y = { 6, 0 }, duration = M.medium, ease = M.ease.enter },
				exit = { opacity = { 1, 0 }, duration = M.exit, ease = M.ease.exit },
			}),
			ui.div {
				absolute = true,
				top = 12,
				right = 12,
				B.icon { icon = "close", tooltip = "Close", keys = "esc", on_click = function()
					Settings.open:set(false)
				end },
			},
		},
	}
end

function Settings.dialog(): any
	return Dialog {
		open = Settings.open,
		title = "Settings",
		bare = true,
		w = 800,
		h = 640,
		Settings.content(),
	}
end

return Settings
