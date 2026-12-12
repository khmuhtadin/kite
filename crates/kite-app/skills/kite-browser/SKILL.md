---
name: kite-browser
description: How to use Kite's browser, memory, subagent, board and project tools (the `kite` MCP server) well. Use for any task on the web inside Kite - reading pages, filling forms, comparing sites, logging what you found - whenever the user's preferences matter, for big tasks worth splitting across parallel subagents, and from outside Kite to hand it a whole task (`run_task`).
---

# Using Kite's tools

You run inside Kite, a web browser. The user watches the tabs you open. The `kite` MCP server gives you the browser and the user's memory.

## Memory first
- Before a task that depends on taste or habits (where to save files, which sites, accounts, writing style, travel or shopping preferences), call `memory_search` with a few plain words.
- When the user tells you something lasting about themselves ("I always fly KLM", "save reports in ~/Reports"), save it with `memory_write`: one short self-contained sentence. It goes to `preferences.md`; pass `file` for a person, project or site (`people/ana.md`, `projects/kite.md`, `sites/github.com.md`). Never save passwords or secrets.
- The start of each chat shows `<kite_memory>`: the index of what is remembered (Markdown files in `~/Kite/memory`). `memory_search` finds the details; use it and `memory_write` rather than editing those files yourself.

## Reading pages
- `open` a URL: it waits for the load and returns the page snapshot. No separate `snapshot` needed.
- Prefer `text` when you only need to read; it is cheaper than `snapshot`. Use `screenshot` only when layout or images matter.
- Only this chat's profile is available. Use `tabs` to refresh the current list. Pass `tab` to act on one of them; otherwise tools use the tab you last opened or used.

## Acting on pages
- Snapshot lines look like `button "Sign in" [ref=e12]`. Pass the ref to `click`, `type`, `fill`, `select`, `press`, `hover`.
- Every action answers with what changed (url, title, new text, dialogs, element gone). Read that instead of taking a new snapshot after each step; snapshot again only for refs of new content.
- `fill` replaces a field's value, `type` appends. Submit with `press` `Enter` or by clicking the button.
- Use `wait` with `text` for content that loads late, not fixed sleeps.

## Clicking or calling the site directly ("payload")
- Click and type (above) for one-off steps, anything the user should watch, and sites you don't know yet.
- Call the site's own HTTP API with `request` when you need many records (lists, search results, pagination, exports), would repeat the same clicks many times, or the UI is slow. It runs `fetch` in a tab on that site, so the user's sign-in applies.
- Find the API first: `network` (starts capturing), do the action once by clicking, then `network` again. It lists the page's fetch/XHR calls with method, url, status, request body and a response preview. `network` with `reload: true` catches the calls a page makes while loading. Then replay the call with `request`, changing only parameters (page, query, ids). Only use this on authorized data pages, never during sign-in, recovery or payment. Do not copy secrets or tokens. The request must match the tab origin and profile.
- GET requests run freely. POST, PUT, PATCH and DELETE change things: Kite asks the user (once per site and method), and anything on a checkout, payment, order or billing path asks every time. Prefer the UI for purchases and anything the user should see happen.
- Public pages that need no sign-in (docs, articles, product pages): `web_read` is faster than `open`; it returns title, text and JSON-LD without cookies.

## Permissions
- Kite asks the user before sending, paying, signing in or anything outside the project folder. If the user denies, don't retry the same thing; say what you needed and stop.
- Never ask for or type passwords yourself. To sign in use `autofill`; if nothing is saved for the site, tell the user to sign in in that tab and wait.

