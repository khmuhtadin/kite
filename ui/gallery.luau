--!strict
-- The gallery: every feature alone over the mock host, and every kit component. Run it without Rust:
--   zgx-run ui/gallery.luau [entry]
-- The entry is the `gallery_entry` state (zgx inspect: `set gallery_entry '"approval:pay"'`); the stage is `#stage`.
local T = require("./kit/tokens")
local B = require("./kit/button")
local Icons = require("./kit/icons")
local Orb = require("./kit/orb")
local Menu = require("./kit/menu")
local Popover = require("./kit/popover")
local Dialog = require("./kit/dialog")
local Toast = require("./kit/toast")
local Toggle = require("./kit/toggle")
local Field = require("./kit/field")
local Tip = require("./kit/tooltip")
local Segmented = require("./kit/segmented")
local LightGrid = require("./kit/lightgrid")
local H = require("./host")
local Shell = require("./shell")
local Panel = require("./features/agent")
local Settings = require("./features/settings")
local Sidebar = require("./features/sidebar")
local Projects = require("./features/agent/projects")
local Composer = require("./features/agent/composer")
local Running = require("./features/agent/running")
local MemoryPage = require("./features/settings_memory")
local Timeline = require("./features/agent/timeline")

local C, M = T.color, T.motion

local ENTRIES = {
	"shell", "panel", "panel:empty", "panel:streaming", "panel:error",
	"approval:read", "approval:write_in_project", "approval:write_outside", "approval:shell",
	"approval:shell_destructive", "approval:send", "approval:pay", "approval:signin", "approval:browse",
	"settings", "settings:providers", "settings:permissions", "settings:full", "settings:mcp", "settings:import",
	"shell:hidden", "shell:peek", "shell:full", "sidebar", "kit",
}
for _, e in { "approval:click", "approval:card", "settings:checks", "settings:bin", "settings:appearance" } do
	table.insert(ENTRIES, e)
end
-- Settings' Ask-style pages (features/settings.luau ROUTES) not covered elsewhere, and the nav's search.
for _, e in { "settings:shortcuts", "settings:spaces", "settings:tabs", "settings:performance", "settings:extensions",
	"settings:privacy", "settings:private", "settings:developer", "settings:about", "settings:search" } do
	table.insert(ENTRIES, e)
end
-- The agent panel and Settings, redesigned (features/agent, features/settings*).
for _, e in { "panel:running", "panel:project", "panel:subagents", "panel:rich", "panel:takeover", "panel:summary",
	"panel:working", "panel:dictation", "panel:newproject", "approval:click_preview", "approval:write_config",
	"approval:read_outside", "approval:script", "approval:request", "approval:kite_settings", "approval:tasks", "settings:general",
	"settings:automations", "settings:skills", "settings:memory", "settings:risky" } do
	table.insert(ENTRIES, e)
end
-- Composer context: the page chip and @ attachments, the @ picker, a selection's Translate.
for _, e in { "panel:context", "panel:mention", "panel:selection" } do
	table.insert(ENTRIES, e)
end
-- Browser features (sidebar, page overlays, popovers) and appearance.
local BROWSER = {
	"browser", "shell:light", "shell:comfortable", "shell:split", "page:split", "page:peek", "page:switcher", "page:dialog:alert",
	"page:dialog:confirm", "page:dialog:prompt", "page:dialog:beforeunload", "page:private", "page:locked", "page:zoom",
	"sidebar:tidying", "sidebar:light", "pop:shield", "pop:boost", "pop:downloads", "pop:archive", "pop:space",
}
for _, e in BROWSER do
	table.insert(ENTRIES, e)
end
-- Profiles: Settings › Profiles, the composer's profile pill, the sidebar's profile marks.
for _, e in { "settings:profiles", "panel:profile", "sidebar:profiles" } do
	table.insert(ENTRIES, e)
end
-- Memory: Settings › Memory's History and Configure tabs (Overview is "settings:memory"), an open file, and a chat
-- that is not remembered.
for _, e in { "settings:memory-history", "settings:memory-configure", "settings:memory-file", "panel:forgetful" } do
	table.insert(ENTRIES, e)
end
-- Agent activity: the view over the page (three agent tabs; none), and the panel's timeline.
for _, e in { "activity", "activity:empty", "panel:timeline" } do
	table.insert(ENTRIES, e)
