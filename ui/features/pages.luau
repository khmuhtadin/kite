--!strict
-- Page features (contract.luau "Pages"): the omnibox's site chips (private, zoom, Boosts, ad blocking), the downloads
-- button and its list, a page's JS dialogs as Kite sheets, and the private-tab lock.
--   Pages.commands()   zoom (the whole app; ⌥ the page alone) and the private tab (menu bar + shortcuts)
--   Pages.chips()      the chips at the omnibox's right end: zoom (≠ 100%), Boosts, the shield with its count
--   Pages.downloads()  the downloads button and its popover
--   Pages.overlay()    over the page card: the dialog sheet, a site's permission prompt, the lock and the zoom's percent
--   Pages.private(id)  whether a tab is private (tracked)
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Popover = require("../kit/popover")
local Toggle = require("../kit/toggle")
local Tip = require("../kit/tooltip")
local LightGrid = require("../kit/lightgrid")
local H = require("../host")
local Passwords = require("./passwords")
local Toast = require("../kit/toast")
local clean = require("./cleanurl")

local C, S, M = T.color, T.size, T.motion
local Pages = {}

function Pages.commands()
	ui.command { id = "zoom_in", title = "Zoom In", menu = "View", key = "cmd+=", run = function()
		H.act("zoom_in")
	end }
	ui.command { id = "zoom_out", title = "Zoom Out", menu = "View", key = "cmd+-", run = function()
		H.act("zoom_out")
	end }
	ui.command { id = "zoom_reset", title = "Actual Size", menu = "View", key = "cmd+0", run = function()
		H.act("zoom_reset")
	end }
	ui.command { id = "page_zoom_in", title = "Zoom Page In", menu = "View", key = "cmd+alt+=", run = function()
		H.act("page_zoom_in")
	end }
	ui.command { id = "page_zoom_out", title = "Zoom Page Out", menu = "View", key = "cmd+alt+-", run = function()
		H.act("page_zoom_out")
	end }
	ui.command { id = "page_zoom_reset", title = "Page Actual Size", menu = "View", key = "cmd+alt+0", run = function()
		H.act("page_zoom_reset")
	end }
	ui.command { id = "new_private_tab", title = "New Private Tab", menu = "File", key = "cmd+shift+n", run = function()
		H.act("new_private_tab")
	end }
	-- ⇧⌘C (Rust runs it too while a page has the keyboard): the page's link without its tracking parameters.
	ui.command { id = "copy_clean_link", title = "Copy Clean Link", menu = "Edit", key = "cmd+shift+c", reserved = true,
		run = function()
			local t = H.active()
			if t and string.match(t.url, "^https?://") then
				ui.clipboard.write(clean(t.url))
				Toast.show("Clean link copied", { kind = "success" })
			end
		end }
	-- ⌘+/⌘−/⌘0 zoom the whole app: the window here, the pages in Rust (zoom.rs).
	ui.window.zoomable:set(false)
	ui.effect(function()
		ui.window.zoom:set(H.zoom:get().ui)
	end)
end

local function site(url: string): string
	local host = string.match(url, "^%a+://([^/?#]+)") or ""
	return (string.gsub(string.lower(host), "^www%.", ""))
end

local function activeSite(): string
	local t = H.active()
	return if t then site(t.url) else ""
end

function Pages.private(id: number): boolean
	return table.find(H.private:get().tabs, id) ~= nil
end

local function activePrivate(): boolean
	local t = H.active()
	return t ~= nil and Pages.private(t.id)
end
Pages.activePrivate = activePrivate

function Pages.privateLocked(): boolean
	return H.private:get().locked and activePrivate()
end

local function chip(props: { [string]: any }): any
	props.h = props.h or 24
	props.px = props.px or 6
	props.gap = props.gap or 4
	props.shrink = 0
	props.rounded = props.rounded or T.radius.sm
	props.text_size = props.text_size or T.type.small.size
	props.weight = props.weight or 500
	props.tabular = true
	props.hover = props.hover or { bg = C.raised, color = C.text }
	return B.pressable(props)
end

-- ── Zoom ────────────────────────────────────────────────────────────────────────────────────────────────────────

