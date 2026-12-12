--!strict
-- How an agent reads in the interface: a display name ("Claude Code", "Kimi"), a short version ("2.1.337") out of
-- what `--version` printed, and a chip with the agent's logo (kit/logos; a letter in its own tint when Kite has no
-- logo for it), with its sign-in square. `Names.model` names a model: the name its agent gives it ("Opus 5.5"), else
-- its id made readable.
--   Names.name(agent)  Names.version(agent)  Names.chip(agent, size?, ground?)   ground: the colour around it
--   Names.model(id, agent?)
local T = require("../../kit/tokens")
local Logos = require("../../kit/logos")
local contract = require("../../host/contract")
type AgentInfo = contract.AgentInfo

local C = T.color
local Names = {}

local KNOWN: { [string]: string } = {
	["claude-code"] = "Claude Code",
	codex = "Codex",
	["acp:opencode"] = "OpenCode",
	["acp:kimi"] = "Kimi",
	["acp:gemini"] = "Gemini CLI",
	["acp:qwen"] = "Qwen Code",
	["acp:copilot"] = "Copilot",
	["acp:goose"] = "Goose",
	["acp:agy"] = "Antigravity",
}
-- Each agent's chip hue (OKLCH degrees); others take the accent's.
local HUES: { [string]: number } = {
	["claude-code"] = 45,
	codex = 160,
	["acp:opencode"] = 280,
	["acp:kimi"] = 230,
	["acp:gemini"] = 255,
	["acp:agy"] = 250,
}
local ACCENT_HUE = 7 -- #CC0059's hue

function Names.name(a: AgentInfo?): string
	if not a then
		return "Agent"
	end
	local known = KNOWN[a.id]
	if known then
		return known
	end
	return (string.gsub(a.name, "^%l", string.upper))
end

-- "2.1.337 (Claude Code)" → "2.1.337", "codex-cli 0.171.0" → "0.171.0", "kimi, version 1.5" → "1.5". A provider's
-- `version` is its model: the part after the last slash.
function Names.version(a: AgentInfo?): string
	local v = if a then a.version or "" else ""
	if a and a.kind == "openai" then
		return string.match(v, "([^/]+)$") or v
	end
	return string.match(v, "%d+%.%d+[%.%d]*") or string.match(v, "%d+") or ""
end

function Names.chip(a: AgentInfo?, size: number?, ground: string?): any
	local s = size or 26
	local hue = if a then HUES[a.id] or ACCENT_HUE else ACCENT_HUE
	local signedIn = a ~= nil and a.signed_in ~= false
	local name = Names.name(a)
	local logo = if a then Logos.path(a.id) else nil
	return ui.div {
		w = s,
		h = s,
		shrink = 0,
		relative = true,
		if logo then ui.div {
			w = s,
			h = s,
			rounded = math.floor(s * 0.3),
			items = "center",
			justify = "center",
			bg = C.raised,
			border = 1,
			border_color = C.line_subtle,
			Logos.mark(if a then a.id else nil, math.floor(s * 0.6)),
		} else ui.div {
			w = s,
			h = s,
			rounded = math.floor(s * 0.3),
			items = "center",
			justify = "center",
			bg = (T.monogram(hue)),
			border = 1,
			border_color = C.line_subtle,
			ui.text {
				string.upper(string.sub(name, 1, 1)),
				color = select(2, T.monogram(hue)),
				font = T.font.display,
				text_size = math.floor(s * 0.58),
				weight = 600,
			},
		},
		-- Signed in or not, at the chip's corner.
		ui.div {
			absolute = true,
			right = -2,
			bottom = -2,
			w = 9,
			h = 9,
			border = 2,
			border_color = ground or C.elevated,
			bg = if signedIn then C.done else C.text_faint,
		},
	}
end

-- The name `agent` lists for model id `m` ("claude-opus-5-5" → "Opus 5.5"). Not listed: "opus" → "Opus",
-- "claude-sonnet-4-5" → "Sonnet 4.5", "gpt-5.1-codex-max" → "GPT-5.1 Codex Max", "anthropic/claude-sonnet-4.5" →
-- "Sonnet 4.5"; nil → "Default".
function Names.model(m: string?, agent: AgentInfo?): string
	if m == nil or m == "" then
		return "Default"
	end
	if agent then
		for _, x in agent.models do
			if x.id == m then
				return x.name
			end
		end
	end
	local id = string.match(m, "([^/]+)$") or m
	local family, version = string.match(id, "^claude%-(%a+)%-([%d%-%.]+)")
	if family then
		version = string.gsub(string.gsub(version, "%-%d%d%d%d%d%d%d%d$", ""), "%-", ".")
		return string.upper(string.sub(family, 1, 1)) .. string.sub(family, 2) .. " " .. version
	end
	if string.match(id, "^%l+$") then
		return string.upper(string.sub(id, 1, 1)) .. string.sub(id, 2)
	end
	local gpt, rest = string.match(id, "^gpt%-([%d%.]+)(.*)$")
	if gpt then
		local words = { "GPT-" .. gpt }
		for w in string.gmatch(rest, "[^%-]+") do
			table.insert(words, string.upper(string.sub(w, 1, 1)) .. string.sub(w, 2))
		end
		return table.concat(words, " ")
	end
	return id
end

return Names
