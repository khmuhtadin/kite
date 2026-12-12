# Agents: Google Antigravity over ACP, and real model ids everywhere

Two asks:

1. Add Google Antigravity as an agent, over ACP.
2. Models must be the exact ones: a loadout says `opus`, not `claude-opus-5-5`; many models never show in the
   picker at all.

## What is there today (read before starting)

- Agents are found in `crates/kite-agents/src/detect.rs`. ACP agents are a `(binary, args)` table: gemini, opencode,
  copilot, kimi, qwen, goose. Claude Code and Codex have their own drivers.
- `crates/kite-agents/src/acp.rs` speaks ACP: `initialize`, `session/new`, `session/prompt`. It **ignores
  `cfg.model` and `cfg.effort`** and reads nothing from the `session/new` reply but `sessionId`. No resume
  (`resume_id` is the trait default, None).
- `crates/kite-agents/src/lib.rs`: `efforts(kind)` gives efforts only for Claude Code and Codex.
- `crates/kite-app/src/agent_runner.rs` ~line 1562 publishes `kite.browsers`/agents with `models`:
  Claude Code is hard-coded `["opus", "sonnet", "haiku"]`, Codex comes from `codex app-server model/list`
  (`codex.rs models()`, ids only, display names dropped), every ACP agent gets `[]` (the picker shows one
  "Default" row). One-shot tasks use Claude `haiku` (line ~1219).
- `crates/kite-app/src/loadouts.rs` `defaults()`: Opus = `opus`, Sonnet = `sonnet`.
- OpenAI-compatible providers (`providers.rs`, `kite-agents/src/openai.rs`) have exactly one model each; the
  presets in `ui/features/settings_agents.luau` name old models (`claude-sonnet-4-5`, `gemini-2.5-pro`, `gpt-5`,
  `grok-4`, `anthropic/claude-sonnet-4.5`).
- UI: `ui/host/contract.luau` (`models: { string }`, `set_model`, `set_chat_model`, loadouts),
  `ui/features/agent/loadouts.luau` (picker, models view), `ui/features/settings_models.luau` (loadout editor),
  `ui/kit/logos.luau` (agent logos).

### Facts checked on this Mac (2026-12-12)

- Antigravity CLI: `~/.local/bin/agy` 1.5.25 (also `/Applications/Antigravity.app`). `agy acp` is an ACP stdio
  server. Its data is under `~/.gemini/antigravity-acp/`.
- `agy acp` `initialize` answers `agentInfo.name = "Antigravity ACP Server"`, `loadSession: true`,
  `sessionCapabilities: {resume, close, load, list, fork, additionalDirectories}`, `promptCapabilities.image: true`,
  `_meta.antigravity.systemPrompt.append: true`, and `authMethods`: `oauth-personal` (Log in with Google),
  `oauth-business`, `gemini-api-key`, `agent-platform`.
- `session/new` answers (signed in, free tier):
  - `models.availableModels`: `gemini-4-hydrogen-{low,medium,high,xhigh}` with names, `currentModelId`.
  - `configOptions`: `model` (select: `gemini-4-hydrogen`), `thought_level` (low/medium/high/xhigh),
    `mode` (default/accept-edits/auto/plan).
  - `modes` (same four), `_meta.antigravity.tier` (name, id `free-tier`, `upgradeUri`).
- Claude Code 2.1.341 has no "list models" command. `--model` takes an alias (`fable`, `opus`, `sonnet`) or a full
  name. Current full names: `claude-fable-5-2`, `claude-opus-5-5`, `claude-sonnet-5-5`, `claude-haiku-5-5`.
  Its stream-json `system`/`assistant` events carry the model actually used (e.g. `"model":"claude-haiku-5-5"`).
- Probe script used: `/tmp/acp-probe/probe.py <command...>` (initialize + session/new, prints both replies).

## Decisions (approved by the user 2026-12-12; D1 is already in `ui/host/contract.luau`)

- **D1. Model shape in the contract.** Proposed: `models: { { id: string, name: string } }` (default first), and
  `efforts: { string }` per agent as today, but filled for ACP agents from their `thought_level` option. Agent
  ids in loadouts stay as they are. Everyone codes against this; the lead edits `ui/host/contract.luau` first.
- **D2. Saved loadouts that say `opus`/`sonnet`/`haiku`.** The user wants exact models. Proposed: rewrite them once
  to the full id (`opus` → `claude-opus-5-5` …) when loadouts load, and save. (This is a one-time data fix, not
  a kept fallback.)