end
-- Passwords: Settings › Passwords, the omnibox's key chip with its sheet open, the offer after a login was sent.
for _, e in { "settings:passwords", "page:autofill", "page:savelogin" } do
	table.insert(ENTRIES, e)
end
local Passwords = require("./features/passwords")
-- The new-tab page (Search and Agent modes) and the search palette (empty, and with a query).
for _, e in { "newtab", "newtab:agent", "palette", "palette:query" } do
	table.insert(ENTRIES, e)
end
local Newtab = require("./features/newtab")
local Palette = require("./features/palette")
-- Context awareness: Settings › Memory › Awareness, on (desktop apps waiting for Accessibility) and off.
for _, e in { "settings:awareness", "settings:awareness-off" } do
	table.insert(ENTRIES, e)
end
-- Computer use: Settings › Computer Use, its approval card, the panel and the Activity view while an agent controls
-- Mail (with the red banner over the page).
for _, e in { "settings:computer", "approval:computer", "panel:computer", "activity:computer" } do
	table.insert(ENTRIES, e)
end
-- Full-screen chat and live subagents: the conversation full-screen with the page (and with its Live tab), and the
-- panel while four subagents research n8n (their list under the step that started them, timers and status marks, a
-- finished one's result, Claude Code's own subagent, the slim strip over the composer).
for _, e in { "fullscreen", "fullscreen:subagents", "panel:subagents-live" } do
	table.insert(ENTRIES, e)
end
local Full = require("./features/agent_full")
-- The agent panel, simpler (fx/panel): the panel at 320, 420 and 520 px wide (the agent working), the title menu
-- over a long conversation, the loadouts popover and its models view, and Settings › Models (a Claude Code loadout,
-- an Antigravity one, one whose model Claude Code no longer lists).
for _, e in { "panel:320", "panel:420", "panel:520", "panel:history", "panel:loadouts", "panel:loadouts-low", "panel:loadouts-medium", "panel:loadouts-max",
	"panel:loadouts-models", "settings:models", "settings:models-antigravity", "settings:models-stale" } do
	table.insert(ENTRIES, e)
end
local Header = require("./features/agent/header")
local Loadouts = require("./features/agent/loadouts")
local ModelsPage = require("./features/settings_models")
-- The sidebar: dragged wider, its bookmarks with a folder open, the page popup, the profile switcher.
for _, e in { "sidebar:resize", "sidebar:bookmarks", "pop:extensions" } do
	table.insert(ENTRIES, e)
end
-- The sidebar at its narrowest, compact, default and wider widths: the strip and the foot fit at each; and dragged
-- under the collapse threshold (it slides off and fades: let go, it folds away).
for _, e in { "sidebar:w160", "sidebar:w180", "sidebar:w200", "sidebar:w210", "sidebar:w240", "sidebar:w320", "sidebar:w480",
	"sidebar:collapsing", "pop:more", "pop:spaces" } do
	table.insert(ENTRIES, e)
end
-- Platform: Settings › Assistant and Capabilities, Import after a run, a site asking for the camera and microphone.
for _, e in { "settings:assistant", "settings:capabilities", "page:permission" } do
	table.insert(ENTRIES, e)
end
-- Drag and drop: a tab over a tab group (lit), over the pinned grid (it takes the cell, the tiles make room), over the
-- page (its right half lit); and the split ⌘\ makes, a new-tab pane beside the page.
-- dnd:split-left: over the left half (the page slides right); dnd:split3: over the right of a 2-split (three columns).
for _, e in { "dnd:group", "dnd:pinned", "dnd:split", "dnd:split-left", "dnd:split3", "page:splitnew" } do
	table.insert(ENTRIES, e)
end
-- Split rows: a split as one sidebar row (two tabs, three, a pinned tab with one of the space), and a pinned tab
-- closed with ⌘W (its tile flat, its page unloaded).
for _, e in { "sidebar:split2", "sidebar:split3", "sidebar:splitpinned", "sidebar:pinclosed" } do
	table.insert(ENTRIES, e)
end
-- The import wizard: its steps, Safari waiting for Full Disk Access, and the first-run welcome.
for _, e in { "import:browsers", "import:profiles", "import:review", "import:progress", "import:done", "import:safari-fda", "import:welcome" } do
	table.insert(ENTRIES, e)
