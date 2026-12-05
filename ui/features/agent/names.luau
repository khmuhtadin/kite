--!strict
-- How an agent reads in the interface: a display name ("Claude Code", "Kimi"), a short version ("2.1.337") out of
-- what `--version` printed, and a lettered chip in the agent's own tint, with its sign-in dot.
--   Names.name(agent)  Names.version(agent)  Names.chip(agent, size?, ground?)   ground: the colour around it
local T = require("../../kit/tokens")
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
}
-- Each agent's chip hue (OKLCH degrees); others take the accent's.
local HUES: { [string]: number } = {
	["claude-code"] = 45,
	codex = 160,
	["acp:opencode"] = 280,
	["acp:kimi"] = 230,
	["acp:gemini"] = 255,
}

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
	local hue = if a then HUES[a.id] or 52 else 52
	local signedIn = a ~= nil and a.signed_in ~= false
	local name = Names.name(a)
	return ui.div {
		w = s,
		h = s,
		shrink = 0,
		relative = true,
		ui.div {
			w = s,
			h = s,
			rounded = math.floor(s * 0.3),
			items = "center",
			justify = "center",
			bg = T.oklch(0.30, 0.06, hue),
			border = 1,
			border_color = T.oklch(0.40, 0.08, hue),
			ui.text {
				string.upper(string.sub(name, 1, 1)),
				color = T.oklch(0.90, 0.09, hue),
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
			rounded = T.radius.pill,
			border = 2,
			border_color = ground or C.elevated,
			bg = if signedIn then C.done else C.text_faint,
		},
	}
end

return Names