local function zoomChip(): any
	local function percent(): number
		return H.zoom:get().sites[activeSite()] or 100
	end
	return ui.show(function()
		return percent() ~= 100
	end, function()
		local ref = ui.ref()
		return chip(Tip.add({
			ref = ref,
			bg = C.accent_wash,
			color = C.accent_text,
			label = "Page zoom",
			on_mount = function()
				if not M.reduced then
					anime.animate(ref, { opacity = { 0, 1 }, scale = { 0.9, 1 }, duration = M.base, ease = M.ease.enter })
				end
			end,
			on_click = function()
				H.act("page_zoom_reset")
			end,
			ui.text { function()
				return percent() .. "%"
			end },
		}, "Reset page zoom", "⌥⌘0"))
	end)
end

-- ── Ad blocking ─────────────────────────────────────────────────────────────────────────────────────────────────

local function blockedHere(): number
	local t = H.active()
	if t then
		for _, b in H.adblock:get().blocked do
			if b.tab == t.id then
				return b.count
			end
		end
	end
	return 0
end

local function blockingOff(): boolean
	return table.find(H.adblock:get().off, activeSite()) ~= nil
end

local function thousands(n: number): string
	local s = tostring(math.floor(n))
	local out = string.reverse((string.gsub(string.reverse(s), "(%d%d%d)", "%1,")))
	return (string.gsub(out, "^,", ""))
end

local shieldOpen = ui.state("shield_open", false)
local boostOpen = ui.state("boost_open", false)
Pages.shieldOpen, Pages.boostOpen = shieldOpen, boostOpen

function Pages.closeAddressMenus()
	shieldOpen:set(false)
	boostOpen:set(false)
	Passwords.sheetOpen:set(false)
end
local function shield(): any
	return Popover {
		items = "stretch",
		open = shieldOpen,
		label = "Ad blocking",
		w = 320,
		p = 16,
		gap = 14,
		placement = { side = "right", align = "start", offset = 16 },
		anchor = chip {
			label = "Ad blocking",
			color = function()
				return if blockingOff() then C.text_faint elseif blockedHere() > 0 then C.text_secondary else C.text_muted
			end,
			on_click = function()
				shieldOpen:set(not shieldOpen:peek())
			end,
			ui.div {
				relative = true,
				Icons.icon("shield", 14),
				-- Struck through while blocking is off here.
				ui.show(blockingOff, function()
					return ui.div { absolute = true, left = -1, top = 6, w = 16, h = 1.5, rounded = 1, bg = "currentColor" :: any, rotate = -45 }
				end),
			},
			ui.show(function()
				return not blockingOff() and blockedHere() > 0
			end, function()
				return ui.text { function()
					local n = blockedHere()
					return if n > 99 then "99+" else tostring(n)
				end }
			end),
		},
		build = function()
			return ui.column {
				gap = 14,
				ui.row {
					gap = 12,
					items = "center",
					ui.div {
						w = 40,
						h = 40,
						shrink = 0,
						rounded = T.radius.md,
						items = "center",
						justify = "center",
						bg = C.selected,
						color = function()
							return if blockingOff() then C.text_muted else C.accent_text
						end,
						Icons.icon("shield", 16),
					},
					ui.column {
						grow = 1,
						min_w = 0,
						gap = 2,
						ui.text {
							function()
								return if blockingOff() then "Off for this site" else thousands(blockedHere()) .. " blocked"
							end,
							font = T.font.display,
							text_size = T.type.title.size,
							weight = T.type.title.weight,
						},
						ui.text {
							function()
								return if blockingOff() then "Ads and trackers load here." else "Ads and trackers on this page"
							end,
							color = C.text_muted,
							text_size = T.type.note.size,
						},
					},
				},
				ui.div { h = 1, bg = C.line },
				ui.row {
					gap = 10,
					items = "center",
					ui.column {
						grow = 1,
						min_w = 0,
						gap = 2,
						ui.text { "Block on this site", weight = T.type.label.weight },
						ui.text { activeSite, truncate = true, color = C.text_muted, text_size = T.type.small.size },
					},
					Toggle {
						label = "Block ads on this site",
						on = function()
							return not blockingOff()
						end,
						on_change = function()
							H.act("toggle_adblock")
						end,
					},
				},
				ui.row {
					items = "center",
					ui.text {
						function()
							return thousands(H.adblock:get().rules) .. " rules"
						end,
						grow = 1,
						color = C.text_muted,
						text_size = T.type.small.size,
					},
					B.button { "Boost this site", size = "sm", icon = "bolt", on_click = function()
						shieldOpen:set(false)
						ui.after(M.overlay_exit + 20, function()
							boostOpen:set(true)
						end)
					end },
				},
			}
		end,
	}