end
local ImportWizard = require("./features/import_wizard")
-- The agent at work (fx/working): the run line and its steps with subagents, the question card, the control pill
-- over the slim subagents strip, the bar under the page it drives, the full-screen view (its agent tabs closable),
-- the project menu and the sidebar's working pill.
for _, e in { "panel:working-run", "panel:question", "panel:form", "panel:card", "panel:control", "page:control-bar", "fullscreen:working",
	"pop:project-menu", "sidebar:working-pill" } do
	table.insert(ENTRIES, e)
end
-- Tab management (fx/tabmgmt): the sidebar's rows at their size, the Bookmarks section resized by its divider, an
-- agent's tabs as one group row (folded, and open), and a tab dragged halfway down the list (the rows made room).
for _, e in { "sidebar:rows", "sidebar:bookmarks-resize", "sidebar:agentgroup", "sidebar:agentgroup-open", "dnd:reorder-mid" } do
	table.insert(ENTRIES, e)
end
local ProjectMenu = require("./features/agent/projectmenu")
-- The whole app zoomed (⌘+ ⌘−): the shell at 80, 100, 125 and 150%.
for _, e in { "shell:zoom80", "shell:zoom100", "shell:zoom125", "shell:zoom150" } do
	table.insert(ENTRIES, e)
end
-- The kit's overlays open (menu with a checked row, a shortcut, a separator, a submenu and a danger row; popover;
-- dialog; the three toasts; a tooltip), the import wizard full-window over the Light grid (no sidebar), the strip's
-- ⋯ at a narrow sidebar, and the extensions' Manage view.
for _, e in { "kit:menu", "kit:popover", "kit:dialog", "kit:toast", "kit:tooltip", "wizard:browsers", "wizard:profiles",
	"wizard:review", "wizard:progress", "wizard:done", "wizard:safari-fda", "pop:extensions-manage" } do
	table.insert(ENTRIES, e)
end
local Pages = require("./features/pages")
local Tabtools = require("./features/tabtools")
local Extensions = require("./features/extensions")
local Bookmarks = require("./features/bookmarks")
local POPS = { shield = Pages.shieldOpen, boost = Pages.boostOpen, downloads = Pages.downloadsOpen, archive = Tabtools.archiveOpen,
	space = Tabtools.editOpen, extensions = Extensions.open,
	more = Sidebar.moreOpen, spaces = Tabtools.pickerOpen, ["project-menu"] = ProjectMenu.open,
	["extensions-manage"] = Extensions.open }
local entry = ui.state("gallery_entry", ui.args[1] or "shell")

-- The main screens in the light theme: any entry with ":light" on the end is that entry, light.
for _, e in { "kit", "newtab", "palette", "panel", "approval:shell", "settings:general", "settings:permissions", "fullscreen",
	"import:browsers" } do
	table.insert(ENTRIES, e .. ":light")
end
local function base(e: string): string
	return string.match(e, "^(.+):light$") or e
end

