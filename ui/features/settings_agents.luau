--!strict
-- Settings › Agents & providers: the agents found on this Mac and whether they're signed in, then OpenAI-compatible
-- providers (name, base URL, model, API key to the Keychain).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Field = require("../kit/field")
local Toast = require("../kit/toast")
local H = require("../host")
local Names = require("./agent/names")
local K = require("./settings_kit")

local C, M = T.color, T.motion
local P = {}

local function agentRow(a: any): any
	local signedIn = a.signed_in ~= false
	local version = Names.version(a)
	return K.row {
		lead = Names.chip(a, 34, C.card),
		title = Names.name(a),
		note = if a.kind == "openai" then "Provider · " .. version elseif version ~= "" then "Version " .. version else nil,
		control = if signedIn then K.pill("Ready", C.done, C.orb_done) else K.pill("Not signed in", C.warning, C.warning_wash),
	}
end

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
P.fill = fill

local function providerRow(p: { name: string, base_url: string, model: string, has_key: boolean }): any
	return ui.row {
		px = 16,
		py = 13,
		gap = 14,
		items = "center",
		K.iconTile("plug", C.accent_text, C.accent_wash),
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 4,
			ui.row {
				gap = 8,
				items = "center",
				ui.text { p.name, weight = 500, text_size = T.type.label.size + 0.5 },
				if p.has_key then K.pill("Key in Keychain", C.done, C.orb_done) else K.pill("No key", C.text_muted, C.raised),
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

local function providerForm(): any
	local canSave = ui.computed(function()
		return form.name:get() ~= "" and form.base_url:get() ~= "" and form.model:get() ~= ""
	end)
	local presets = {}
	for _, p in PRESETS do
		table.insert(presets, B.button { p.name, size = "sm", on_click = function()
			fill(p)
		end })
	end
	return K.card({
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
end

function P.page(): any
	return K.page(
		"Agents & providers",
		"Installed agents Kite found on this Mac, and any OpenAI-compatible endpoint. They work with their own tools; Kite is the one place they ask you.",
		K.label("On this Mac"),
		ui.show(function()
			return #H.agents:get() > 0
		end, function()
			return K.listCard(H.agents, agentRow, function(a: any)
				return a.id
			end)
		end, function()
			return K.emptyNote("No agents found", "Install Claude Code, Codex or an ACP agent such as OpenCode, then reopen Settings. Or add a provider below.")
		end),
		ui.text {
			"Signed out? Run the agent once in a terminal (claude, codex, opencode…) and sign in there; Kite picks it up.",
			color = C.text_faint,
			text_size = T.type.small.size,
			wrap = true,
			line_height = 18,
			mt = -10,
		},
		K.label("Providers"),
		ui.show(function()
			return #H.providers:get() > 0
		end, function()
			return K.listCard(H.providers, providerRow, function(p: any)
				return p.name
			end)
		end, function()
			return K.emptyNote("No providers yet", "Add one below: OpenRouter, a local Ollama or LM Studio, or any /v1 endpoint.")
		end),
		K.label("Add a provider"),
		providerForm()
	)
end

return P
