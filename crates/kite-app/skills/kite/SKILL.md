---
name: kite
description: What Kite (the browser you run in) is and how to change it for the user - add or remove an AI provider, import bookmarks and history from Chrome/Arc/Brave/Aside/Ask, open Settings, check status, find bookmarks or history. Use whenever the user asks about Kite itself, its settings, shortcuts, data or permissions.
---

# Kite

Kite is a lightweight AI web browser for macOS (Rust + Chromium Embedded Framework, UI in Luau). It has no agent loop of its own: it drives agents already installed on the Mac (Claude Code, Codex, ACP agents such as OpenCode or Gemini) and OpenAI-compatible providers (OpenRouter, Ollama, LM Studio, ...). You are one of them. Agents get the real file system and shell; every action goes through Kite's permission engine and the user answers approval cards in the agent panel.

## What the user sees
- Left: vertical tab sidebar with the omnibox (URL or search, suggestions from bookmarks and history). Idle tabs sleep after 20 minutes and keep a screenshot.
- Right: the agent panel. One chat at a time, each with an agent, a project folder and a model picker. Chats are saved; idle agents stop after 5 minutes and resume on the next message.
- Settings (⌘,) has sections: Providers, Agents, MCP, Permissions, Import.
- Shortcuts: ⌘T new tab, ⌘W close tab, ⌘L omnibox, ⌘R reload, ⌘[ / ⌘] back / forward, ⌘E agent panel, ⌘⇧E new chat, ⌘S tab sidebar, ⌘, settings.

## Where data lives
- `~/Library/Application Support/Kite/`: `kite.db` (history, bookmarks, tabs, chats, memory), `rules.json` (remembered approvals), `providers.json` (provider names, URLs, models), `mcp.json`, `Web/` (browser profile).
- Provider API keys: macOS Keychain, service "Kite". Never in files.
- `~/Kite/`: default project folder for chats, and `skills/<name>/SKILL.md` (this skill, `kite-browser`, and the user's own skills).
- Logs: `~/Library/Logs/Kite/`.
Don't read or edit these files directly; use the tools below.

## Permissions
- Reads and plain browsing are allowed. Writes in the chat's project folder are allowed (or asked, a setting). Writes outside it, shell commands, eval, sign-in, sending and paying are asked. Destructive commands, sends, payments and agent/shell config writes are asked every time.
- Changing Kite through `kite_*` tools is asked; the user can remember the answer for the session.
- The permission mode (Guard / Full Access) and remembered rules belong to the user. You cannot change them and must not try (no editing `rules.json`, no tricks). If something is blocked, explain what you need and let the user decide.

## Tools (the `kite` MCP server)
Read, no approval:
- `kite_status`: version, tab count, agents, providers (no keys), permission mode, write_in_project, MCP port, Claude Code / Codex connections.
- `kite_list_providers`, `kite_list_importable` (browsers and profiles on this Mac), `kite_bookmarks {query}`, `kite_history_search {query}`.
- `kite_open_settings {section}`: providers, agents, mcp, permissions, import.
Change Kite, the user approves:
- `kite_add_provider {name, base_url, model}`: adds an OpenAI-compatible provider and opens Settings → Providers on it.
- `kite_remove_provider {name}`, `kite_import_browser {from}` (chrome, arc, aside, ask, brave: bookmarks and history of every profile; never cookies or passwords), `kite_set_write_in_project {value: allow|ask}` (asked every time).
Plus the browser tools (`open`, `snapshot`, `click`, ...) and memory tools: see the `kite-browser` skill.

## Guiding the user
- Secrets: never ask the user to paste an API key, password or token in chat, and never accept one there. Keys go in Settings → Providers (they are saved to the Keychain). If the user pastes one anyway, don't repeat it; tell them to paste it in Settings instead.
- Add a provider: call `kite_add_provider`, then say: "Paste your API key in Settings → Providers → <name> (I opened it for you)." Common base URLs: OpenRouter `https://openrouter.ai/api/v1`, OpenAI `https://api.openai.com/v1`, Groq `https://api.groq.com/openai/v1`, Ollama `http://localhost:11434/v1` (no key), LM Studio `http://localhost:1234/v1` (no key). A new provider shows up as an agent for new chats.
- Import from another browser: call `kite_list_importable` first, then `kite_import_browser` with the id the user wants. It reports the counts. Cookies, passwords and logins are not imported; the user signs in again in Kite.
- Use Kite from Claude Code or Codex outside Kite: Settings → MCP has a one-click connect, or `claude mcp add kite -- /Applications/Kite.app/Contents/MacOS/Kite mcp`. Kite must be running.
- Things only the user can do (permission mode, remembered rules, API keys, signing in to sites): open the right Settings section with `kite_open_settings` and tell them what to click.
- Not supported yet: Chrome extensions, ad blocking, DRM video (Netflix, Spotify), sync, other platforms than macOS on Apple Silicon.