-- Each entry's mock scenario.
ui.effect(function()
	local e = base(entry:get())
	if string.sub(e, 1, 9) == "approval:" then
		H.mock.scenario(e)
	elseif string.sub(e, 1, 6) == "panel:" then
		H.mock.scenario(string.sub(e, 7))
	else
		H.mock.scenario("conversation")
	end
	Projects.page:set(if e == "panel:project" then 1 else 0)
	Projects.creating:set(e == "panel:newproject")
	Running.expanded:set(e == "panel:running")
	Timeline.expanded:set(e == "panel:timeline")
	H.mock.activity(if e == "activity" or e == "activity:computer" then "live" elseif e == "activity:empty" then "empty" else "closed")
	H.mock.computer(if e == "settings:computer" then "settings" elseif e == "panel:computer" or e == "activity:computer" then "active" else "off")
	-- Risky checks turned off: their warnings.
	for _, category in { "pay", "shell_destructive", "write_config" } do
		H.mock.set_check({ category = category, check = if e == "settings:risky" then "never" else "always" })
	end
	H.mock.set_check({ category = "send", check = "always" })
	for _, category in { "read_outside", "write_outside", "signin", "script", "upload" } do
		H.mock.set_check({ category = category, check = if e == "settings:checks" then "first_time" else "always" })
	end
	H.ai_enabled:set(e ~= "settings:awareness-off")
	if e == "settings:general" then
		H.browser:patch({ confirm_quit = true })
	end
	if e == "settings:permissions" or e == "settings:checks" or e == "settings:risky" or e == "settings:full" then
		H.show_click_target:set(true)
		H.remembered:set({})
	end
	Composer.draft:set(if e == "panel:working" then "and keep it under 200 words"
		elseif e == "panel:context" then "Compare this with my notes"
		elseif e == "panel:mention" then "Compare this with @no"
		else "")
	Composer.pageOff:set(0)
	Composer.attached:set(if e == "panel:context"
		then {
			{ kind = "file", ref = "~/Projects/notes/notes/q3-report.md", title = "q3-report.md", detail = "notes/q3-report.md" },
			{ kind = "memory", ref = "Prefers direct flights", title = "Prefers direct flights", detail = "travel" },
		}
		else {})
	local pageName = string.match(e, "^settings:(.+)$")
	local memoryTab = pageName and string.match(pageName, "^memory%-(.+)$")
	if pageName == "awareness-off" then
		pageName = "assistant"
	elseif pageName == "models-antigravity" or pageName == "models-stale" then
		pageName = "models"
	elseif pageName == "awareness" then
		H.mock.set_awareness(true)
		pageName, memoryTab = "memory", "awareness"
	end
	if pageName and string.sub(pageName, 1, 6) == "memory" then
		pageName = "memory"
		MemoryPage.show(memoryTab)
		if memoryTab == "configure" then
			ui.after(400, function() MemoryPage.confirmForget:set(true) end)
		end
	end
	-- The import wizard (Settings › Import): each step over the mock's Dia, Aside, Ask and Safari.
	local imp = string.match(e, "^import:(.+)$") or string.match(e, "^wizard:(.+)$")
	if imp == "welcome" or string.sub(e, 1, 7) == "wizard:" then
		pageName = nil
	elseif imp then
		pageName = "import"
	end
	if imp or pageName == "import" then
		ImportWizard.scene(if imp == nil or imp == "welcome" then "browsers" else imp)
	end
	Settings.query:set(if e == "settings:search" then "priv" else "")
	if pageName == "search" then
		pageName = "privacy"
	end
	Settings.page:set(if pageName == nil then "general" elseif pageName == "full" then "permissions" elseif pageName == "risky" then "permissions" else pageName)
	H.permission_mode:set(if e == "settings:full" or e == "shell:full" then "full" else "guard")
	H.sidebar:set(e ~= "shell:hidden" and e ~= "shell:peek")
	Sidebar.peek:set(e == "shell:peek")
	-- Browser scenarios and appearance.
	local width = tonumber(string.match(e, "^sidebar:w(%d+)$"))
	local collapsing = e == "sidebar:collapsing"
	local page = string.match(e, "^page:(.+)$") or (if width or collapsing then nil else string.match(e, "^sidebar:(.+)$"))
		or (if e == "shell:split" then "split2" else nil)
	if e == "dnd:reorder-mid" then
		page = "reorder"
	end
	H.mock.browser(page or (if string.sub(e, 1, 6) == "newtab" then "newtab" else "plain"))
	-- The strip's ⋯ shows under about 190 wide.
	if e == "pop:more" then
		width = 180
	elseif e == "pop:spaces" then
		width = 240
	end
	if width then
		H.sidebar_width:set(width)
	end
	Sidebar.dragWidth:set(100)
	Sidebar.dragging:set(collapsing)
	Newtab.mode:set(if e == "newtab:agent" then "agent" else "search")
	Newtab.text:set(if e == "newtab:agent" then "Plan a weekend in Lisbon under €600" else "")
	Palette.open:set(false)
	if string.sub(e, 1, 7) == "palette" then
		ui.after(500, function()
			Palette.show()
			Palette.query:set(if e == "palette:query" then "git" else "")
		end)
	end
	local zoom = tonumber(string.match(e, "^shell:zoom(%d+)$"))
	H.mock.set_ui_zoom(if zoom then zoom / 100 else 1)
	local light = base(entry:peek()) ~= entry:peek()
	local comfortable = e == "shell:comfortable"
	H.appearance:set({ theme = if light then "light" else "dark", density = if comfortable then "comfortable" else "compact",
		text_size = if comfortable then 15 else 13 })
	for _, open in POPS do
		open:set(false)
	end
	Passwords.sheetOpen:set(false)
	Header.menuOpen:set(false)
	Loadouts.open:set(false)
	if e == "settings:models" then
		ModelsPage.edit(1)
	elseif e == "settings:models-antigravity" then
		ModelsPage.edit(5)
	elseif e == "settings:models-stale" then
		ModelsPage.edit(6)
	else
		ModelsPage.editing:set(nil)
	end
	if e == "panel:history" or string.sub(e, 1, 14) == "panel:loadouts" then
		ui.after(500, function()
			(if e == "panel:history" then Header.menuOpen else Loadouts.open):set(true)
			if e == "panel:loadouts-models" then
				Loadouts.view:set("models")
			end
		end)
	end
	Bookmarks.folders:set(if e == "sidebar:bookmarks" then { ["Bookmarks Bar/Dev"] = true } else {})
	Tabtools.dragging:set(nil)
	Tabtools.pinPreview:set(nil)
	Tabtools.listPreview:set(nil)
	Tabtools.dropFolder:set(0)
	Tabtools.splitSide:set("")
	Tabtools.agentOpen:set(if e == "sidebar:agentgroup-open" then { ["6"] = true } else {})
	Bookmarks.dragH:set(nil)
	Bookmarks.shown:set(string.sub(e, 1, 18) ~= "sidebar:agentgroup" and e ~= "dnd:reorder-mid")
	Bookmarks.dividerHot:set(e == "sidebar:bookmarks-resize")
	if string.sub(e, 1, 4) == "dnd:" or e == "page:splitnew" then
		ui.after(400, function()
			if e == "dnd:reorder-mid" then
				-- The space's groups folded, so its loose tabs show.
				for _, id in { 10, 11, 12 } do
					H.act("edit_folder", { id = id, open = false })
				end
			end
			-- A tab of the space, not the active one, not in a folder.
			local tab = 0
			for _, t in H.tabs:peek() do
				local p = t :: any
				if not p.active and not p.pinned and p.folder == nil and p.visible ~= false and tab == 0 then
					tab = t.id
				end
			end
			if e == "dnd:split3" then
				local active = H.active()
				local other = 0
				for _, t in H.tabs:peek() do
					local p = t :: any
					if t.id ~= tab and not p.active and not p.pinned and p.folder == nil and p.visible ~= false and other == 0 then
						other = t.id
					end
				end
				if active then
					H.split:set({ tabs = { active.id, other }, ratios = { 0.5, 0.5 }, shown = true, gap = 6 })
				end
			end
			if e == "page:splitnew" then
				local active = H.active()
				H.act("new_tab")
				local fresh = H.active()
				if active and fresh then
					H.split:set({ tabs = { active.id, fresh.id }, ratios = { 0.5, 0.5 }, shown = true, gap = 6 })
				end
				return
			end
			Tabtools.dragging:set(tab)
			if e == "dnd:reorder-mid" then
				-- Over the third tab row below it: those rows slid up, its place open there.
				local list, seen, key = Tabtools.rows:peek(), 0, 0
				local from = table.find(list, tab) or 0
				for i = from + 1, #list do
					if type(list[i]) == "number" and key == 0 then
						seen += 1
						if seen == 3 then
							key = list[i]
						end
					end
				end
				Tabtools.listPreview:set({ tab = tab, key = key, after = true })
			elseif e == "dnd:group" then
				Tabtools.dropFolder:set(11)
			elseif e == "dnd:pinned" then
				Tabtools.pinPreview:set({ tab = tab, before = Tabtools.pinned:peek()[1] or 0 })
			else
				Tabtools.splitSide:set(if e == "dnd:split-left" then "left" else "right")
			end
		end)
	end
	H.mock.set_space_profile("default")
	if e == "page:autofill" then
		ui.after(500, function()
			Passwords.sheetOpen:set(true)
		end)
	end
	Extensions.view:set(if e == "pop:extensions-manage" then "manage" else "main")
	local pop = string.match(e, "^pop:(.+)$")
	if pop then
		H.panel:set(false)
		ui.after(500, function()
			POPS[pop]:set(true)
		end)
	elseif e == "browser" or string.sub(e, 1, 5) == "page:" or string.sub(e, 1, 8) == "activity" or string.sub(e, 1, 6) == "newtab"
		or string.sub(e, 1, 7) == "palette" or string.sub(e, 1, 4) == "dnd:" then
		H.panel:set(false)
	else
		H.panel:set(true)
	end
	local full = string.sub(e, 1, 10) == "fullscreen"
	if full then
		H.mock.scenario("subagents-live")
	end
	H.fullscreen:set(if full then { 20 } else {})
	Full.paneMode:set(if e == "fullscreen:subagents" then "live" else "page")
	if e == "pop:project-menu" then
		H.panel:set(true)
	end
	H.mock.working(e)
end)