end

-- ── Boosts ──────────────────────────────────────────────────────────────────────────────────────────────────────

local function boostFor(host: string): any
	for _, b in H.boosts:get() do
		if b.host == host then
			return b
		end
	end
	return nil
end

local function codeField(label: string, value: any, placeholder: string): any
	return ui.column {
		gap = 6,
		ui.text { string.upper(label), color = C.text_muted, text_size = T.type.caps.size, weight = T.type.caps.weight,
			letter_spacing = 0.08 * T.type.caps.size },
		ui.textarea {
			label = label,
			value = value,
			placeholder = placeholder,
			placeholder_color = C.text_muted,
			h = 72,
			p = 12,
			rounded = T.radius.md,
			bg = C.inset,
			border = 1,
			border_color = C.line,
			color = C.text,
			caret_color = C.accent,
			font = T.font.mono,
			text_size = T.type.small.size,
			focus = { border_color = C.accent },
		},
	}
end

local function boosts(): any
	return Popover {
		items = "stretch",
		open = boostOpen,
		label = "Boost",
		w = 360,
		p = 16,
		gap = 14,
		placement = { side = "right", align = "start", offset = 16 },
		anchor = chip(Tip.add({
			color = function()
				local b = boostFor(activeSite())
				return if b and b.enabled then C.accent_text else C.text_faint
			end,
			on_click = function()
				boostOpen:set(not boostOpen:peek())
			end,
			Icons.icon("bolt", 14),
		}, "Boost this site")),
		build = function()
			local host = activeSite()
			local b = boostFor(host)
			local css = ui.state("boost_css", "")
			local js = ui.state("boost_js", "")
			css:set(if b then b.css else "")
			js:set(if b then b.js else "")
			local others = ui.computed(function()
				local list = {}
				for _, o in H.boosts:get() do
					if o.host ~= host then
						table.insert(list, o)
					end
				end
				return list
			end)
			return ui.column {
				gap = 14,
				ui.row {
					gap = 10,
					items = "center",
					ui.div { color = C.accent_text, Icons.icon("bolt", 16) },
					ui.text { "Boost", grow = 1, font = T.font.display, text_size = 19, weight = 700 },
					ui.show(function()
						return boostFor(host) ~= nil
					end, function()
						return ui.text { "Boost on", color = C.text_muted, text_size = T.type.note.size }
					end),
					ui.show(function()
						return boostFor(host) ~= nil
					end, function()
						return Toggle {
							label = "Boost on",
							on = function()
								local cur = boostFor(host)
								return cur ~= nil and cur.enabled
							end,
							on_change = function()
								H.act("toggle_boost", host)
							end,
						}
					end),
				},
				ui.text { "Custom CSS and JavaScript that run on " .. host .. ".", wrap = true, color = C.text_muted, text_size = T.type.note.size,
					line_height = 18 },
				codeField("CSS", css, "body { font-size: 17px }"),
				codeField("JavaScript", js, "document.querySelector('.banner')?.remove()"),
				ui.row {
					gap = 8,
					ui.show(function()
						return boostFor(host) ~= nil
					end, function()
						return B.button { "Remove", tone = "danger", size = "sm", on_click = function()
							H.act("remove_boost", host)
							boostOpen:set(false)
						end }
					end),
					ui.div { grow = 1 },
					B.button { "Save", tone = "primary", size = "sm", on_click = function()
						H.act("save_boost", { host = host, css = css:peek(), js = js:peek() })
						boostOpen:set(false)
					end },
				},
				ui.show(function()
					return #others:get() > 0
				end, function()
					return ui.column {
						gap = 2,
						ui.div { h = 1, mb = 8, bg = C.line },
						ui.text { "OTHER SITES", color = C.text_muted, text_size = T.type.caps.size, weight = T.type.caps.weight,
							letter_spacing = 0.08 * T.type.caps.size, pb = 4 },
						ui.each(others, function(o: any)
							return ui.row {
								h = 34,
								gap = 8,
								items = "center",
								ui.text { o.host, grow = 1, truncate = true, font = T.font.mono, text_size = T.type.mono.size,
									color = if o.enabled then C.text else C.text_muted },
								Toggle { label = "Boost " .. o.host, on = function()
									local cur = boostFor(o.host)
									return cur ~= nil and cur.enabled
								end, on_change = function()
									H.act("toggle_boost", o.host)
								end },
								B.icon { icon = "trash", tooltip = "Remove", size = 14, on_click = function()
									H.act("remove_boost", o.host)
								end },
							}
						end, { key = function(o: any)
							return o.host
						end }),
					}
				end),
			}
		end,
	}
