--!strict
-- Saved logins (contract.luau "Passwords"): the omnibox's key chip and its sheet of the page's logins, the offer to
-- save a login just sent, and Settings › Passwords. No password is ever here except the one the user revealed, for
-- 30 s (`kite.password_revealed`); a new password typed in Settings goes straight to Rust.
--   Passwords.chip()      at the omnibox's right end while the page has a login form and saved logins
--   Passwords.offer()     over the page card: "Save login for <site>?"
--   Passwords.page()      Settings › Passwords
--   Passwords.manage      set by settings.luau: open Settings on Passwords
local T = require("../kit/tokens")
local B = require("../kit/button")
local Icons = require("../kit/icons")
local Popover = require("../kit/popover")
local Menu = require("../kit/menu")
local Field = require("../kit/field")
local Toast = require("../kit/toast")
local H = require("../host")
local K = require("./settings_kit")

local C, S, M = T.color, T.size, T.motion
local P = {}

P.sheetOpen = ui.state("autofill_open", false)
P.manage = function() end

-- "https://github.com" -> "github.com"; "https://*.atlassian.net" -> "*.atlassian.net".
local function site(origin: string): string
	return (string.gsub(origin, "^%a+://", ""))
end

-- The active tab's saved logins (tracked), or nil.
local function here(): any
	local t = H.active()
	if not t then
		return nil
	end
	for _, a in H.autofill:get() do
		if a.tab == t.id then
			return a
		end
	end
	return nil
end

-- A round letter for a login: the first letter of its username.
local function initial(name: string, size: number): any
	return ui.div {
		w = size,
		h = size,
		shrink = 0,
		rounded = T.radius.pill,
		items = "center",
		justify = "center",
		bg = C.accent_wash,
		color = C.accent_text,
		ui.text { string.upper(string.sub(name, 1, 1)), weight = 600, text_size = T.type.small.size },
	}
end

-- ── The omnibox chip and its sheet ──────────────────────────────────────────────────────────────────────────────

function P.chip(): any
	return ui.show(function()
		return here() ~= nil
	end, function()
		local ref = ui.ref()
		return Popover {
			items = "stretch",
			open = P.sheetOpen,
			label = "Saved logins",
			w = 332,
			p = 8,
			gap = 2,
			-- The chip sits in the narrow sidebar: the sheet opens toward the page.
			placement = { side = "bottom", align = "start", offset = 8 },
			anchor = B.pressable {
				ref = ref,
				h = 24,
				px = 6,
				shrink = 0,
				rounded = T.radius.sm,
				color = C.accent_text,
				hover = { bg = C.raised },
				label = "Saved logins",
				role = "button",
				focusable = true,
				on_mount = function()
					if not M.reduced then
						anime.animate(ref, { opacity = { 0, 1 }, scale = { 0.9, 1 }, duration = M.base, ease = M.ease.enter })
					end
				end,
				on_click = function()
					P.sheetOpen:set(not P.sheetOpen:peek())
				end,
				Icons.icon("key", 14),
			},
			build = function()
				local a = here()
				local rows: { any } = {
					ui.text {
						"SAVED LOGINS FOR " .. string.upper(if a then site(a.origin) else ""),
						truncate = true,
						px = 2,
						pt = 4,
						pb = 4,
						color = C.text_muted,
						text_size = T.type.caps.size,
						weight = T.type.caps.weight,
						letter_spacing = 0.08 * T.type.caps.size,
					},
				}
				for _, l in (if a then a.logins else {}) do
					-- The row under the pointer is the current one: its mark lit, its name bold.
					local hot = ui.state("autofill_hot_" .. l.id, false)
					table.insert(rows, B.pressable {
						press_scale = 1,
						h = S.menu_row,
						px = 10,
						gap = 10,
						rounded = T.radius.md,
						focusable = true,
						role = "button",
						label = "Fill " .. l.username,
						bg = function()
							return if hot:get() then C.selected else C.clear
						end,
						shadow = function()
							return if hot:get() then T.shadow.row else false
						end,
						focus = { bg = C.selected },
						on_hover = function(inside: boolean)
							hot:set(inside)
						end,
						on_click = function()
							P.sheetOpen:set(false)
							H.act("autofill_fill", { tab = a.tab, id = l.id })
						end,
						ui.div { w = 8, h = 8, shrink = 0, bg = function()
							return if hot:get() then C.accent else C.idle
						end },
						ui.text { l.username, grow = 1, truncate = true, weight = function()
							return if hot:get() then T.type.label.weight else T.type.body.weight
						end },
						ui.text { "Fill", shrink = 0, color = C.text_muted, text_size = T.type.small.size },
					})
				end
				table.insert(rows, Menu.separator())
				table.insert(rows, ui.row {
					px = 10,
					pb = 4,
					items = "center",
					gap = 8,
					ui.text {
						function()
							return if H.passwords:get().touch_id then "Touch ID asks before filling" else "Fills without Touch ID"
						end,
						grow = 1,
						color = C.text_muted,
						text_size = T.type.small.size,
					},
					B.button { "Manage", tone = "ghost", size = "sm", on_click = function()
						P.sheetOpen:set(false)
						P.manage()
					end },
				})
				return ui.column { gap = 2, table.unpack(rows) }
			end,
		}
	end)