local function frame(child: any, w: number?): any
	return ui.column {
		w = w,
		h_full = true,
		bg = C.window,
		border = 1,
		border_color = C.line_subtle,
		rounded = T.radius.lg,
		overflow = "hidden",
		child,
	}
end

-- An eyebrow: caps, tracked 8%, muted.
local function label(text: string): any
	return ui.text {
		text,
		color = C.text_muted,
		text_size = T.type.caps.size,
		weight = T.type.caps.weight,
		letter_spacing = T.type.caps.size * 0.08,
	}
end

-- Each button tone at md and sm, enabled and disabled.
local function buttonRow(tone: string, text: string): any
	local off = function()
		return true
	end
	return ui.row {
		gap = 12,
		items = "center",
		ui.text { tone, w = 80, color = C.text_muted, text_size = 13 },
		B.button { text, tone = tone },
		B.button { text, tone = tone, disabled = off },
		B.button { text, tone = tone, size = "sm" },
		B.button { text, tone = tone, size = "sm", disabled = off },
	}
end

local function kitPage(): any
	local menuOpen = ui.use_state(false)
	local popOpen = ui.use_state(false)
	local dialogOpen = ui.use_state(false)
	local on = ui.use_state(true)
	local off = ui.use_state(false)
	local keep = ui.use_state("forever")
	local name = ui.use_state("")
	local orbs = {}
	for _, s in { "idle", "working", "waiting", "question", "done", "error" } do
		table.insert(orbs, ui.column { items = "center", gap = 8, Orb { status = s, size = 40 }, ui.text { s, color = C.text_muted, text_size = T.type.small.size } })
	end
	local smallOrbs = {}
	for _, s in { "idle", "working", "waiting", "question", "done", "error" } do
		table.insert(smallOrbs, Orb { status = s, size = 16 })
	end
	return ui.scroll {
		grow = 1,
		ui.column {
			p = 32,
			gap = 28,
			ui.column { gap = 12, label("WORKING MARK"), ui.row { gap = 28, table.unpack(orbs) }, ui.row { gap = 14, table.unpack(smallOrbs) } },
			ui.column {
				gap = 12,
				label("BUTTONS  /  DEFAULT, DISABLED  /  MD AND SM"),
				buttonRow("primary", "Allow once"),
				buttonRow("secondary", "Secondary"),
				buttonRow("ghost", "Ghost"),
				buttonRow("danger", "Deny"),
				ui.row {
					gap = 8,
					items = "center",
					B.button { "Small", size = "sm", icon = "copy" },
					B.icon { icon = "gear", tooltip = "Settings", keys = "⌘,", on_click = function() end },
					B.icon { icon = "history", tooltip = "Chats", on_click = function() end },
				},
			},
			ui.column {
				gap = 12,
				label("TOGGLE, SEGMENTED CONTROL, TEXT FIELD"),
				ui.row {
					gap = 28,
					items = "end",
					Toggle { label = "Demo on", on = on, on_change = function(v: boolean)
						on:set(v)
					end },
					Toggle { label = "Demo off", on = off, on_change = function(v: boolean)
						off:set(v)
					end },
					Segmented { value = function()
						return keep:get()
					end, options = { { "30", "30 days" }, { "90", "90 days" }, { "forever", "Forever" } }, on_pick = function(v: any)
						keep:set(v)
					end },
					ui.column { w = 170, Field { label = "Name", value = name, placeholder = "OpenRouter" } },
				},
			},
			ui.column {
				gap = 12,
				label("OVERLAYS (OPEN ONE: KIT:MENU, KIT:POPOVER, KIT:DIALOG, KIT:TOAST, KIT:TOOLTIP)"),
				ui.row {
					gap = 8,
					Menu.menu {
						id = "demo-menu",
						open = menuOpen,
						label = "Menu",
						anchor = B.button { "Menu", id = "menu-trigger", on_click = function()
							menuOpen:set(not menuOpen:peek())
						end },
						Menu.header("AGENTS"),
						Menu.item { label = "Claude Code", detail = "2.1.337", checked = true, lead = Orb { status = "done", size = 12 }, on_click = function() end },
						Menu.item { label = "Codex", detail = "0.171.0", checked = false, lead = Orb { status = "idle", size = 12 }, on_click = function() end },
						Menu.separator(),
						Menu.item { label = "New chat", icon = "compose", shortcut = "⌘⇧E", on_click = function() end },
						Menu.item { label = "Delete chat", icon = "trash", danger = true, on_click = function() end },
					},
					Popover {
						open = popOpen,
						label = "Popover",
						anchor = B.button { "Popover", id = "pop-trigger", on_click = function()
							popOpen:set(not popOpen:peek())
						end },
						ui.column { p = 8, gap = 6, ui.text { "Popover", weight = 600 }, ui.text { "Anchored, flips, closes on Escape.", color = C.text_muted, wrap = true } },
					},
					B.button { "Dialog", id = "dialog-trigger", on_click = function()
						dialogOpen:set(true)
					end },
					B.button { "Toast", id = "toast-trigger", on_click = function()
						Toast.show("Saved OpenRouter", { kind = "success" })
					end },
					ui.row(Tip.add({ px = 10, h = 30, items = "center", rounded = T.radius.md, bg = C.raised, ui.text { "Hover me" } }, "A tooltip", "⌘K")),
				},
				Dialog {
					open = dialogOpen,
					title = "Delete this chat?",
					w = 400,
					ui.column {
						px = 24,
						pb = 24,
						gap = 20,
						ui.text { "The transcript is removed. Files the agent wrote stay where they are.", wrap = true, color = C.text_secondary, line_height = 21 },
						ui.row { justify = "end", gap = 8, B.button { "Cancel", on_click = function()
							dialogOpen:set(false)
						end }, B.button { "Delete", tone = "danger", on_click = function()
							dialogOpen:set(false)
						end } },
					},
				},
			},
			ui.column { gap = 12, label("ICONS"), ui.row { gap = 12, color = C.text_secondary, (function()
				local icons = {}
				for _, n in { "folder", "file", "pencil", "terminal", "globe", "search", "mail", "card", "key", "eye", "warning", "gear", "history", "compose", "panel", "copy", "check", "trash", "plug", "shield" } do
					table.insert(icons, Icons.icon(n, 16))
				end
				return table.unpack(icons)
			end)() } },
		},
	}