end

-- ── The omnibox's chips ─────────────────────────────────────────────────────────────────────────────────────────

function Pages.chips(): any
	return ui.row {
		gap = 0,
		items = "center",
		shrink = 0,
		zoomChip(),
		ui.show(function()
			local t = H.active()
			return t ~= nil and string.match(t.url, "^https?://") ~= nil
		end, function()
			return ui.row {
				gap = 0,
				items = "center",
				Passwords.chip(),
				-- The bolt shows once the site has a boost; the shield's card offers one otherwise.
				ui.show(function()
					return boostFor(activeSite()) ~= nil or boostOpen:get()
				end, boosts),
				shield(),
			}
		end),
	}
end

-- The private chip, at the omnibox's left end in place of the search glass.
function Pages.privateChip(): any
	return ui.row {
		h = 23,
		px = 8,
		gap = 6,
		shrink = 0,
		items = "center",
		rounded = T.radius.sm,
		bg = C.field,
		border = 1,
		border_color = C.line_strong,
		color = C.text,
		text_size = T.type.small.size,
		weight = 600,
		Icons.icon("lock", 11),
		ui.text { "Private" },
	}
end

-- ── Downloads ───────────────────────────────────────────────────────────────────────────────────────────────────

local function mb(bytes: number): string
	if bytes >= 1e9 then
		return string.format("%.1f GB", bytes / 1e9)
	end
	if bytes < 1e6 then
		return string.format("%d KB", math.ceil(bytes / 1e3))
	end
	return string.format("%.1f MB", bytes / 1e6)
end

local function download(id: number): any
	for _, d in H.downloads:get() do
		if d.id == id then
			return d
		end
	end
	return nil
end

-- A download's row: its file tile, name and size, and what can be done with it. A running one is lit, with its
-- progress along the foot.
local function downloadRow(d0: any): any
	local id = d0.id
	local function d(): any
		return download(id) or d0
	end
	local done = ui.computed(function()
		return d().state == "done"
	end)
	local going = ui.computed(function()
		return d().state == "progress"
	end)
	return B.pressable {
		press_scale = 1,
		p = 10,
		rounded = T.radius.sm,
		bg = function()
			return if going:get() then C.selected else C.clear
		end,
		hover = { bg = C.raised },
		label = d0.name,
		on_click = function()
			if done:peek() then
				H.act("open_download", id)
			end
		end,
		ui.column {
			grow = 1,
			min_w = 0,
			gap = 8,
			ui.row {
				h = function()
					return if going:get() then 32 else 28
				end,
				gap = 10,
				items = "center",
				ui.div {
					w = 28,
					h = 28,
					shrink = 0,
					items = "center",
					justify = "center",
					rounded = T.radius.sm,
					bg = C.field,
					color = C.text_secondary,
					ui.switch(function()
						local s = d().state
						return if s == "progress" or s == "done" then "file" else "warning"
					end, {
						file = function()
							return Icons.icon("file", 14)
						end,
					}, function()
						return Icons.icon("warning", 14)
					end),
				},
				ui.column {
					grow = 1,
					min_w = 0,
					gap = 2,
					ui.text { d0.name, truncate = true, weight = T.type.label.weight },
					ui.text {
						function()
							local x = d()
							if x.state == "progress" then
								return mb(x.received) .. (if x.total > 0 then " of " .. mb(x.total) else "")
							elseif x.state == "done" then
								return mb(x.total > 0 and x.total or x.received) .. " · Done"
							end
							return if x.state == "canceled" then "Canceled" else "Failed"
						end,
						truncate = true,
						tabular = true,
						color = C.text_muted,
						text_size = T.type.small.size,
					},
				},
				ui.switch(function()
					return d().state
				end, {
					progress = function()
						return B.icon { icon = "close", tooltip = "Cancel", size = 14, on_click = function()
							H.act("cancel_download", id)
						end }
					end,
					done = function()
						return B.icon { icon = "reveal", tooltip = "Show in Finder", size = 14, on_click = function()
							H.act("reveal_download", id)
						end }
					end,
				}, function()
					return ui.div {}
				end),
			},
			ui.show(going, function()
				return ui.div {
					h = 4,
					rounded = T.radius.pill,
					overflow = "hidden",
					bg = C.field,
					ui.div {
						h = 4,
						rounded = T.radius.pill,
						bg = C.accent,
						w = function()
							local x = d()
							return string.format("%.1f%%", (if x.total > 0 then x.received / x.total else 0.1) * 100)
						end,
					},
				}
			end),
		},
	}