end

-- ── The save offer ──────────────────────────────────────────────────────────────────────────────────────────────

-- A card at the page's top right after a login was sent: Save / Never for this site / Not now. Escape is "Not now".
function P.offer(): any
	return ui.show(function()
		local o = H.save_login:get()
		local t = H.active()
		return o ~= nil and t ~= nil and o.tab == t.id
	end, function()
		local o = H.save_login:peek()
		local card = ui.ref()
		local function answer(choice: string)
			H.act("save_login_answer", choice)
		end
		return ui.column {
			ref = card,
			absolute = true,
			top = 18,
			right = 12,
			w = 420,
			max_w = "90%",
			p = 20,
			gap = 14,
			bg = C.elevated,
			rounded = T.radius.xl,
			border = 1,
			border_color = C.line,
			-- It asks the user something: the view's one glow.
			shadow = T.shadow.glow,
			pointer_events = true,
			role = "dialog",
			label = if o.update then "Update password?" else "Save login?",
			on_mount = function()
				if not M.reduced then
					anime.animate(card, { y = { -10, 0 }, opacity = { 0, 1 }, duration = M.medium, ease = M.ease.enter })
				end
			end,
			on_key = function(e)
				if e.key == "Escape" then
					answer("later")
					return true
				end
				return false
			end,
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
					color = C.accent_text,
					Icons.icon("key", 16),
				},
				ui.column {
					grow = 1,
					min_w = 0,
					gap = 2,
					ui.text {
						if o.update then "Update password?" else "Save login for " .. site(o.origin) .. "?",
						text_size = T.type.chat.size,
						weight = 700,
						wrap = true,
						line_height = 18,
					},
					ui.text {
						if o.update then "For " .. o.username .. " on " .. site(o.origin)
							elseif o.username == "" then "No username, just the password"
							else o.username,
						color = C.text_muted,
						text_size = T.type.note.size,
						truncate = true,
					},
				},
			},
			ui.row {
				gap = 8,
				items = "center",
				if o.update then nil else B.button { "Never for this site", tone = "ghost", size = "sm", px = 10, color = C.text_muted, on_click = function()
					answer("never")
				end },
				ui.div { grow = 1 },
				B.button { "Not now", size = "sm", on_click = function()
					answer("later")
				end },
				B.button { if o.update then "Update" else "Save", tone = "primary", size = "sm", on_click = function()
					answer("save")
				end },
			},
		}
	end)
end

-- ── Settings › Passwords ────────────────────────────────────────────────────────────────────────────────────────

