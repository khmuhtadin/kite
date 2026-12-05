--!strict
-- The host contract: every shared key Rust publishes and every action it accepts. This file is authoritative;
-- crates/kite-app/src/main.rs (`actions`) and src/tabs.rs (`publish`) implement it. Add, don't rename.
-- Ids are numbers. Features read state through `host/init.luau` (`require("@host")`), never `ui.shared` directly.

-- ── Keys (Rust → Luau, `ui.shared`) ──────────────────────────────────────────────────────────────────────────────

-- `kite.live`: boolean. True when the Rust host runs the script; false under a plain `zgx run ui/` (the mock).

-- `kite.tabs`: { Tab }, in sidebar order. Exactly one tab is `active` once any exists.
--   `title`     the page's title, or its URL until it has one
--   `favicon`   "host:fav<id>" (an image Rust registered with ScriptHost::image) or nil
--   `progress`  0..1, the main frame's load progress (meaningful while `loading`)
export type Tab = {
	id: number,
	title: string,
	url: string,
	favicon: string?,
	loading: boolean,
	progress: number,
	active: boolean,
	can_back: boolean,
	can_forward: boolean,
}

-- ── Actions (Luau → Rust, `ui.invoke(name, arg)`) ───────────────────────────────────────────────────────────────
--   new_tab     arg: string? (URL or search text; nil opens the start page). The new tab becomes active.
--   close_tab   arg: number? (tab id; nil closes the active tab). Closing the last tab opens a fresh one.
--   select_tab  arg: number (tab id)
--   navigate    arg: string (what was typed in the omnibox: a URL, a host, or search text) in the active tab
--   back, forward, reload, stop   no arg; act on the active tab
--   focus_page  no arg; gives the keyboard to the active page

-- ── Commands (Luau, `ui.command`) Rust runs by id ───────────────────────────────────────────────────────────────
-- While a page has the keyboard, CEF hands Kite's shortcuts to Rust first (tabs.rs `shortcut`), which runs the
-- command with the same id: new_tab (⌘T), close_tab (⌘W), focus_omnibox (⌘L), reload (⌘R), back (⌘[), forward (⌘]).

local M = {}
M.actions = { "new_tab", "close_tab", "select_tab", "navigate", "back", "forward", "reload", "stop", "focus_page" }
M.commands = { "new_tab", "close_tab", "focus_omnibox", "reload", "back", "forward" }
return M