end

local downloadsOpen = ui.state("downloads_open", false)
Pages.downloadsOpen = downloadsOpen
-- The downloads button and its popover; `anchor` in the button's place (the sidebar foot's ⋯ when it's narrow).
function Pages.downloads(anchor: any?): any
	return Popover {
		items = "stretch",
		open = downloadsOpen,
		label = "Downloads",
		w = 320,
		p = 16,
		gap = 0,
		placement = { side = "top", align = "start", offset = 6 },
		anchor = anchor or B.pressable(Tip.add({
			w = S.icon_button,
			h = S.icon_button,
			justify = "center",
			rounded = T.radius.sm,
			color = C.text_secondary,
			hover = { bg = C.raised },
			on_click = function()
				downloadsOpen:set(not downloadsOpen:peek())
			end,
			Icons.icon("download", 18),
		}, "Downloads")),
		build = function()
			return ui.column {
				gap = 8,
				ui.row {
					h = 28,
					items = "center",
					ui.text { "Downloads", grow = 1, text_size = T.type.title.size + 2, weight = T.type.title.weight },
					ui.show(function()
						for _, d in H.downloads:get() do
							if d.state ~= "progress" then
								return true
							end
						end
						return false
					end, function()
						return B.button { "Clear", tone = "ghost", size = "sm", color = C.text_muted, text_size = T.type.note.size, on_click = function()
							H.act("clear_downloads")
						end }
					end),
				},
				ui.show(function()
					return #H.downloads:get() == 0
				end, function()
					return ui.column {
						py = 24,
						items = "center",
						gap = 6,
						color = C.text_faint,
						Icons.icon("download", 20),
						ui.text { "No downloads yet", color = C.text_muted, text_size = T.type.small.size },
					}
				end, function()
					return ui.column { ui.each(ui.computed(function()
						local list = {}
						for i, d in H.downloads:get() do
							if i <= 8 then
								table.insert(list, d)
							end
						end
						return list
					end), downloadRow, { key = function(d: any)
						return d.id
					end, gap = 8 }) }
				end),
			}
		end,
	}
end

-- ── Over the page ───────────────────────────────────────────────────────────────────────────────────────────────

local function activeDialog(): any
	local t = H.active()
	if not t or Pages.privateLocked() then
		return nil
	end
	for _, d in H.dialogs:get() do
		if d.tab == t.id then
			return d
		end
	end
	return nil
end

