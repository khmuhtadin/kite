--!strict
-- Settings, in a dialog: OpenAI-compatible providers (name, base URL, model, API key to the Keychain), the agents
-- found on this Mac and whether they're signed in, the local MCP server other agents can use, and permissions.
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Field = require("../kit/field")
local Toggle = require("../kit/toggle")
local Toast = require("../kit/toast")
local Dialog = require("../kit/dialog")
local H = require("../host")
local Safety = require("./settings_safety")

local C = T.color
local Settings = {}

Settings.open = ui.state("settings_open", false)
Settings.MCP_LINE = "claude mcp add kite -- kite mcp"

local function section(title: string, note: string?, ...: any): any
	return ui.column {
		gap = 10,
		ui.column {
			gap = 3,
			ui.text { title, weight = 600, text_size = T.type.label.size },
			if note then ui.text { note, color = C.text_muted, text_size = T.type.small.size, wrap = true, line_height = 17 } else nil,
		},
		...,
	}
end

local function group(...: any): any
	return ui.column {
		rounded = T.radius.lg,
		border = 1,
		border_color = C.line_subtle,
		bg = C.page,
		...,
	}
end

local function dot(on: boolean): any
	return ui.div { w = 7, h = 7, shrink = 0, rounded = T.radius.pill, bg = if on then C.done else C.text_faint }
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
		px = 12,
		py = 10,
		gap = 10,
		items = "center",
		ui.column {
			grow = 1,
			gap = 2,
			ui.row {
				gap = 8,
				items = "center",
				ui.text { p.name, weight = 500 },
				ui.text {
					if p.has_key then "Key in Keychain" else "No key",
					text_size = 10.5,
					px = 6,
					py = 1,
					rounded = T.radius.xs,
					bg = if p.has_key then C.orb_done else C.raised,
					color = if p.has_key then C.done else C.text_muted,
				},
			},
			ui.text { p.base_url .. "  ·  " .. p.model, color = C.text_muted, text_size = T.type.small.size, truncate = true, font = T.font.mono },
		},
		B.icon { icon = "pencil", tooltip = "Edit", size = 14, on_click = function()
			fill(p)
		end },
		B.icon { icon = "trash", tooltip = "Remove", size = 14, on_click = function()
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
		table.insert(presets, B.button { p.name, tone = "ghost", size = "sm", on_click = function()
			fill(p)
		end })
	end
	return section(
		"Providers",
		"Any OpenAI-compatible endpoint. Kite runs a small agent loop over it with the same file, shell and browser tools.",
		group(ui.each(H.providers, providerRow, {
			key = function(p: any)
				return p.name
			end,
			enter = { opacity = { 0, 1 }, duration = T.motion.medium },
			exit = { opacity = { 1, 0 }, duration = T.motion.exit },
		})),
		ui.column {
			gap = 10,
			p = 12,
			rounded = T.radius.lg,
			bg = C.inset,
			ui.row { gap = 4, items = "center", ui.text { "Start from", color = C.text_muted, text_size = T.type.small.size, mr = 4 }, table.unpack(presets) },
			ui.row { gap = 10, Field { label = "Name", value = form.name, placeholder = "OpenRouter", grow = 1 }, Field { label = "Model", value = form.model, placeholder = "provider/model", mono = true, grow = 1 } },
			Field { label = "Base URL", value = form.base_url, placeholder = "https://…/v1", mono = true },
			Field { label = "API key", value = form.api_key, placeholder = "Stored in the macOS Keychain", secure = true },
			ui.row {
				justify = "end",
				gap = 6,
				B.button { "Clear", tone = "ghost", size = "sm", on_click = function()
					fill({ name = "", base_url = "", model = "" })
				end },
				B.button {
					"Save provider",
					tone = "primary",
					size = "sm",
					opacity = ui.tween(canSave, { from = 0.4, to = 1, duration = T.motion.fast }),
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
		}
	)
end

-- ── Agents ──────────────────────────────────────────────────────────────────────────────────────────────────────
local function agentRow(a: any): any
	local signedIn = a.signed_in ~= false
	return ui.row {
		h = 40,
		px = 12,
		gap = 10,
		items = "center",
		dot(signedIn),
		ui.text { a.name, weight = 500 },
		ui.text { a.version or "", color = C.text_muted, text_size = T.type.small.size, font = T.font.mono },
		ui.div { grow = 1 },
		ui.text {
			if signedIn then "Signed in" else "Not signed in",
			color = if signedIn then C.text_secondary else C.warning,
			text_size = T.type.small.size,
		},
	}
end

local function agents(): any
	return section(
		"Agents",
		"Installed agents Kite found on this Mac. They run with their own tools; Kite is the only approval prompt.",
		group(ui.each(H.agents, agentRow, {
			key = function(a: any)
				return a.id
			end,
		}))
	)
end

-- ── MCP ─────────────────────────────────────────────────────────────────────────────────────────────────────────
local function mcp(): any
	return section(
		"Browser tools over MCP",
		"Other agents can drive Kite's tabs through its local MCP server. Add it to Claude Code with:",
		ui.row {
			h = 40,
			pl = 12,
			pr = 4,
			gap = 10,
			items = "center",
			rounded = T.radius.lg,
			bg = C.inset,
			border = 1,
			border_color = C.line_subtle,
			ui.text { "$", color = C.text_faint, font = T.font.mono, text_size = T.type.mono.size },
			ui.text { Settings.MCP_LINE, grow = 1, font = T.font.mono, text_size = T.type.mono.size, selectable = true, truncate = true },
			B.button { "Copy", tone = "ghost", size = "sm", icon = "copy", on_click = function()
				ui.clipboard.write(Settings.MCP_LINE)
				Toast.show("Copied to the clipboard", { kind = "success" })
			end },
		},
		ui.row {
			gap = 8,
			items = "center",
			ui.div { w = 7, h = 7, rounded = T.radius.pill, bg = function()
				return if H.mcp:get().running then C.done else C.text_faint
			end },
			ui.text {
				function()
					local m = H.mcp:get()
					return if m.running then "Listening on 127.0.0.1:" .. m.port else "Not running"
				end,
				color = C.text_secondary,
				text_size = T.type.small.size,
				font = T.font.mono,
			},
		}
	)
end

-- ── Permissions ─────────────────────────────────────────────────────────────────────────────────────────────────
local function permissions(): any
	return section(
		"Permissions",
		nil,
		group(ui.row {
			px = 12,
			py = 12,
			gap = 12,
			items = "center",
			ui.column {
				grow = 1,
				gap = 3,
				ui.text { "Ask before writing in the project folder", weight = 500 },
				ui.text {
					"Reads are never asked. Writes outside the project, shell commands, sending and paying always are.",
					color = C.text_muted,
					text_size = T.type.small.size,
					wrap = true,
					line_height = 17,
				},
			},
			Toggle {
				label = "Ask before writing in the project folder",
				on = function()
					return H.write_in_project:get() == "ask"
				end,
				on_change = function(on: boolean)
					H.act("set_write_in_project", if on then "ask" else "allow")
				end,
			},
		})
	)
end

-- ── Import ──────────────────────────────────────────────────────────────────────────────────────────────────────
local function import(): any
	local function browserRow(b: { id: string, name: string, cookies: boolean? }): any
		return ui.row {
			h = 44,
			px = 12,
			gap = 10,
			items = "center",
			Icons.icon("globe", 15),
			ui.text { b.name, weight = 500, grow = 1 },
			if b.cookies
				then B.button { "Import sign-ins", tone = "ghost", size = "sm", icon = "key", on_click = function()
					H.act("import_cookies", { from = b.id })
					Toast.show("macOS asks once for " .. b.name .. "'s Keychain password…")
				end }
				else nil,
			B.button { "Import", tone = "ghost", size = "sm", icon = "download", on_click = function()
				H.act("import_browser", { from = b.id })
				Toast.show("Importing from " .. b.name .. "…")
			end },
		}
	end
	return section(
		"Import",
		"Bring bookmarks and history over from another browser on this Mac (every profile). The omnibox suggests from them as you type.",
		ui.show(function()
			return #H.browsers:get() > 0
		end, function()
			return group(ui.each(H.browsers, browserRow, {
				key = function(b: any)
					return b.id
				end,
			}))
		end, function()
			return ui.text { "No other browser found on this Mac.", color = C.text_muted, text_size = T.type.small.size }
		end)
	)
end

-- The settings content alone (the gallery shows it outside the dialog too): sections in a list at the left, the
-- chosen one at the right.
Settings.page = ui.state("settings_page", "providers")
local PAGES = {
	{ id = "providers", label = "Providers", icon = "plug", build = providers },
	{ id = "agents", label = "Agents", icon = "sparkle", build = agents },
	{ id = "mcp", label = "MCP", icon = "terminal", build = mcp },
	{ id = "permissions", label = "Permissions", icon = "shield", build = permissions },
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
		table.insert(nav, B.pressable {
			press_scale = 1,
			h = 30,
			px = 10,
			gap = 9,
			rounded = T.radius.md,
			focusable = true,
			role = "tab",
			label = p.label,
			color = function()
				return if Settings.page:get() == p.id then C.text else C.text_secondary
			end,
			bg = function()
				return if Settings.page:get() == p.id then C.selected else C.clear
			end,
			hover = { bg = C.raised },
			on_click = function()
				Settings.page:set(p.id)
			end,
			Icons.icon(p.icon, 15),
			ui.text { p.label },
		})
	end
	return ui.row {
		grow = 1,
		w_full = true,
		min_h = 0,
		ui.column {
			w = 168,
			shrink = 0,
			p = 10,
			gap = 2,
			border_sides = { 0, 1, 0, 0 },
			border_color = C.line_subtle,
			role = "tablist",
			table.unpack(nav),
		},
		ui.presence(Settings.page, function(id: string)
			return ui.scroll {
				grow = 1,
				ui.column { p = 20, builders[id]() },
			}
		end, {
			grow = 1,
			mode = "wait",
			enter = { opacity = { 0, 1 }, y = { 4, 0 }, duration = T.motion.base, ease = T.motion.ease.out },
			exit = { opacity = { 1, 0 }, duration = T.motion.exit, ease = T.motion.ease.exit },
		}),
	}
end

function Settings.dialog(): any
	return Dialog {
		open = Settings.open,
		title = "Settings",
		w = 720,
		h = 600,
		Settings.content(),
	}
end

return Settings