local query = ui.state("passwords_query", "")
-- The login being edited: its id, -1 for a new one, 0 for none.
local editing = ui.state("passwords_editing", 0)
local deleting = ui.state("passwords_deleting", 0)
local exporting = ui.state("passwords_exporting", false)
local importOpen = ui.state("passwords_import_open", false)
local form = {
	origin = ui.state("password_form_origin", ""),
	username = ui.state("password_form_username", ""),
	password = ui.state("password_form_password", ""),
	note = ui.state("password_form_note", ""),
}

local shown = ui.computed(function(): { any }
	local q = string.lower(query:get())
	local out = {}
	for _, e in H.passwords:get().entries do
		local text = string.lower(e.origin .. " " .. e.username .. " " .. e.note)
		if q == "" or string.find(text, q, 1, true) then
			table.insert(out, e)
		end
	end
	return out
end)

local function edit(e: any?)
	form.origin:set(if e then site(e.origin) else "")
	form.username:set(if e then e.username else "")
	form.password:set("")
	form.note:set(if e then e.note else "")
	deleting:set(0)
	editing:set(if e then e.id else -1)
end

local function editor(id: number): any
	local function save()
		local pw = form.password:peek()
		if id == -1 and pw == "" then
			Toast.show("A new login needs its password", { kind = "error" })
			return
		end
		H.act("password_save", {
			id = if id == -1 then nil else id,
			origin = form.origin:peek(),
			username = form.username:peek(),
			password = if pw == "" then nil else pw,
			note = form.note:peek(),
		})
		form.password:set("")
		editing:set(0)
	end
	return ui.column {
		px = 16,
		pt = if id == -1 then 16 else 4,
		pb = 16,
		gap = 12,
		ui.row {
			gap = 10,
			Field { label = "Site", value = form.origin, placeholder = "github.com or *.example.com", mono = true, grow = 1 },
			Field { label = "Username", value = form.username, placeholder = "you@example.com", grow = 1 },
		},
		ui.row {
			gap = 10,
			Field {
				label = if id == -1 then "Password" else "New password",
				value = form.password,
				placeholder = if id == -1 then "" else "Leave empty to keep it",
				secure = true,
				grow = 1,
				on_enter = save,
			},
			Field { label = "Note", value = form.note, placeholder = "Optional", grow = 1, on_enter = save },
		},
		ui.text {
			"A site fills on that exact address; start it with *. to fill on its subdomains too.",
			color = C.text_muted,
			text_size = T.type.small.size,
			wrap = true,
		},
		ui.row {
			gap = 8,
			justify = "end",
			B.button { "Cancel", size = "sm", on_click = function()
				form.password:set("")
				editing:set(0)
			end },
			B.button { if id == -1 then "Add login" else "Save", tone = "primary", size = "sm", on_click = save },
		},
	}
end

local function revealed(id: number): boolean
	local r = H.password_revealed:get()
	return r ~= nil and r.id == id
end