-- A page's alert, confirm, prompt or leave-page question, as a sheet dropping from the card's top edge over the
-- dimmed (frozen) page. Enter answers yes, Escape no.
local function sheet(): any
	return ui.show(function()
		return activeDialog() ~= nil
	end, function()
		local d = activeDialog()
		local text = ui.state("page_dialog_text", d.default)
		text:set(d.default)
		local password = ui.state("page_dialog_password", "")
		password:set("")
		local leave = d.kind == "beforeunload"
		local auth = d.kind == "auth"
		local function answer(accept: boolean)
			H.act("respond_dialog", {
				tab = d.tab,
				accept = accept,
				text = if d.kind == "prompt" or auth then text:peek() else nil,
				password = if auth then password:peek() else nil,
			})
		end
		local function field(label: string, value: any, secure: boolean, first: boolean): any
			local input = ui.input {
				label = label,
				value = value,
				secure = secure,
				h = S.field,
				px = 12,
				rounded = T.radius.md,
				bg = C.inset,
				border = 1,
				border_color = C.line,
				color = C.text,
				caret_color = C.accent,
				focus = { border_color = C.accent },
				autofocus = first,
				on_key = function(e)
					if e.key == "Enter" then
						answer(true)
						return true
					end
					return false
				end,
			}
			-- The sign-in's fields are named above them, not by a placeholder: zgx masks a password's placeholder too.
			if d.kind == "prompt" then
				return input
			end
			return ui.column {
				gap = 7,
				ui.text { label, color = C.text_secondary, text_size = T.type.label.size, weight = T.type.label.weight },
				input,
			}
		end
		local card = ui.ref()
		local scrim = ui.ref()
		return ui.column {
			ref = scrim,
			absolute = true,
			left = 0,
			right = 0,
			top = 0,
			bottom = 0,
			items = "center",
			bg = C.scrim,
			pointer_events = true,
			on_mount = function()
				if not M.reduced then
					anime.animate(scrim, { opacity = { 0, 1 }, duration = M.medium, ease = M.ease.out })
					anime.animate(card, { y = { -24, 0 }, opacity = { 0, 1 }, duration = M.medium + 60, ease = M.ease.enter })
				end
			end,
			ui.column {
				ref = card,
				role = "dialog",
				label = if leave then "Leave this page?" else site(d.url) .. " says",
				w = 420,
				max_w = "90%",
				mt = 14,
				pt = 18,
				pb = 14,
				px = 20,
				gap = 14,
				bg = C.elevated,
				rounded = T.radius.xl,
				border = 1,
				border_color = C.line,
				shadow = T.shadow.overlay,
				-- The sheet's top corners tuck under the card's edge, as it hangs from it.
				on_key = function(e)
					if e.key == "Enter" then
						answer(true)
						return true
					elseif e.key == "Escape" then
						answer(false)
						return true
					end
					return false
				end,
				ui.row {
					gap = 8,
					items = "center",
					color = C.text_muted,
					text_size = T.type.small.size,
					Icons.icon("globe", 13),
					ui.text { site(d.url), font = T.font.mono, truncate = true },
				},
				ui.text {
					if leave then "Leave this page?" elseif auth then "Sign in" elseif d.kind == "prompt" then "This page asks" else "This page says",
					font = T.font.display,
					text_size = T.type.heading.size,
					weight = 500,
				},
				ui.text {
					if leave and d.message == "" then "Changes you made may not be saved." else d.message,
					wrap = true,
					color = C.text_secondary,
					line_height = 21,
				},
				if d.kind == "prompt" then field("Answer", text, false, true) else nil,
				if auth then field("User name", text, false, true) else nil,
				if auth then field("Password", password, true, false) else nil,
				ui.row {
					gap = 8,
					pt = 4,
					justify = "end",
					if d.kind == "alert" then nil else B.button { if leave then "Stay" else "Cancel", on_click = function()
						answer(false)
					end },
					B.button {
						if leave then "Leave" elseif auth then "Sign In" else "OK",
						tone = if leave then "danger" else "primary",
						autofocus = d.kind ~= "prompt" and not auth,
						on_click = function()
							answer(true)
						end,
					},
				},
			},
		}
	end)
end

-- What each permission lets the site do, as the prompt says it, and its icon.
local PERMISSION = {
	camera = { "Use your camera", "eye" },
	microphone = { "Use your microphone", "mic" },
	screen = { "See your screen", "columns" },
	location = { "Know your location", "compass" },
	notifications = { "Show notifications", "bolt" },
	clipboard = { "See what you copy", "copy" },
}