- **D3. Antigravity sign-in.** If `session/new` fails with an auth error, either (a) tell the user to run `agy` once
  and sign in, or (b) call ACP `authenticate` with `oauth-personal` from Kite. Proposed: (a) first, (b) later.
- **D4. Probing cost.** Listing an ACP agent's models means starting it (`initialize` + `session/new`, then kill).
  Proposed: probe once at launch in the background (like `codex_models`), cache in memory, re-probe when the user
  opens the model picker and the cache is older than 10 minutes.

## Workstreams (one agent each; files listed are the only ones that agent edits)

### W1. ACP: read models, set model and effort, resume (backend)
Files: `crates/kite-agents/src/acp.rs`, `crates/kite-agents/src/lib.rs`.
- [ ] Parse the `session/new` reply into `AcpOffer { models: Vec<(id, name)>, current: Option<id>,
      efforts: Vec<String>, modes: Vec<String> }`:
      `models.availableModels` first; else `configOptions` with `category == "model"`; efforts from the
      `configOptions` entry with `category == "thought_level"` (keep the agent's own values, e.g. `xhigh`).
- [ ] After `session/new`, apply `cfg.model`: `session/set_config_option {sessionId, configId: "model", value}` when
      the agent offered a `model` config option, else `session/set_model {sessionId, modelId}`. Same for
      `cfg.effort` via the `thought_level` option. A model the agent rejects: fail the start with the agent's
      message (no silent default).
- [ ] `pub fn offer(name, command) -> anyhow::Result<AcpOffer>`: start, initialize, session/new in `$HOME`, read the
      offer, `session/close` if offered, kill. 20 s limit.
- [ ] Resume: implement `resume_id()` (the session id) and, when `cfg.resume` is set and the agent has
      `loadSession`/`sessionCapabilities.resume`, start with `session/resume` (or `session/load`) instead of
      `session/new`.
- [ ] `efforts(kind)` for ACP: from the cached offer (W3 passes it in), not a static list.
- [ ] Unit tests with the recorded Antigravity replies (copy them from "Facts" above) and a gemini-style reply
      that has only `models`.

### W2. Antigravity agent (backend glue)
Files: `crates/kite-agents/src/detect.rs`, `crates/kite-agents/tests/live.rs`.
- [ ] Add `("agy", &["acp"])` to `ACP_AGENTS`. Agent id becomes `acp:agy`; display name "Antigravity" (see W4 for
      the UI name/logo map).
- [ ] `~/.local/bin` is already searched. Also look for a CLI inside `/Applications/Antigravity.app` for people who
      never ran `agy install` (check what the app ships; only add a path that exists).
- [ ] `signed_in` for Antigravity: from `~/.gemini/antigravity-acp/acp_token.json` existing and non-empty (verify the
      file's meaning first), else None.
- [ ] Loadout instructions: Antigravity advertises `_meta.antigravity.systemPrompt.append`; find the exact
      `session/new` `_meta` key it reads (try it) so Kite's instructions go there instead of into the first prompt.
      If it can't be confirmed, leave instructions in the prompt.
- [ ] Permission modes: start Antigravity in `default` mode so every edit/command comes to Kite's approver; in Kite
      Full Access, still `default` (Kite answers allow itself). Do not use `--dangerously-skip-permissions`.
- [ ] Ignored live tests (`#[ignore]`, run by hand): start `agy acp`, list models, pick `gemini-4-hydrogen-low`,
      send "Reply with OK", get a Done event; resume the session in a second process.

### W3. Publish real model lists (app)
Files: `crates/kite-app/src/agent_runner.rs`, `crates/kite-agents/src/claude.rs`, `crates/kite-agents/src/codex.rs`.
- [ ] Claude Code: one table in `claude.rs`: `MODELS: &[(&str, &str)]` = (`claude-fable-5-2`, "Fable 5.2"),
      (`claude-opus-5-5`, "Opus 5.5"), (`claude-sonnet-5-5`, "Sonnet 5.5"), (`claude-haiku-5-5`, "Haiku 5.5"). Publish
      these, default first. One-shot tasks use `claude-haiku-5-5`.
- [ ] Codex: keep `model/list`, but keep `displayName` too (return `(id, name)`), and per-model
      `supportedReasoningEfforts` if the reply has it.
- [ ] ACP agents: background probe at launch with W1's `offer()` (one thread per agent), cache
      `HashMap<agent id, AcpOffer>`; publish its models and efforts; re-probe per D4.
- [ ] Publish `models` in the D1 shape for every agent kind (OpenAI providers: W5's list, else their one model).
- [ ] `set_model` / `set_chat_model`: refuse a model that isn't in the agent's published list (notice "<agent> no
      longer offers <model>"), instead of starting a session that fails later.
- [ ] Show the model actually running: read it from Claude's stream-json events and Codex's thread events into the
      chat state (`model_used`), so the header can show "claude-opus-5-5" even when a loadout still says an alias.

### W4. UI: picker, loadouts, logos
Files: `ui/host/contract.luau`, `ui/features/agent/loadouts.luau`, `ui/features/settings_models.luau`,
`ui/features/agent/composer.luau`, `ui/kit/logos.luau`, `ui/host/mock_*.luau`, `ui/gallery.luau`.
- [ ] Contract per D1 (lead may have done it; then only follow it).
- [ ] Models view: rows show the model's name with its id under it; search matches both; agents with no list still
      show one "Default" row.
- [ ] Loadout editor: model select from the agent's list (name + id); effort select from the agent's `efforts`
      (so Antigravity shows low/medium/high/xhigh); a saved model that the agent no longer lists shows a warning
      row "Not offered by <agent>: <id>" with a pick-another action.
- [ ] Pill/header: show the loadout name, and `model_used` (W3) in its tooltip/subtitle.
- [ ] Logos: `antigravity` logo and colour; map `acp:agy` → "antigravity" and its display name "Antigravity".
      (Use Google's Antigravity mark only as the agent's logo, like the other agents.)
- [ ] Mocks and gallery updated so `ui` previews still load.

### W5. OpenAI-compatible providers: list their models
Files: `crates/kite-app/src/providers.rs`, `crates/kite-agents/src/openai.rs`, `ui/features/settings_agents.luau`.
- [ ] `GET {base_url}/models` with the provider's key (OpenAI, OpenRouter, Gemini's OpenAI endpoint, xAI, Ollama,
      LM Studio all have it); cache per provider; publish as that provider's `models`. The provider's saved model
      stays its default.
- [ ] Settings: the model field becomes a select filled from that list (free text stays possible for endpoints
      without `/models`).
- [ ] Presets: update default models to current ids, checked against each provider's live `/models` (do not guess):
      at least Anthropic `claude-sonnet-5-5`; Gemini, OpenAI, xAI, OpenRouter from their lists.

### W6. Saved data and defaults
Files: `crates/kite-app/src/loadouts.rs`.
- [ ] `defaults()`: Opus → `claude-opus-5-5`, Sonnet → `claude-sonnet-5-5`, add Fable → `claude-fable-5-2` (high);
      Antigravity → `acp:agy` with its default model when `agy` is found.
- [ ] D2 rewrite: `opus`/`sonnet`/`haiku`/`fable` in a saved Claude Code loadout become the full ids from
      `claude.rs MODELS` on load, saved once.
- [ ] `instructions_in` matching keeps working after the rewrite (tests).
- [ ] `from_json` drops efforts not in `EFFORTS`: allow any agent effort (Antigravity's `xhigh`); only drop empty.

### W7. Verification (lead, after W1–W6 land)
- [ ] `cargo test --workspace`, `cargo clippy`, Luau checks used by the repo.
- [ ] In a test Kite (`KITE_DATA_DIR=/tmp/...`, `KITE_DEBUG=1`): Settings › Models lists Antigravity with the four
      Gemini 4 Hydrogen models and efforts; Claude Code lists Fable/Opus/Sonnet/Haiku with full ids; Codex shows
      names.
- [ ] Run a chat on each: Antigravity (`gemini-4-hydrogen-low`), Claude Code (`claude-opus-5-5`), Codex default.
      The header shows the model actually used. An edit and a shell command from Antigravity go through Kite's
      approval card.
- [ ] Old prefs with `"model": "opus"` load as `claude-opus-5-5`.
- [ ] Antigravity signed out (temporarily move `~/.gemini/antigravity-acp/acp_token.json` aside, put it back
      after): Kite shows the sign-in message from D3, no crash.

## Order and conflicts

- Lead: D1–D4, then the contract edit (W4's first item).
- In parallel: W1, W2, W5, W6, and W4 (UI against the contract and mocks).
- W3 starts once W1's `AcpOffer`/`offer()` signature is pushed (it can stub it until then).
- W7 last.
- Each workstream edits only its listed files. `agent_runner.rs` belongs to W3 alone; `contract.luau` to W4/lead.
- Build artifacts: all agents share `~/Projects/kite-target`. Run test instances with their own `KITE_DATA_DIR`
  and clean `code_sign_clone` copies (they fill the disk).