local function loginRow(e: any): any
	local note = e.username .. "  ·  " .. (if e.last_used > 0 then "used " .. K.ago(e.last_used) else "never used")
	if e.note ~= "" then
		note ..= "  ·  " .. e.note
	end
	return ui.column {
		K.row {
			lead = initial((string.gsub((string.gsub(site(e.origin), "^%*%.", "")), "^www%.", "")), 34),
			title = site(e.origin),
			note = note,
			control = ui.show(function()
				return deleting:get() == e.id
			end, function()
				return ui.row {
					gap = 6,
					items = "center",
					ui.text { "Delete this login?", color = C.danger_text, text_size = T.type.small.size },
					B.button { "Cancel", tone = "ghost", size = "sm", on_click = function()
						deleting:set(0)
					end },
					B.button { "Delete", tone = "danger", size = "sm", on_click = function()
						deleting:set(0)
						H.act("password_delete", e.id)
					end },
				}
			end, function()
				return ui.row {
					gap = 2,
					items = "center",
					B.icon { icon = "eye", tooltip = "Show password", on_click = function()
						if revealed(e.id) then
							H.act("password_hide")
						else
							H.act("password_reveal", e.id)
						end
					end },
					B.icon { icon = "pencil", tooltip = "Edit", on_click = function()
						if editing:peek() == e.id then
							editing:set(0)
						else
							edit(e)
						end
					end },
					B.icon { icon = "trash", tooltip = "Delete", on_click = function()
						editing:set(0)
						deleting:set(e.id)
					end },
				}
			end),
		},
		ui.show(function()
			return revealed(e.id)
		end, function()
			return ui.row {
				mx = 16,
				mb = 14,
				px = 12,
				h = S.field,
				gap = 10,
				items = "center",
				rounded = T.radius.md,
				bg = C.inset,
				border = 1,
				border_color = C.line_subtle,
				ui.text {
					function()
						local r = H.password_revealed:get()
						return if r then r.secret else ""
					end,
					grow = 1,
					font = T.font.mono,
					text_size = T.type.mono.size,
					truncate = true,
					selectable = true,
				},
				ui.text { "Hides in 30 s", color = C.text_faint, text_size = T.type.small.size },
				B.button { "Hide", tone = "ghost", size = "sm", on_click = function()
					H.act("password_hide")
				end },
			}
		end),
		ui.show(function()
			return editing:get() == e.id
		end, function()
			return editor(e.id)
		end),
	}
end

local function importMenu(): any
	local items: { any } = {
		Menu.item { label = "Chrome, Edge or Brave export (CSV)…", icon = "file", on_click = function()
			H.act("passwords_import_csv")
		end },
	}
	local browsers = {}
	for _, b in H.browsers:get() do
		if b.cookies then
			table.insert(browsers, b)
		end
	end
	if #browsers > 0 then
		table.insert(items, Menu.separator())
		table.insert(items, Menu.header("FROM A BROWSER ON THIS MAC"))
		for _, b in browsers do
			table.insert(items, Menu.item { label = b.name, icon = "globe", on_click = function()
				H.act("passwords_import_browser", { from = b.id })
				Toast.show("macOS asks once for " .. b.name .. "'s Keychain password…")
			end })
		end
	end
	return Menu.menu {
		id = "passwords-import",
		open = importOpen,
		label = "Import passwords",
		w = 280,
		anchor = B.button { "Import", size = "sm", icon = "download", on_click = function()
			importOpen:set(not importOpen:peek())
		end },
		table.unpack(items),
	}
end

-- Generated labels only. The native dialog resolves the selection again by immutable ID and version.
local secureItems = ui.computed(function()
	return H.passwords:get().secure or {}
end)

local function secureRow(item: any): any
	local target = { id = item.id, version = item.version }
	return K.row {
		lead = K.iconTile("lock"),
		title = item.label,
		note = item.origin .. " · " .. (if item.archived then "Archived profile: " else "Profile: ") .. item.profile .. " · v" .. tostring(item.version),
		control = ui.row {
			gap = 6,
			items = "center",
			if not item.archived then B.button { "Replace…", size = "sm", tone = "ghost", on_click = function()
				H.act("secure_credential_replace", target)
			end } else nil,
			B.icon { icon = "trash", tooltip = "Delete saved value", on_click = function()
				H.act("secure_credential_delete", target)
			end },
		},
	}
end

