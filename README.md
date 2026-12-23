# Kite

Kite is a lightweight AI browser for macOS, written in Rust on CEF (Chromium Embedded Framework), with a zgx + Luau user interface. It does not have its own agent loop. It drives the agents you already have installed (Claude Code, Codex, ACP agents such as OpenCode and Gemini) and OpenAI-compatible providers. They get real file system and shell access, and every action goes through one permission engine. Kite also runs an MCP server, so agents outside Kite can use it as their browser.

[![Kite: the browser your agents work in](site/public/og.png)](https://kite.khaisa.studio)

**[Download Kite for macOS](https://dl.khaisa.studio/kite/Kite.dmg)** (Apple Silicon, macOS 15+) · [Website](https://kite.khaisa.studio) · [Contributing](CONTRIBUTING.md) · [Discussions](https://github.com/khmuhtadin/kite/discussions)

Builds are not notarized yet, so macOS blocks the first launch. Open System Settings › Privacy & Security and click Open Anyway.

### Use Kite as the browser for Claude Code, Codex or any MCP client

With Kite running and the `kite` command installed (Settings › MCP servers › "Install kite command"):

```sh
claude mcp add kite -- kite mcp
```

Your agent then works in your real, signed-in tabs. Writes outside its folder, shell commands, sign-ins, sends and payments ask you first in Kite's approval cards. Details in [Using Kite from another agent](#using-kite-from-another-agent).

Kite is listed on Glama, where you can browse its tools: [![khmuhtadin/kite MCP server](https://glama.ai/mcp/servers/khmuhtadin/kite/badges/score.svg)](https://glama.ai/mcp/servers/khmuhtadin/kite)

## Features

- Vertical tab sidebar, omnibox with bookmark and history suggestions, favicons, back, forward, reload. Drag the sidebar's right edge to resize it (240 to 480 points, kept; a double click resets it).
- New tab page: one field with a mic and a Search | Agent toggle (Tab switches, ⌘↵ asks the agent). Search palette (⇧⌘A or ⌘K) over open tabs, recently closed tabs (⇧⌘T reopens the last), chats, bookmarks, history and commands.
- Pinned tabs as a grid of favicons with the page's unread count ("(12) Inbox"); pin from a tab's menu or by dragging a tab onto the grid. ⌘W on a pinned tab closes its page but keeps the tile (it opens at its pinned address again); "Close and Unpin" removes it. Tabs in split view share one sidebar row, side by side, at the top of the space (a pinned one also keeps its tile); the ⌃Tab switcher and the search palette show a split once. Bookmarks in the sidebar (⌘D or the omnibox's star), with folders, drag to reorder, and site favicons.
- The sidebar's foot picks the profile new tabs of the current space open in.
- The strip's sliders button: copy link, share, a screenshot of the page (to Downloads), reader mode, extensions, Developer tools, and the site's security and permissions (camera, microphone, location, notifications) with reset.
- Tabs an agent opens sit under one row per chat in the sidebar (its subagents' tabs too), folded; once the chat and its subagents are done they go to sleep, and those you never opened close after 30 minutes (`KITE_AGENT_TAB_CLOSE_MINUTES`). Keep moves a tab out as yours; a tab you took over is never touched. Dragging a tab, the other rows (or pinned tiles) slide aside live; the Bookmarks section's lower edge drags to set its height (kept; a double click resets it).
- Tab sleep: a tab that has not been shown for 20 minutes (`KITE_TAB_SLEEP_MINUTES`) closes its browser and keeps a screenshot. Tabs playing audio or using the camera or microphone stay awake.
- Meetings float: leave a tab that uses the camera or microphone and the site's own mini window opens over every other window (Google Meet's, with its mute and hang-up buttons); on other sites the largest playing video goes into a picture-in-picture window. Back in the tab, it closes.
- Imports from Chrome, Arc, Brave, Aside, Ask, Dia and other Chromium browsers (every profile: bookmarks, Arc's pinned tabs, history, saved passwords, sign-ins, the list of extensions), and bookmarks and history from Safari, Firefox and Zen (Settings › Import).
- Sites ask before using the camera, microphone, screen, location, notifications or clipboard; the answer is kept per site.
- Settings › Assistant (name, language, tone, instructions for every agent, default agent and folder) and Settings › Capabilities (browser use, web requests, subagents, files outside projects, ...: off hides their tools).
- Agent side panel (⌘E, new chat ⌘⇧E): streaming replies, tool rows, status, stop, a project folder per chat. The title menu switches chats (thin history lines at the panel's edge preview them) and reopening a chat shows its whole conversation. The composer has a per-chat confirmation toggle (red: Full Access for this chat), dictation (click or hold the mic), and loadouts: named agent + model + reasoning effort presets (⌥1..⌥9, ⌥⇥ cycles; Settings › Models), with effort passed to Claude Code (`--effort`) and Codex (`model_reasoning_effort`).
- Full-screen chat (⌘⇧F, Esc to leave): chats on the left, the conversation at a reading width, and on the right the page the agent uses with a tab per agent tab and a live Subagents list. Kept per chat.
- Subagents: agents in Kite split parallel work with `agents_start` (Claude Code's own `Agent`/`Task` tool is off inside Kite); each subagent is a chat with its own tabs, listed live under its parent (status, current step, tabs), and its result lands in the parent chat as a block that opens.
- Detects Claude Code, Codex and ACP agents. OpenAI-compatible providers (base URL, model, API key in the Keychain) use a small built-in loop with `read_file`, `write_file`, `edit_file`, `list`, `grep`, `bash` and the browser tools.
- A message sent while the agent works steers it; Queue (⌥↵) runs it after the current turn instead.
- Automations can have a trigger: a page change (public or with your session) or a yes/no check, polled on the schedule.
- macOS notifications while Kite is in the background (Settings › General).
- Agent Activity: a button at the sidebar's top opens a grid of the tabs agents control, each live (a screencast), with its chat, agent, profile, current step and status, and Take over / Stop. Agents show an orange cursor where they click and type. Each chat has a Timeline of its tool calls, with a small screenshot per browser step.
- Chats are saved. Idle agents are stopped after 5 minutes and resume the conversation on the next message.
- One approval card for every agent, with an option to remember the answer for the session or the project.
- Browser tools over MCP: `tabs`, `open`, `navigate`, `snapshot`, `click`, `type`, `fill`, `select`, `press`, `upload`, `scroll`, `hover`, `wait`, `eval`, `text`, `screenshot`, `close`, `back`, `forward`. Browser automation uses CDP inside the process, with no open debugging port.
- Memory: Markdown files under `~/Kite/memory/` (`MEMORY.md` index, `preferences.md`, `people/`, `projects/`, `sites/`, `episodic/YYYY-MM-DD.md`), yours to read and edit. After a chat sits idle for two minutes the cheapest agent distills what was said into them; `MEMORY.md` goes into every agent's first prompt, and agents use the `memory_search` / `memory_write` MCP tools for the rest (SQLite FTS5 is only the index). Settings > Memory: files, change history with Revert, on/off, how long episodic files are kept, Forget everything. A chat can be kept out of memory with the memory button under its message box.
- Context awareness (Settings > Memory > Awareness, off by default): Kite keeps the readable text of the tab on screen (and, with its own switch, the frontmost app and window title) in kite.db for 1, 7 or 30 days, skipping private tabs, chosen profiles, blocked sites (banks and payment sites by default), URLs with secrets and pages with a password field in use. Agents search it with `history_search` / `history_read`; an optional hourly summary (off by default) has the cheapest agent write a line or two into episodic memory.
- Skills in Claude's `SKILL.md` format under `~/Kite/skills`. The `kite-browser` and `kite` skills are installed on every launch; agents that don't read the folder get a skills index in their first prompt.
- Agents know Kite: the `kite` skill and `kite_*` MCP tools let them check status, add or remove providers (the API key is pasted by the user in Settings, never in chat), import from other browsers, open Settings and search bookmarks and history. They cannot change the permission mode, rules or keys.
- One click to let Claude Code or Codex outside Kite use it (`connect_external`): the MCP bridge and the `kite-browser` skill go into their own config.
- A `kite` command: `kite "task"` runs a task in Kite from a terminal and prints the answer. Outside agents can hand Kite a whole task the same way (`run_task`).

## Requirements

- macOS 15 or later on Apple Silicon.
- Rust: `rust-toolchain.toml` pins 1.100.1, and rustup installs it.
- git, and about 360 MB of disk for the CEF distribution.
- At least one agent or provider: `claude`, `codex`, an ACP agent (`opencode`, `gemini`, ...), or an OpenAI-compatible endpoint (OpenRouter, Ollama, LM Studio, ...).

## Build and run

Build output goes to `~/Projects/kite-target`, outside the repo (`TARGET` changes it for the scripts). `.cargo/config.toml` holds the same path for plain `cargo` commands: change it to yours, or set `CARGO_TARGET_DIR` and `CEF_PATH`.

```sh
scripts/fetch-cef.sh        # once, and again after bumping the `cef` crate; downloads CEF into $TARGET/cef
scripts/bundle-macos.sh     # release build, signs $TARGET/Kite.app, packs $TARGET/Kite-<version>.dmg
```

`bundle-macos.sh` options:

- `PROFILE=debug` builds a debug binary.
- `DMG=0` skips the disk image.
- `SIGN_ID="Apple Development: ..."` signs with a real identity and turns on the hardened runtime. The default is ad-hoc signing (`-`).
- `CEF_PATH` and `KITE_APP` override where CEF and the app bundle are.

To install, open the DMG and drag Kite to `/Applications`.

For development:

```sh
scripts/run-dev.sh
```

This quits a running Kite, bundles without a DMG, and launches it with the checkout's `ui/` (Luau hot reload) and `KITE_DEBUG=1`. Output goes to `/tmp/kite.log`. Only one Kite can run at a time because the profile is shared. When several agents share the Mac, hold the lock with `scripts/kite-lock.sh take <who>` and release it with `scripts/kite-lock.sh drop`. `scripts/kite-mem.sh` shows the memory of each Kite process.

With `KITE_DEBUG=1`, Kite reads commands from `/tmp/kite-cmd` every 300 ms, one per line. The main ones:

```
size <w> <h>             the main window's size (top left kept)
snap <path.png>          window screenshot, pages included (a sleeping display is woken first, the snap 2 s later)
new <url> | nav <text> | close | select <index> | back | forward | reload
sleep <index>            put a tab to sleep now
run <command id>         a Luau command
invoke <action> [json]   a host action, as the UI would send it
dump <path.json>         tab model;  state <path.json>  agent and chat state
js <code>                JavaScript in the active page
quit
```

While the folder dialog is open, write a path or `cancel` to `/tmp/kite-panel` to answer it. `crates/kite-app/src/debug.rs` has the full list.

## The `kite` command

Kite's binary is also its command line. Settings › MCP servers › "Install kite command" links `~/.local/bin/kite` to it (put `~/.local/bin` in your `PATH`); without the link, use `/Applications/Kite.app/Contents/MacOS/Kite`.

```sh
kite "find the cheapest direct flight to Oslo in March"   # same as: kite run "..."
kite run "fix the failing test" --cwd . --agent codex --timeout 10m
kite session list
kite session status 12
kite session steer 12 "only direct flights"    # into the running turn
kite session queue 12 "then book the cheapest" # its own turn, after the running one
kite session stop 12
kite memory search "seat preference"
kite history search "rust docs"
```

`kite run` starts a chat in the running Kite (it starts Kite when it is not running), prints the agent's steps on stderr and the final answer on stdout. It exits 0 when the task is done, 1 when it failed, was stopped or timed out, and 2 for bad usage. After a timeout or Ctrl-C the session keeps running in Kite.

| Flag | |
|---|---|
| `--agent` | `claude-code`, `codex`, `acp:<name>`, `openai:<provider>`. Default: the cheapest installed, signed-in agent (Claude Code first); when it fails (a rate limit), the task runs once more with the next one and Kite says which answered (not with `--permission full-access`: run it again with `--agent`) |
| `--model`, `--profile`, `--title` | the agent's model, the Kite profile whose sign-ins it browses with, the chat's title |
| `--cwd <folder>` | the chat's project folder (default `~/Kite`). The agent may write there without asking, so Kite asks once per folder |
| `--permission guard\|full-access` | `guard` is the default. `full-access` runs that one chat without approvals and is refused unless Settings › Permissions › "Allow CLI to request Full Access" is on (off by default) |
| `--timeout 90s\|10m\|2h` | stop waiting; no timeout by default |
| `--json` | one JSON object per line on stdout: `{"type":"session","id":12}`, `{"type":"step","text":...}`, `{"type":"approval","text":...}`, `{"type":"result","id":12,"status":"done","answer":...}` |

A task is a normal chat in Kite, labelled "via CLI". Its approvals show in Kite as for any chat. The first task after Kite starts asks "Let CLI run tasks in Kite?"; your yes lasts until Kite quits. `kite session` only reaches chats started from outside Kite, never your own. One-word tasks need `kite run` (`kite example.com` opens a page).

The command talks to Kite's local MCP server (below) on `127.0.0.1` with the token from `mcp.json`.

## Using Kite from another agent

Kite runs an MCP server on a random `127.0.0.1` port with a random token, and writes both to `~/Library/Application Support/Kite/mcp.json` (mode 0600). `kite mcp` is a stdio bridge to that server, so any MCP client can use the running Kite:

```sh
claude mcp add kite -- kite mcp
```

For clients configured with JSON:

```json
{
  "mcpServers": {
    "kite": { "command": "kite", "args": ["mcp"] },
    "kite-memory": { "command": "kite", "args": ["mcp", "--memory"] }
  }
}
```

`kite mcp --memory` only has `memory_search` and `kite_history_search`, for agents that should read what you told Kite to remember and nothing else.

Kite must be running. The agent sees Kite's real tabs, including sites you are signed in to. Its actions show up as approval cards in Kite.

An outside agent can also hand Kite a whole task instead of driving the browser itself:

| Tool | |
|---|---|
| `run_task {task, agent?, model?, profile?, cwd?, title?}` | starts a chat in Kite and returns its session id at once |
| `session_status {id, since?}` | `status` (`working`, `waiting` for an approval in Kite, `done`, `error`, `stopped`), the last step, the steps since `since`, the pending approval's headline, and the final `answer` when done |
| `session_steer {id, message}`, `session_queue {id, message}` | a message into the running turn, or as the next turn |
| `session_stop {id}`, `session_list` | stop a session; list the sessions this client started |

These chats are labelled with the caller ("via Claude Code") and run in guard mode: their approvals go to you in Kite. Kite asks once per client whether it may run tasks at all.

## Permissions

`kite-perm` classifies every tool call from every agent, and Kite shows one approval card for it. Defaults:

| Category | Examples | Default |
|---|---|---|
| `read` | reading files, read-only shell (`ls`, `cat`, `sed -n`, ...), snapshot, text, screenshot, `memory_search` | allow, never asked |
| `browse` | open, navigate, type, fill, scroll, plain clicks | allow |
| `write_in_project` | writes inside the chat's folder, `memory_write` | allow (Settings can change it to ask) |
| `write_outside` | writes outside the chat's folder | ask |
| `shell` | other shell commands | ask |
| `shell_destructive` | `rm -rf`, `git push --force`, `sudo`, ... | ask |
| `send` | send, uploading files from outside the project, clicking Send, Post, Reply | ask |
| `upload` | uploading files from the project to a site | ask, remembered per site |
| `submit_new_site` | submitting a form on a site with no visit in your history before today | ask, remembered per site |
| `kite_settings` | `kite_add_provider`, `kite_import_browser`, ... | ask (remembered for the session at most) |
| `tasks` | `run_task`, `session_*` from the `kite` command or an outside agent | ask once per client and per folder, until Kite quits |
| `signin` | sign in, clicking Log in | ask |
| `pay` | pay, clicking Pay, Buy, Checkout, Place order | ask, can never be remembered |

Answers can be remembered for the session (kept in memory) or the project (saved to `rules.json`). A remembered rule matches the exact command, paths, or tool and target.

Kite never starts an agent in a bypass mode (`bypassPermissions`, `--dangerously-*`, `--yolo`, `danger-full-access`). Agents keep their own file and shell tools, and their approvals go to Kite:

- Claude Code uses `--permission-prompt-tool mcp__kite__approve`.
- Codex sends approval requests over `codex app-server`.
- ACP agents send `session/request_permission`.
- OpenAI-compatible providers are checked by `kite-perm` directly.

## Private input and Kite Vault

When an agent requests a password or API key for a supported field, use the **Private input** card, not the chat composer. The native prompt lets you use the value once, save it in Kite Vault without filling, or do both. Reuse requires your confirmation for a matching profile, website, and field purpose. Manage saved entries in Vault Settings; the agent receives only a status. Kite does not click Submit, but the website can read or submit what you fill.

For a sign-in code, open the protected Gmail tab from the request, check the account and sender yourself, highlight the code in one message, and choose **Use selected sign-in code once…**. Confirm the destination. Kite does not search your inbox, keep the code, or solve CAPTCHA. Complete verification manually if private input is unavailable.

Private input requires Guard mode and an active personal chat. Turn off Full Access and restart Kite before using it if that session used broad permissions. Browser filling also requires a supported, focused field in a fresh HTTPS document without extensions; Kite stops if the destination or authorization changes. Existing saved passwords are not migrated automatically.

## Data locations

- `~/Library/Application Support/Kite/`: `kite.db` (history, bookmarks, tabs, chats, messages, the memory index and change log), `rules.json`, `providers.json`, `mcp.json`, and `Web/` (CEF profile and cache).
- `~/Kite/`: the default project folder for new chats, and `skills/<name>/SKILL.md`. Claude Code loads it as a plugin directory.
- `~/Library/Logs/Kite/`: `kite-<time>.log` and `cef.log`, pruned to 20 MB.
- Keychain: provider API keys (service "Kite") and "Kite Safe Storage", the cookie encryption key.
- `/tmp/kite.log`: output of `scripts/run-dev.sh`.
- `KITE_DATA_DIR=<folder>` uses that folder instead of `~/Library/Application Support/Kite` (trials, such as an import, that must not touch your data).

## Architecture

```
kite-app ──> kite-agents ──> kite-perm
   │    └──> kite-mcp ─────> kite-automation
   │    └──> kite-store
   └── CEF (cef crate) + zgx/Luau UI (ui/)
```

| Crate | Role |
|---|---|
| `kite-app` | Main executable and the `kite-helper` processes. CEF window and tabs, Luau host, agent runner, approvals, providers, MCP host, debug driver. The only crate that links CEF and zgx. |
| `kite-agents` | Detects installed agents and drives them: Claude Code (stream-json), Codex (app-server), ACP, and the OpenAI-compatible loop. Agents start through the login shell. |
| `kite-perm` | Classifies actions, applies the policy and remembered rules, and builds approval cards. Pure, with table tests. |
| `kite-mcp` | MCP server (JSON-RPC 2.0, stdio and HTTP with a Bearer token): browser tools, memory, `approve`, tasks from outside, and the `kite` command (`cli.rs`). |
| `kite-automation` | Page automation over CDP: accessibility snapshot with refs (`e12`), trusted input events, navigation with retry. |
| `kite-store` | SQLite (`rusqlite`, FTS5): history, bookmarks, session, chats, the memory files' index and change log, and log pruning. |

`ui/` holds the Luau screens: `kit/` (tokens, controls, shaders), `features/` (sidebar, agent panel, settings), and `host/contract.luau`, the list of state keys and actions shared between Rust and Luau. `INTERFACES.md` has the crate contracts and `PLAN.md` has the plan.

## Known limitations

- No Widevine, so DRM video (Netflix, Spotify web, ...) does not play.
- Chrome extensions are partial. CEF 158 has no extension API (`CefRequestContext::LoadExtension` went with the Alloy runtime), so Kite loads unpacked extensions from `Kite/Extensions/` with Chromium's `--load-extension` at launch, into the Default profile only; changes apply after a restart. Kite's tabs are Alloy-style views, which Chrome's extension UI does not serve: an extension's popup opens as a page over the tab, and `chrome.tabs` may not see Kite's tabs. Extensions imported from other browsers are copied from their `Extensions/` folders.
- With ad-hoc signing (the default), macOS asks once per build whether Kite may read its "Kite Safe Storage" keychain item. Click Always Allow. With a real `SIGN_ID` it asks at most once.
- Builds are not notarized and there is no auto-update.
- Only one Kite can run at a time.
- Extensions from other browsers are listed, not installed: Kite cannot run them yet.
- macOS on Apple Silicon only.

## Contributing

Issues and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) covers building from a fresh clone, a map of the code, and what to run before a pull request. Good places to start are the [`good first issue`](https://github.com/khmuhtadin/kite/labels/good%20first%20issue) issues. If Kite is useful to you, a star helps other people find it.

## License

MIT, see [LICENSE](LICENSE). Kite bundles CEF (BSD) and Lucide icons (ISC, `licenses/`); `patches/zgx-text` is a patched copy of zgx-text (MIT).
