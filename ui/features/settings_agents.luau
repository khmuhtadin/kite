--!strict
-- Settings › Providers, laid out as Ask's: Plans (the agents found on this Mac, which use their own sign-in), API keys
-- (well-known OpenAI-compatible APIs), On this Mac (Ollama, LM Studio), Custom providers (any /v1 endpoint). Every provider is a `kite.providers` entry saved
-- with `save_provider` (its API key to the Keychain); a row's form opens in place under it.
--   P.page()    the page
--   P.fill(p)   opens the form on provider `p` ({ name, base_url, model }), as an agent asking for a key does
local T = require("../kit/tokens")
local B = require("../kit/button")
local Field = require("../kit/field")
local Logos = require("../kit/logos")
local Toast = require("../kit/toast")
local H = require("../host")
local Names = require("./agent/names")
local K = require("./settings_kit")

local C = T.color
local P = {}

type Preset = { name: string, logo: string, base_url: string, model: string, pitch: string, keys: string? }
local KEYS: { Preset } = {
	{ name = "OpenRouter", logo = "openrouter", base_url = "https://openrouter.ai/api/v1", model = "anthropic/claude-sonnet-5.5", pitch = "Models from many labs on one key.", keys = "https://openrouter.ai/settings/keys" },
	{ name = "OpenAI", logo = "openai", base_url = "https://api.openai.com/v1", model = "gpt-6.3-astra", pitch = "OpenAI's API, billed to your key.", keys = "https://platform.openai.com/api-keys" },
	{ name = "Anthropic", logo = "claude", base_url = "https://api.anthropic.com/v1", model = "claude-sonnet-5-5", pitch = "Claude models through Anthropic's API, billed to your key.", keys = "https://console.anthropic.com/settings/keys" },
	{ name = "Gemini", logo = "gemini", base_url = "https://generativelanguage.googleapis.com/v1beta/openai", model = "gemini-4-carbon", pitch = "Gemini models through Google AI Studio, billed to your key.", keys = "https://aistudio.google.com/apikey" },
	{ name = "xAI", logo = "xai", base_url = "https://api.x.ai/v1", model = "grok-4.7", pitch = "Grok models through xAI's API, billed to your key.", keys = "https://console.x.ai" },
}
local LOCAL: { Preset } = {
	{ name = "Ollama", logo = "ollama", base_url = "http://localhost:11434/v1", model = "qwen4:35b-a3b", pitch = "Models running in Ollama on this Mac." },
	{ name = "LM Studio", logo = "lmstudio", base_url = "http://localhost:1234/v1", model = "local-model", pitch = "Models running in LM Studio on this Mac." },
}
local presetNames: { [string]: boolean } = {}
for _, p in KEYS do
	presetNames[p.name] = true
end
for _, p in LOCAL do
	presetNames[p.name] = true
end