local function activePermission(): any
	local t = H.active()
	if not t or Pages.privateLocked() then
		return nil
	end
	for _, q in H.permission_prompt:get() do
		if q.tab == t.id then
			return q
		end
	end
	return nil
end

-- A site asks for the camera, microphone, location, ...: a card at the page's top left, under the omnibox, as
-- browsers place it. Allow and Block are kept for the site (Settings shows them in its site info); Escape blocks
-- this time only.
local function permission(): any
	return ui.show(function()
		return activePermission() ~= nil
	end, function()
		local q = activePermission()
		local card = ui.ref()
		local function answer(allow: boolean, remember: boolean)
			H.act("answer_permission", { id = q.id, allow = allow, remember = remember })
		end
		local lines = {}
		for _, kind in q.kinds do
			local p = PERMISSION[kind] or { kind, "info" }
			table.insert(lines, ui.row {
				gap = 10,
				items = "center",
				ui.div { color = C.text_muted, Icons.icon(p[2], 12) },
				ui.text { p[1], color = C.text },
			})
		end
		return ui.column {
			ref = card,
			absolute = true,
			top = 18,
			left = 20,
			w = 430,
			max_w = "90%",
			p = 20,
			gap = 12,
			bg = C.elevated,
			rounded = T.radius.xl,
			border = 1,
			border_color = C.line,
			-- It asks the user something: the view's one glow.
			shadow = T.shadow.glow,
			pointer_events = true,
			role = "dialog",
			label = (function()
				local words = {}
				for _, kind in q.kinds do
					table.insert(words, string.lower((PERMISSION[kind] or { kind })[1]))
				end
				return q.site .. " wants to " .. table.concat(words, ", ")
			end)(),
			on_mount = function()
				if not M.reduced then
					anime.animate(card, { y = { -10, 0 }, opacity = { 0, 1 }, duration = M.medium, ease = M.ease.enter })
				end
			end,
			on_key = function(e)
				if e.key == "Escape" then
					answer(false, false)
					return true
				end
				return false
			end,
			ui.text { q.site .. " wants to", font = T.font.display, text_size = T.type.title.size, weight = T.type.title.weight,
				wrap = true, line_height = 20 },
			ui.column { gap = 12, table.unpack(lines) },
			ui.row {
				gap = 8,
				items = "center",
				B.button { "Allow this time", tone = "ghost", size = "sm", px = 10, color = C.text_muted,
					weight = T.type.body.weight, on_click = function()
					answer(true, false)
				end },
				ui.div { grow = 1 },
				B.button { "Block", size = "sm", on_click = function()
					answer(false, true)
				end },
				-- No autofocus: a key the user meant for the page must never allow the camera.
				B.button { "Allow", tone = "primary", size = "sm", on_click = function()
					answer(true, true)
				end },
			},
		}
	end)
end

-- Match the native split's shares, leaving public neighbours and divider gaps interactive.
-- A small pane is itself the unlock button; even a narrow pane has a named keyboard target.
local function splitLocks(): any
	return ui.switch(function()
		local split = H.split:get()
		return if split.shown then table.concat(split.tabs, ",") else ""
	end, {}, function()
		local split = H.split:peek()
		local row: { [any]: any } = {
			absolute = true, left = 0, right = 0, top = 0, bottom = 0,
			gap = split.gap, pointer_events = false,
		}
		for i, id in split.tabs do
			table.insert(row, ui.column {
				grow = function()
					return H.split:get().ratios[i] or 1
				end,
				basis = 0, min_w = 0, h_full = true, pointer_events = false,
				ui.show(function()
					return Pages.private(id)
				end, function()
					return B.pressable {
						role = "button", label = "Unlock private pane " .. i,
						focusable = true, pointer_events = true, press_scale = 1,
						grow = 1, w_full = true, overflow = "hidden", rounded = T.radius.card,
						bg = C.window, color = C.text, hover = { bg = C.elevated },
						direction = "column", justify = "center", gap = 10,
						on_click = function()
							H.act("unlock_private")
						end,
						Icons.icon("lock", 18),
						ui.text { "Unlock", text_size = T.type.label.size, max_w = "100%", truncate = true },
					}
				end),
			})
		end
		return ui.row(row)
	end)
