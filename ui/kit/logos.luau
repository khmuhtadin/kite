--!strict
-- Agent and provider marks, to tell them apart (each stays its owner's trademark): SVGs in assets/logos/, from
-- Lobe Icons (MIT, github.com/lobehub/lobe-icons). Marks in one colour are white in the file and drawn in the text
-- colour they inherit; the others keep their own colours.
--   Logos.logo("claude", 16)          a mark by name (nil for a name it doesn't have)
--   Logos.forAgent(agent, 16, url?)   an AgentInfo's mark, else nil (`agent` from `kite.agents`; `url`: an
--                                     OpenAI-compatible provider's base URL, which names Ollama or LM Studio)
--   Logos.name(id, base_url?)         the mark's name for an agent id or provider, or nil
local Logos = {}

-- name → drawn in its own colours.
local MARKS: { [string]: boolean } = {
	claude = true,
	codex = true,
	gemini = true,
	openai = false,
	opencode = false,
	kimi = false,
	copilot = false,
	openrouter = false,
	ollama = false,
	lmstudio = false,
}
Logos.NAMES = { "claude", "openai", "codex", "opencode", "kimi", "gemini", "copilot", "openrouter", "ollama", "lmstudio" }

-- Words in an agent id, provider name or base URL, and the mark they stand for (first match wins).
local MATCH = {
	{ "claude", "claude" },
	{ "anthropic", "claude" },
	{ "codex", "codex" },
	{ "opencode", "opencode" },
	{ "kimi", "kimi" },
	{ "moonshot", "kimi" },
	{ "gemini", "gemini" },
	{ "copilot", "copilot" },
	{ "openrouter", "openrouter" },
	{ "ollama", "ollama" },
	{ "lmstudio", "lmstudio" },
	{ "lm studio", "lmstudio" },
	{ ":1234", "lmstudio" },
	{ ":11434", "ollama" },
	{ "openai", "openai" },
}

function Logos.name(id: string, base_url: string?): string?
	local text = string.lower(id .. " " .. (base_url or ""))
	for _, m in MATCH do
		if string.find(text, m[1], 1, true) then
			return m[2]
		end
	end
	return nil
end

function Logos.logo(name: string, size: number?): any
	local colored = MARKS[name]
	if colored == nil then
		return nil
	end
	local s = size or 16
	return ui.svg {
		src = "assets/logos/" .. name .. ".svg", -- relative to ui/, as the fonts
		w = s,
		h = s,
		shrink = 0,
		tint = if colored then nil else "currentColor",
		label = name,
	}
end

function Logos.forAgent(agent: { id: string, name: string, kind: string }, size: number?, base_url: string?): any
	-- A provider is named by its own name and URL: "openai:" alone says only that it speaks OpenAI's API.
	local text = if agent.kind == "openai" then (string.gsub(agent.id, "^openai:", "")) .. " " .. agent.name else agent.id .. " " .. agent.name
	local name = Logos.name(text, base_url)
	return if name then Logos.logo(name, size) else nil
end

return Logos
