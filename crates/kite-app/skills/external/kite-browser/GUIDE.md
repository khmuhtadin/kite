# Kite guide

Kite is the user's own browser (macOS). It keeps their sign-ins per Kite profile, their memory and their browsing history, and it runs agents of its own. You can use it two ways:

- **Hand Kite the whole task** with the `kite` command (or the `run_task` MCP tool). One of the user's agents runs it in a Kite chat, can split it across subagents, and you get the answer back. Best for long web jobs you don't need to drive step by step, and for anything that needs a specific profile's sign-ins.
- **Drive the browser yourself** with Kite's MCP tools (`kite mcp`): open pages, read them, click and type. Best when you need each step's result in your own work (QA, scraping into files, checking your own web app).

Kite must be running for both; `kite run` starts it when it is not. Every action is checked by Kite's permission engine, and the user approves in Kite's own UI.

## The `kite` command

```sh
kite "find the cheapest direct flight to Oslo in March"   # same as: kite run "..."
kite run "summarize" --cwd . --agent codex --timeout 10m  # one-word tasks need `run`
```

Steps go to stderr, the final answer to stdout. Flags:

- `--agent claude-code|codex|acp:<name>|openai:<provider>`: default is the cheapest installed, signed-in agent; when it fails (a rate limit) the task runs once more with the next one.
- `--model <model>`: that agent's model.
- `--profile <profile>`: the Kite profile whose cookies and sign-ins the task browses with. Pass it when the task needs a specific account (work vs personal).
- `--cwd <folder>`: the chat's project folder (default `~/Kite`); Kite asks the user once per folder.
- `--permission guard|full-access`: `guard` is the default. Use `full-access` only when the user asked for it; Kite refuses it unless the user enabled Settings › Permissions › "Allow CLI to request Full Access".
- `--timeout 90s|10m|2h`: stop waiting (the session keeps running in Kite).
- `--json`: one JSON object per line on stdout: `{"type":"session","id":12}`, `{"type":"step","text":...}`, `{"type":"approval","text":...}`, `{"type":"result","id":12,"status":"done","answer":...}`.
- `--title <title>`: the chat's title in Kite.

Exit codes: 0 done, 1 failed, stopped or timed out, 2 bad usage.

Write the task self-contained (Kite's agent sees nothing of your conversation) and say what to report back. The task is a normal Kite chat labelled "via CLI"; the user can watch it, and its browser tabs show in Kite's Agent Activity. The first task after Kite starts asks the user "Let CLI run tasks in Kite?". While a task waits for an approval, tell the user to answer it in Kite.

Follow and steer sessions you started:

```sh
kite session list
kite session status <id>
kite session steer <id> "only direct flights"     # into the running turn
kite session queue <id> "then book the cheapest"  # its own turn, after the running one
kite session stop <id>
```

Memory and history (read-only):

```sh
kite memory search "seat preference"   # what the user told Kite to remember
kite history search "rust docs"        # pages the user visited
```

Search memory before tasks that depend on the user's taste or habits (which sites, accounts, where files go, writing style).

## MCP: `kite mcp`

`kite mcp` is a stdio MCP server that talks to the running Kite. `kite mcp --memory` exposes only `memory_search` and `kite_history_search`.

Claude Code:

```sh
claude mcp add --scope user kite -- kite mcp
```

Codex (`~/.codex/config.toml`):

```toml
[mcp_servers.kite]
command = "kite"
args = ["mcp"]
tool_timeout_sec = 3600
```

Other clients:

```json
{"mcpServers": {"kite": {"command": "kite", "args": ["mcp"]}}}
```

The user can also click Kite › Settings › MCP servers › "Use Kite with Claude Code" / "Codex", which adds the server and this skill. Restart the agent's session after adding it.

### Browser tools

- `tabs` lists tabs (id, url, title, profile). Tools act on the tab you last opened or used unless you pass `tab`.
- `open {url}` opens a new tab, waits for the load and returns the page snapshot. `navigate {url}` loads a URL in the current tab. `back`, `forward`, `close`.
- `snapshot`: the page as lines like `button "Sign in" [ref=e12]`. Pass refs to `click`, `type`, `fill`, `select`, `press`, `hover`, `upload`, `scroll`.
- Every action returns what changed (url, title, new text, dialogs, element gone). Read that instead of taking a new snapshot; snapshot again only to get refs for new content.
- `fill` replaces a field's value, `type` appends. Submit with `press {key: "Enter"}` or by clicking the button.
- Prefer `text` when you only need to read: it is cheaper than `snapshot`. Use `screenshot` only when layout or images matter.
- `wait {text}` for content that loads late, not fixed sleeps. `scroll {dy}` scrolls the page, `scroll {ref}` brings an element into view.
- `eval {expression}` runs JavaScript in the page; prefer the other tools for input (they send real events).
- `upload {ref, paths}` puts files on a file input (pass the input or the button that opens the picker; don't click it first).
- `dialog` reports an open alert/confirm/prompt (the page is frozen while one is open); `dialog {accept}` answers it.
- `autofill` fills the user's saved login from Kite's vault into the page's login form; you never see it, and the user approves.
- `web_read {url}`: public pages (docs, articles, product pages) without cookies; faster than `open`.

### Calling the site directly ("payload")

- `request {url, method, headers, body}` runs `fetch` inside a tab on that site, so the user's signed-in session applies. Use it for many records (lists, search, pagination, exports) instead of clicking through pages.
- Find the API first: call `network` (starts capturing), do the action once by clicking, call `network` again to see the fetch/XHR calls. `network {reload: true}` catches the calls a page makes while loading. Replay with `request`, changing only parameters.
- GET runs freely. POST, PUT, PATCH and DELETE ask the user; checkout, payment and billing paths ask every time. Prefer the UI for purchases and anything the user should watch.

### Memory, history and whole tasks

- `memory_search {query}`, `memory_write {text}` (one short lasting fact; never secrets), `history_search {query}`, `history_read {id}`, `kite_history_search {query}`, `kite_bookmarks`.
- `run_task {task, agent?, model?, profile?, cwd?, title?}` returns a session id at once; follow it with `session_status {id, since}` every few seconds (`working`, `waiting` for an approval in Kite, `done` with `answer`, `error`, `stopped`). `session_steer`, `session_queue`, `session_stop`, `session_list` as on the command line.

### Profiles

Your MCP browser tools use Kite's default profile. For another account's sign-ins, hand the task over with `kite run --profile <profile>` or `run_task {profile}`.

## Rules

- Approvals happen in Kite's UI, not in your chat. If the user denies an action, don't retry it or work around it; say what you needed and stop.
- Never ask for, read or type passwords. If a site needs a sign-in, ask the user to sign in in Kite (or use `autofill`) and wait.
- Never bypass Kite's approvals or permission checks (no raw CDP, no other browser on the user's profile data).
- Use `--permission full-access` only when the user enabled it and asked for it.
- Close the tabs you opened when done; leave the user's own tabs alone.
- Say which pages you used, with their URLs.
- If Kite is not running or a tool fails, report the error instead of guessing.
