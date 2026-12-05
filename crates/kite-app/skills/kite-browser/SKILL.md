---
name: kite-browser
description: How to use Kite's browser and memory tools (the `kite` MCP server) well. Use for any task on the web inside Kite - reading pages, filling forms, comparing sites, logging what you found - and whenever the user's preferences matter.
---

# Using Kite's tools

You run inside Kite, a web browser. The user watches the tabs you open. The `kite` MCP server gives you the browser and the user's memory.

## Memory first
- Before a task that depends on taste or habits (where to save files, which sites, accounts, writing style, travel or shopping preferences), call `memory_search` with a few plain words.
- When the user tells you something lasting about themselves ("I always fly KLM", "save reports in ~/Reports"), save it with `memory_write`: one short self-contained sentence, a few tags. Never save passwords or secrets.

## Reading pages
- `open` a URL: it waits for the load and returns the page snapshot. No separate `snapshot` needed.
- Prefer `text` when you only need to read; it is cheaper than `snapshot`. Use `screenshot` only when layout or images matter.
- The user's open tabs are listed in `<kite_context>` before the prompt. Pass `tab` to act on one of them; otherwise tools use the tab you last opened or used.

## Acting on pages
- Snapshot lines look like `button "Sign in" [ref=e12]`. Pass the ref to `click`, `type`, `fill`, `select`, `press`, `hover`.
- Every action answers with what changed (url, title, new text, dialogs, element gone). Read that instead of taking a new snapshot after each step; snapshot again only for refs of new content.
- `fill` replaces a field's value, `type` appends. Submit with `press` `Enter` or by clicking the button.
- Use `wait` with `text` for content that loads late, not fixed sleeps.

## Clicking or calling the site directly ("payload")
- Click and type (above) for one-off steps, anything the user should watch, and sites you don't know yet.
- Call the site's own HTTP API with `request` when you need many records (lists, search results, pagination, exports), would repeat the same clicks many times, or the UI is slow. It runs `fetch` in a tab on that site, so the user's sign-in applies.
- Find the API first: `network` (starts capturing), do the action once by clicking, then `network` again. It lists the page's fetch/XHR calls with method, url, status, request body and a response preview. `network` with `reload: true` catches the calls a page makes while loading. Then replay the call with `request`, changing only parameters (page, query, ids). Copy headers the call needs (CSRF tokens, `content-type`); Authorization and Cookie are redacted and the session cookie is sent anyway.
- GET requests run freely. POST, PUT, PATCH and DELETE change things: Kite asks the user (once per site and method), and anything on a checkout, payment, order or billing path asks every time. Prefer the UI for purchases and anything the user should see happen.
- Public pages that need no sign-in (docs, articles, product pages): `web_read` is faster than `open`; it returns title, text and JSON-LD without cookies.

## Permissions
- Kite asks the user before sending, paying, signing in or anything outside the project folder. If the user denies, don't retry the same thing; say what you needed and stop.
- Never ask for or type passwords; if a site needs a sign-in, tell the user to sign in in that tab and wait.

## Finishing
- Close tabs you opened only for yourself when done (`close`); leave the user's own tabs alone.
- Say which pages you used, with their URLs.