end

-- One kit overlay, open (kit-components-2): the menu, the popover, the dialog, the toasts, a tooltip.
local function kitOpen(which: string): any
	local open = ui.use_state(false)
	local sub = ui.use_state(false)
	if which == "menu" or which == "popover" or which == "dialog" then
		ui.after(400, function()
			open:set(true)
			if which == "menu" then
				ui.after(300, function()
					sub:set(true)
				end)
			end
		end)
	end
	local noop = function() end
	local body: any
	if which == "menu" then
		body = Menu.menu {
			open = open,
			label = "Tab",
			w = 260,
			anchor = B.button { "Menu", on_click = function()
				open:set(not open:peek())
			end },
			Menu.item { label = "New Tab", shortcut = "⌘T", on_click = noop },
			Menu.item { label = "Duplicate tab", on_click = noop },
			Menu.separator(),
			Menu.item { label = "Pin tab", checked = true, on_click = noop },
			Menu.submenu {
				label = "Move to space",
				open = sub,
				Menu.item { label = "Personal", checked = true, on_click = noop },
				Menu.item { label = "Work", checked = false, on_click = noop },
			},
			Menu.item { label = "Close tab", danger = true, on_click = noop },
		}
	elseif which == "popover" then
		body = Popover {
			open = open,
			label = "Camera",
			w = 280,
			p = 16,
			gap = 10,
			anchor = B.button { "Popover", on_click = function()
				open:set(not open:peek())
			end },
			ui.text { "Allow this site to use your camera?", text_size = 15, weight = 600, wrap = true },
			ui.text { "meet.example.com asks for the camera. You can change this later in Privacy.", color = C.text_secondary, text_size = 13, line_height = 19, wrap = true },
			ui.row { w_full = true, justify = "end", gap = 8, B.button { "Block", size = "sm", on_click = noop }, B.button { "Allow", tone = "primary", size = "sm", on_click = noop } },
		}
	elseif which == "dialog" then
		body = Dialog {
			open = open,
			title = "Empty the Bin?",
			w = 400,
			ui.column {
				px = 24,
				pb = 24,
				gap = 16,
				ui.text { "12 closed tabs will be deleted for good. This can't be undone.", wrap = true, color = C.text_secondary, line_height = 21 },
				ui.row { justify = "end", gap = 8, B.button { "Cancel", on_click = function()
					open:set(false)
				end }, B.button { "Empty Bin", tone = "danger", on_click = function()
					open:set(false)
				end } },
			},
		}
	elseif which == "toast" then
		body = ui.column {
			w = 380,
			gap = 14,
			Toast.card({ id = 1, text = "Link copied", kind = "info" }),
			Toast.card({ id = 2, text = "Import finished: 1,284 bookmarks added", kind = "success" }),
			Toast.card({ id = 3, text = "Could not reach the provider", kind = "error" }),
		}
	else
		body = Tip.card("Reload page", "⌘R")
	end
	return ui.column { grow = 1, p = 40, gap = 16, label(string.upper(which)), ui.row { body } }