-- The open form: the row it sits under (a provider's name; "+" a new custom one; nil closed) and its fields.
local formFor = ui.state("provider_form_for", nil :: string?)
local form = {
	name = ui.state("provider_name", ""),
	base_url = ui.state("provider_url", ""),
	model = ui.state("provider_model", ""),
	api_key = ui.state("provider_key", ""),
}

local function saved(name: string): any
	for _, p in H.providers:get() do
		if p.name == name then
			return p
		end
	end
	return nil
end

-- The saved provider's `/models` list (`kite.providers[].models`, its saved model first); empty: none listed.
local function listed(list: { any }, name: string, url: string): { any }
	for _, p in list do
		if p.name == name and p.base_url == url and p.models and (p.listed or #p.models > 1) then
			return p.models
		end
	end
	return {}
end

-- The Model field: a select over the provider's list once it is saved and its endpoint listed models, else free text.
local function modelField(save: () -> ()): any
	return ui.presence(function()
		local parts = {}
		for _, m in listed(H.providers:get(), form.name:get(), form.base_url:get()) do
			table.insert(parts, m.id)
			table.insert(parts, m.name)
		end
		return table.concat(parts, "\31")
	end, function()
		local options = {}
		for _, m in listed(H.providers:peek(), form.name:peek(), form.base_url:peek()) do
			table.insert(options, { m.id, m.name, if m.id ~= m.name then m.id else nil })
		end
		if #options == 0 then
			return Field { label = "Model", value = form.model, placeholder = "provider/model", mono = true, grow = 1, on_enter = save }
		end
		return ui.column {
			gap = 7,
			grow = 1,
			basis = 0,
			min_w = 0,
			ui.text { "Model", color = C.text_secondary, text_size = T.type.label.size, weight = T.type.label.weight },
			K.select { label = "Model", value = form.model, options = options, on_pick = function(id: any)
				form.model:set(id)
			end, w = 240 },
		}
	end)
end

local function open(at: string, p: { name: string, base_url: string, model: string })
	form.name:set(p.name)
	form.base_url:set(p.base_url)
	form.model:set(p.model)
	form.api_key:set("")
	formFor:set(at)
end

function P.fill(p: { name: string, base_url: string, model: string })
	open(p.name, p)
end

-- The form under a row. `kind`: "key" (a preset with a key), "local" (no key), "custom" (every field).
local function providerForm(kind: string): any
	local canSave = ui.computed(function()
		return form.name:get() ~= "" and form.base_url:get() ~= "" and form.model:get() ~= ""
	end)
	local function save()
		if not canSave:peek() then
			return
		end
		local key = form.api_key:peek()
		local prior = saved(form.name:peek())
		if prior and prior.has_key and key == "" and string.gsub(prior.base_url, "/+$", "") ~= string.gsub(form.base_url:peek(), "/+$", "") then
			Toast.show("Enter a key for this new URL, or use a new provider name.", { kind = "info" })
			return
		end
		H.act("save_provider", {
			name = form.name:peek(),
			base_url = form.base_url:peek(),
			model = form.model:peek(),
			api_key = if key ~= "" then key else nil,
		})
		form.api_key:set("")
		formFor:set(nil)
	end
	return ui.column {
		px = 20,
		pt = 4,
		pb = 14,
		gap = 12,
		if kind == "custom" then Field { label = "Name", value = form.name, placeholder = "Groq, my vLLM box…" } else nil,
		ui.row {
			gap = 12,
			modelField(save),
			Field { label = "Base URL", value = form.base_url, placeholder = "https://…/v1", mono = true, grow = 1, on_enter = save },
		},
		if kind ~= "local"
			then Field {
				label = "API key",
				value = form.api_key,
				secure = true,
				hint = "Kept in the macOS Keychain, never in a file. Left empty, a saved key stays.",
				on_enter = save,
			}
			else nil,
		ui.row {
			gap = 8,
			justify = "end",
			K.action { label = "Cancel", tone = "ghost", on_click = function()
				formFor:set(nil)
			end },
			B.button {
				"Save",
				tone = "primary",
				size = "sm",
				disabled = function()
					return not canSave:get()
				end,
				on_click = save,
			},
		},
	}
end

local function logoTile(id: string): any
	return ui.div {
		w = 32,
		h = 32,
		shrink = 0,
		rounded = T.radius.md,
		items = "center",
		justify = "center",
		bg = C.raised,
		Logos.mark(id, 15),
	}
end

local function removeButton(name: string): any
	return B.button { "Remove", tone = "danger", size = "sm", on_click = function()
		if formFor:peek() == name then
			formFor:set(nil)
		end
		H.act("remove_provider", name)
		Toast.show("Removed " .. name)
	end }
end

-- A well-known provider: its pitch until it's added, then its model and key; the form opens under it.
local function presetRow(p: Preset, kind: string): any
	local function edit()
		open(p.name, saved(p.name) or p)
	end
	return ui.column {
		w_full = true,
		K.row {
			lead = logoTile(p.logo),
			title = p.name,
			note = function()
				local s = saved(p.name)
				if not s then
					return p.pitch
				end
				local key = if kind == "local" then "" elseif s.has_key then "  ·  Key in Keychain" else "  ·  No key"
				return s.model .. key
			end,
			control = ui.presence(function()
				return if saved(p.name) then "on" else "off"
			end, function(state: string): any
				if state == "on" then
					return ui.row {
						gap = 6,
						items = "center",
						K.pill("Active", C.done, C.done_wash),
						B.button { "Edit", size = "sm", on_click = edit },
						removeButton(p.name),
					}
				end
				return ui.row {
					gap = 10,
					items = "center",
					if p.keys
						then K.link { label = "Get a key", icon = "external", on_click = function()
							H.act("new_tab", p.keys)
						end }
						else nil,
					K.action { label = if kind == "local" then "Add" else "Add key", on_click = edit },
				}
			end),
		},
		ui.show(function()
			return formFor:get() == p.name
		end, function()
			return providerForm(kind)
		end),
	}
end

local function customRow(p: { name: string, base_url: string, model: string, has_key: boolean }): any
	return ui.column {
		w_full = true,
		K.row {
			lead = logoTile("openai:" .. p.name),
			title = p.name,
			note = p.model .. "  ·  " .. p.base_url,
			mono_note = true,
			controls = {
				if p.has_key then K.pill("Key in Keychain", C.done, C.done_wash) else K.pill("No key", C.text_muted, C.raised),
				B.button { "Edit", size = "sm", on_click = function()
					open(p.name, p)
				end },
				removeButton(p.name),
			},
		},
		ui.show(function()
			return formFor:get() == p.name
		end, function()
			return providerForm("custom")
		end),
	}
end

-- An agent found on this Mac: its plan is its own sign-in.
local function planRow(a: any): any
	local signedIn = a.signed_in ~= false
	local version = Names.version(a)
	return K.row {
		lead = Names.chip(a, 32, C.card),
		title = Names.name(a),
		note = if signedIn
			then (if version ~= "" then "Version " .. version else "Signed in")
			elseif a.id == "acp:agy" then "Not signed in. Run agy in Terminal once and sign in, then reopen Kite."
			else "Not signed in. Run it once in Terminal and sign in there; Kite picks it up.",
		control = if signedIn then K.pill("Ready", C.done, C.done_wash) else K.pill("Not signed in", C.text_muted, C.raised),
	}
end

function P.page(): any
	local plans = ui.computed(function()
		local out = {}
		for _, a in H.agents:get() do
			if a.kind ~= "openai" then
				table.insert(out, a)
			end
		end
		return out
	end)
	local customs = ui.computed(function()
		local out = {}
		for _, p in H.providers:get() do
			if not presetNames[p.name] then
				table.insert(out, p)
			end
		end
		return out
	end)
	local keyRows, localRows = {}, {}
	for _, p in KEYS do
		table.insert(keyRows, presetRow(p, "key"))
	end
	for _, p in LOCAL do
		table.insert(localRows, presetRow(p, "local"))
	end
	return K.page(
		"Providers",
		"Connect a model to turn on the assistant. Agents found on this Mac use their own sign-in; API keys stay in the macOS Keychain.",
		K.section {
			title = "Plans",
			action = K.hint("Included in what you already pay for"),
			ui.show(function()
				return #plans:get() > 0
			end, function()
				return K.listCard(plans, planRow, function(a: any)
					return a.id
				end)
			end, function()
				return K.emptyNote("No agents found", "Install Claude Code, Codex or an ACP agent such as OpenCode, then reopen Settings.")
			end),
		},
		K.section { title = "API keys", action = K.hint("Billed per token to your key"), K.card(keyRows) },
		K.section { title = "On this Mac", action = K.hint("Free, on your own hardware"), K.card(localRows) },
		K.section {
			title = "Custom providers",
			action = K.action { label = "Add provider", on_click = function()
				open("+", { name = "", base_url = "", model = "" })
			end },
			ui.show(function()
				return formFor:get() == "+"
			end, function()
				return K.card({ ui.column { pt = 14, providerForm("custom") } })
			end),
			ui.show(function()
				return #customs:get() > 0
			end, function()
				return K.listCard(customs, customRow, function(p: any)
					return p.name
				end)
			end, function()
				return ui.show(function()
					return formFor:get() ~= "+"
				end, function()
					return K.emptyNote("No custom providers", "Any OpenAI-compatible /v1 endpoint: Groq, Together, your own vLLM box.")
				end)
			end),
		}
	)
end

return P