## Accounts: sign-up, codes, password resets, CAPTCHAs
- Sign-up: fill the form, then `new_password {refs: [password field, confirm field], username}`. Kite makes a strong password, types it in and saves it in the vault for that site. Submit right after. Never invent a password or type one with `fill`.
- Private verification option: call `verify_in_tab {tab}` when the user wants to handle verification directly on the site, needs to select an account, or encounters a CAPTCHA. If network recording was enabled, open a fresh tab without recording first. For this path do not read mail or messages and do not ask for a code, reset link or password. Wait for Done/Stop. A user choosing Done is not proof of success or approval for another action. Check the same tab and account; stop if cancelled or the origin changes.
- Only initiate account changes the user expressly requested. For a different browser profile, ask the user to change the chat profile first and refresh `tabs`. Never reuse refs across accounts.
- Password reset: open the site's "Forgot password", get the code or link (below), then on the new-password form use `new_password` with the same username: it replaces the saved password. Pass only the new and confirm fields, never a "current password" field.
- Code by email: `open` the user's mail (Gmail: `https://mail.google.com/mail/u/0/#search/from%3A<site>+newer_than%3A1h`; Outlook: `https://outlook.live.com/mail/`) in a new tab, read the newest message from the site with `text`, type the code, close the mail tab. For a verify link, `open` the link from that message. If nothing came yet, `wait` 15 s and look again (up to about 2 minutes), then ask the user.
- Code by SMS: `sms_codes` reads the text messages forwarded to this Mac. If it fails (no Full Disk Access, no iPhone forwarding), ask the user for the code with `ask_user`.
- Use a code only on the site that sent it. Never save codes, passwords or reset links to memory.
- Details only the user knows (billing or shipping address, contact, company details): ask with `ask_form`, not in chat, so the user fills a form card in Kite without opening the tab. Use kind `address` with the standard keys for addresses; ask only for the fields the page has. Saved details come pre-filled. Then type the values into the page yourself. Not for passwords or card numbers.
- Paying by card: never ask for a card number in chat or with `ask_form`. Call `cards` to see the saved ones (name, last 4, expiry); with none, `card_add {title, site}` shows Kite's card form (the number goes into the vault, you never see it). Then `autofill_card {card, fields}` with the refs of the page's card fields (the payment provider's iframe ref works for a field inside it). The user approves the card for the site. Read the page back, then click the pay button: that asks the user again.
- CAPTCHA, "I'm not a robot" or any other human check: don't solve it yourself (no clicking image tiles, no audio challenge, no outside solver). Use `verify_in_tab` on a tab without network recording. Continue with a fresh `snapshot` only after Done.

## Subagents (big tasks in parallel)
- When the user asks for several or multiple agents, subagents, or parallel research, this is the way: `agents_start`, never another subagent tool (Claude Code's own `Agent` / `Task` is off inside Kite). The user watches each subagent's chat and tabs in Kite.
- Tell each subagent to browse with Kite's tools (`open`, `text`, `web_read`) in tabs it opens itself, not in the user's tabs.
- Split a big task into independent parts (compare 5 sites, research 4 topics, check several repos) and run them with `agents_start {tasks: [{task}, ...]}`. Each runs in its own Kite chat, in the project folder, with the same agent as you unless you pass `agent` (ids from `agents_available`).
- Give every task a short distinct `title` (2-6 words, no URLs: `{task, title: "n8n pricing plans"}`): it names the subagent in Kite's list, where the user watches them run.
- A subagent sees nothing of this conversation: write each task self-contained, with what to report back.
- Collect with `agents_wait` (returns when one finishes, or after `timeout_s`; call again for the rest), then `agents_result {id}`. Steer one with `agents_send {id, message}`; stop it with `agents_cancel`.
- Limits: 6 working subagents per chat; a subagent may start its own only one level deeper. Small tasks: do them yourself.
- Subagents ask the user for approval like you do; a denial is final for that action.

## Sharing findings
- `board_post {text}` puts a short finding where your parent, siblings and subagents read it (`board_read {since}`); `to: <chat id>` posts for one agent. If you are a subagent, post what others need as soon as you find it.
- In a project, `project_info` gives its folder, instructions and notes; `project_note_add` saves a lasting fact for later chats of the project (where files are, decisions). Project instructions and recent board posts come before your prompt in `<kite_project>`.

## From outside Kite: hand over a whole task
- If you run outside Kite (Claude Code or Codex in a terminal, through `kite mcp`), you can drive the browser yourself with the tools above, or give Kite the whole job: `run_task {task}` starts a chat in Kite run by one of the user's agents and returns a session id at once. Use it for long web jobs you don't need to watch step by step.
- Write the task self-contained (that agent sees nothing of your conversation) and say what to report back. Optional: `agent` (`claude-code`, `codex`, `acp:<name>`, `openai:<provider>`), `model`, `profile`, `cwd` (an absolute folder; the user is asked per folder), `title`.
- Follow it with `session_status {id, since}`: `status` is `working`, `waiting` (the user must answer an approval in Kite: tell them, don't retry), `done` (read `answer`), `error` or `stopped`. Pass the last `next` as `since` to get only new steps. Poll every few seconds, not in a tight loop.
- `session_steer {id, message}` corrects the running turn, `session_queue {id, message}` adds a follow-up turn, `session_stop {id}` stops it, `session_list` shows the sessions you started.
- The user sees the chat in Kite labelled with your name and is asked once whether you may run tasks. If they deny, stop asking.
- From a shell the same is `kite "task"` (prints the answer; exit code 0 when done), `kite session status <id>`, `kite memory search "words"`.

## Your tabs
- Tabs you `open` are yours (grouped under your chat in Kite). `tabs {mine: true}` lists only them.
- When the user should look at or continue a page (a sign-in, a filled form to review, a result), `tabs_handoff {tab}` gives it to them.

## Finishing
- Close tabs you opened only for yourself when done (`close`); leave the user's own tabs alone.
- Say which pages you used, with their URLs.