end

-- The import wizard full-window, as the first run shows it: the Light grid behind, the steps 880 wide.
local function wizard(): any
	return ui.column {
		grow = 1,
		h_full = true,
		relative = true,
		overflow = "hidden",
		bg = C.window,
		LightGrid(),
		ui.scroll { grow = 1, ui.row { justify = "center", pt = 88, pb = 48, ui.column { w = 880, ImportWizard.view() } } },
	}
end

local function stage(e: string): any
	e = base(e)
	if e == "pop:project-menu" then
		return ui.row { grow = 1, justify = "center", p = 24, frame(Panel.content(), 400) }
	end
	if string.sub(e, 1, 5) == "shell" or string.sub(e, 1, 5) == "page:" or string.sub(e, 1, 4) == "pop:" or e == "browser"
		or string.sub(e, 1, 4) == "dnd:"
		or e == "sidebar:resize" or e == "sidebar:collapsing" or string.match(e, "^sidebar:w%d+$")
		or string.sub(e, 1, 8) == "activity" or string.sub(e, 1, 6) == "newtab" or string.sub(e, 1, 7) == "palette" or string.sub(e, 1, 10) == "fullscreen" then
		return Shell.view()
	elseif string.sub(e, 1, 8) == "sidebar:" then
		return ui.row { grow = 1, p = 24, frame(Sidebar.view()) }
	elseif e == "import:welcome" then
		return ImportWizard.welcomeScreen()
	elseif string.sub(e, 1, 8) == "settings" or string.sub(e, 1, 7) == "import:" then
		return ui.row { grow = 1, justify = "center", items = "center", p = 24, ui.column { h = Settings.H, frame(Settings.content(), Settings.W) } }
	elseif e == "sidebar" then
		return ui.row { grow = 1, p = 24, frame(Sidebar.view()) }
	elseif e == "kit" then
		return ui.column { grow = 1, relative = true, overflow = "hidden", LightGrid(), kitPage() }
	elseif string.sub(e, 1, 4) == "kit:" then
		return ui.column { grow = 1, relative = true, overflow = "hidden", LightGrid(), kitOpen(string.sub(e, 5)) }
	elseif string.sub(e, 1, 7) == "wizard:" then
		return wizard()
	end
	return ui.row { grow = 1, justify = "center", p = 24, frame(Panel.content(), tonumber(string.match(e, "^panel:(%d+)$")) or 400) }
end

local function nav(): { any }
	local list = {}
	for _, e in ENTRIES do
	table.insert(list, B.pressable {
		press_scale = 1,
		h = 26,
		px = 10,
		rounded = T.radius.sm,
		text_size = T.type.small.size,
		color = function()
			return if entry:get() == e then C.text else C.text_muted
		end,
		bg = function()
			return if entry:get() == e then C.selected else C.clear
		end,
		hover = { bg = C.raised },
		on_click = function()
			entry:set(e)
		end,
		ui.text { e },
	})
	end
	return list
end

Shell.commands()
return Shell.root(function()
	return { ui.column {
		w = 190,
		shrink = 0,
		pt = 44,
		px = 8,
		gap = 1,
		window_drag = true,
		border_sides = { 0, 1, 0, 0 },
		border_color = C.line_subtle,
		table.unpack(nav()),
	},
	ui.presence(entry, stage, {
		id = "stage",
		grow = 1,
		h_full = true,
		mode = "wait",
		enter = { opacity = { 0, 1 }, duration = M.base },
		exit = { opacity = { 1, 0 }, duration = M.exit },
	}) }
end)