function P.page(): any
	H.act("passwords_refresh")
	return K.page(
		"Passwords",
		"Logins Kite fills for you. They are sealed with a key kept in your Mac's Keychain. Agents can fill them on the site they belong to, with your OK, but never read them.",
		K.card({
			K.toggleRow {
				lead = K.iconTile("fingerprint"),
				title = "Ask for Touch ID before filling",
				note = "Your fingerprint or Mac password before a saved login goes into a page",
				on = function()
					return H.passwords:get().touch_id
				end,
				on_change = function(v: boolean)
					H.act("set_autofill_touch_id", v)
				end,
			},
			K.toggleRow {
				lead = K.iconTile("key"),
				title = "Offer to save logins",
				note = "After you sign in on a site, Kite asks whether to save the login",
				on = function()
					return H.privacy:get().offer_save_logins == true
				end,
				on_change = function(v: boolean)
					H.act("set_privacy", { offer_save_logins = v })
				end,
			},
		}),
		K.label("Secure input"),
		ui.show(function()
			return #secureItems:get() > 0
		end, function()
			return K.listCard(secureItems, secureRow, function(item: any)
				return item.id .. ":" .. tostring(item.version) .. ":" .. tostring(item.archived)
			end)
		end, function()
			return K.emptyNote("No secure items yet", "Choose Save in Kite’s secure input dialog to keep a password or API key for one site and profile.")
		end),
		ui.text {
			"Secure items require Touch ID or your Mac password. They aren't included in login exports. Replacing or deleting one only changes it in Kite.",
			text_size = T.type.small.size,
			color = C.text_muted,
			wrap = true,
		},
		K.label(
			"Saved logins",
			ui.row {
				gap = 6,
				items = "center",
				importMenu(),
				B.button { "Export…", tone = "ghost", size = "sm", on_click = function()
					exporting:set(true)
				end },
				B.button { "Add", size = "sm", icon = "plus", on_click = function()
					edit(nil)
				end },
			}
		),
		ui.show(exporting, function()
			return ui.column {
				gap = 10,
				K.callout(
					"This plain-text file includes all saved logins, not secure input items. Anyone who reads it can sign in as you. Touch ID asks first.",
					"warning"
				),
				ui.row {
					gap = 8,
					justify = "end",
					B.button { "Cancel", size = "sm", on_click = function()
						exporting:set(false)
					end },
					B.button { "Export passwords", tone = "danger", size = "sm", on_click = function()
						exporting:set(false)
						H.act("passwords_export")
					end },
				},
			}
		end),
		ui.show(function()
			return editing:get() == -1
		end, function()
			return K.card({ editor(-1) })
		end),
		ui.show(function()
			return #H.passwords:get().entries > 0
		end, function()
			return ui.column {
				gap = 12,
				ui.row {
					h = S.field,
					px = 12,
					gap = 8,
					items = "center",
					rounded = T.radius.md,
					bg = C.inset,
					border = 1,
					border_color = C.line,
					color = C.text_muted,
					Icons.icon("search", 14),
					ui.input {
						label = "Search saved logins",
						value = query,
						placeholder = "Search sites and usernames",
						placeholder_color = C.text_faint,
						grow = 1,
						h = S.field - 2,
						bg = C.clear,
						border = 0,
						color = C.text,
						caret_color = C.accent,
					},
				},
				ui.show(function()
					return #shown:get() > 0
				end, function()
					return K.listCard(shown, loginRow, function(e: any)
						return e.id
					end)
				end, function()
					return K.emptyNote("No login matches", "Nothing saved for “" .. query:get() .. "”.")
				end),
			}
		end, function()
			return K.emptyNote(
				"No saved logins yet",
				"Kite offers to save a login when you sign in on a site. Or import them from Chrome, Edge or Brave."
			)
		end),
		ui.show(function()
			return #H.passwords:get().never > 0
		end, function()
			return ui.column {
				gap = 32,
				K.label("Never offered"),
				K.listCard(ui.computed(function()
					return H.passwords:get().never
				end), function(origin: string)
					return K.row {
						title = site(origin),
						note = "Kite does not offer to save logins here",
						control = B.button { "Remove", tone = "ghost", size = "sm", on_click = function()
							H.act("password_never_remove", origin)
						end },
					}
				end, function(origin: string)
					return origin
				end),
			}
		end)
	)
end

return P
