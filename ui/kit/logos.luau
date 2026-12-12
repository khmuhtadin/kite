--!strict
-- Agent and provider logos (ui/assets/logos/*.svg, white marks tinted here).
--   Logos["for"](id) -> image path or nil (`for` is a Luau keyword; `Logos.path` is the same function)
--                                         id: an AgentInfo.id ("claude-code", "codex", "acp:kimi", "openai:OpenRouter")
--                                         or a plain name (claude, openai, codex, opencode, kimi, gemini, copilot,
--                                         openrouter, ollama, lmstudio, antigravity)
--   Logos.mark(id, size?) -> node         the logo on a small tile in its brand colour; a letter when there is none
local T = require("./tokens")

local C = T.color
local Logos = {}

local NAMES = { "claude", "openai", "codex", "opencode", "kimi", "gemini", "copilot", "openrouter", "ollama", "lmstudio", "antigravity" }

-- Brand tints; nil: the text colour (black-and-white marks such as OpenAI's).
local TINT: { [string]: string } = {
	claude = "#D97757",
	gemini = "#8E75B2",
	openrouter = "#7C83FD",
	lmstudio = "#6E7BF2",
	antigravity = "#4285F4",
}

-- "claude-code" → "claude", "acp:gemini" → "gemini", "acp:agy" → "antigravity", "openai:OpenRouter" →
-- "openrouter", a provider named after a known one → its logo; any other OpenAI-compatible provider → "openai".
local function key(id: string): string?
	local low = string.lower(id)
	local name = string.match(low, "^%a+:(.+)$") or low
	name = (string.gsub(name, "%-code$", ""))
	if name == "agy" then
		return "antigravity"
	end
	for _, n in NAMES do
		if name == n or string.find(name, n, 1, true) then
			return n
		end
	end
	if string.find(name, "lm studio", 1, true) then
		return "lmstudio"
	end
	if string.sub(low, 1, 7) == "openai:" then
		return "openai"
	end
	return nil
end

function Logos.key(id: string?): string?
	return if id then key(id) else nil
end

function Logos.path(id: string?): string?
	local k = if id then key(id) else nil
	return if k then "assets/logos/" .. k .. ".svg" else nil
end
Logos["for"] = Logos.path

function Logos.mark(id: string?, size: number?): any
	local s = size or 16
	local k = if id then key(id) else nil
	if k == nil then
		local letter = if id then string.upper(string.sub(string.match(id, "^%a+:(.+)$") or id, 1, 1)) else "?"
		return ui.div {
			w = s,
			h = s,
			shrink = 0,
			rounded = math.floor(s * 0.28),
			items = "center",
			justify = "center",
			bg = C.selected,
			ui.text { letter, text_size = math.floor(s * 0.62), weight = 600, color = C.text_secondary },
		}
	end
	return ui.svg { src = "assets/logos/" .. k .. ".svg", w = s, h = s, shrink = 0, tint = TINT[k] or C.text }
end

return Logos