end

local function singleLock(): any
	return ui.show(Pages.privateLocked, function()
		local ref = ui.ref()
		return ui.column {
			ref = ref,
			absolute = true,
			left = 0,
			right = 0,
			top = 0,
			bottom = 0,
			items = "center",
			justify = "center",
			gap = 16,
			overflow = "hidden",
			bg = C.window,
			pointer_events = true,
			on_mount = function()
				if not M.reduced then
					anime.animate(ref, { opacity = { 0, 1 }, duration = M.medium, ease = M.ease.out })
				end
			end,
			LightGrid(),
			ui.div {
				w = 56,
				h = 56,
				rounded = 28,
				items = "center",
				justify = "center",
				bg = C.elevated,
				border = 1.5,
				border_color = C.line,
				color = C.text,
				Icons.icon("lock", 18),
			},
			ui.text { "Private tabs are locked", font = T.font.display, text_size = T.type.display.size, weight = T.type.display.weight,
				letter_spacing = -0.02 * T.type.display.size },
			ui.text {
				"Kite was in the background for a while. Unlock to see these pages again.",
				color = C.text_muted,
				text_size = T.type.chat.size,
				line_height = 22,
				max_w = 420,
				wrap = true,
				align = "center",
			},
			B.pressable {
				h = 41,
				px = 22,
				gap = 10,
				justify = "center",
				rounded = T.radius.pill,
				bg = C.accent,
				color = C.on_accent,
				hover = { bg = C.accent_hover },
				shadow = T.shadow.button,
				weight = T.type.label.weight,
				role = "button",
				label = "Unlock with Touch ID",
				focusable = true,
				on_click = function()
					H.act("unlock_private")
				end,
				Icons.icon("fingerprint", 14),
				ui.text { "Unlock with Touch ID" },
			},
		}
	end)
end

-- Rust hides each private CEF view immediately. Keep the unlock controls inside
-- its pane, never over a public page, the switcher, a peek or Activity.
local function lock(): any
	return ui.show(function()
		return H.private:get().locked and H.switcher:get() == nil and H.peek:get() == nil and not H.activity_open:get()
	end, function()
		return ui.show(function()
			return H.split:get().shown
		end, splitLocks, singleLock)
	end)
end

-- The app's zoom as it changes: "110%" in the middle, fading after a moment.
local function zoomToast(): any
	local text = ui.state("zoom_toast", "")
	-- Shown apart from the text, so the percent stays while the card fades out.
	local on = ui.state("zoom_toast_on", false)
	local last = H.zoom:peek().ui
	local shown = 0
	ui.effect(function()
		local z = H.zoom:get().ui
		if z == last then
			return
		end
		last = z
		shown += 1
		local mine = shown
		text:set(math.round(z * 100) .. "%")
		on:set(true)
		ui.after(900, function()
			if mine == shown then
				on:set(false)
			end
		end)
	end)
	return ui.div {
		absolute = true,
		left = 0,
		right = 0,
		top = 0,
		bottom = 0,
		items = "center",
		justify = "center",
		ui.presence(function()
			return if on:get() then "on" else nil
		end, function()
			return ui.row {
				h = 56,
				min_w = 120,
				px = 24,
				items = "center",
				justify = "center",
				rounded = T.radius.lg,
				bg = C.elevated,
				border = 1,
				border_color = C.line,
				shadow = T.shadow.raised,
				role = "status",
				ui.text { text, font = T.font.display, text_size = T.type.heading.size, weight = T.type.heading.weight, tabular = true,
					color = C.text },
			}
		end, {
			enter = { opacity = { 0, 1 }, scale = { 0.96, 1 }, duration = M.fast, ease = M.ease.enter },
			exit = { opacity = { 1, 0 }, duration = M.medium, ease = M.ease.exit },
		}),
	}
end

-- Everything Kite draws over the page itself, in the page card.
function Pages.overlay(): any
	return ui.div {
		absolute = true,
		left = 0,
		right = 0,
		top = 0,
		bottom = 0,
		pointer_events = false,
		lock(),
		Passwords.offer(),
		permission(),
		sheet(),
		zoomToast(),
	}
end

return Pages
