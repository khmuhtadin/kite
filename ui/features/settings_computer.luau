--!strict
-- Settings › Computer use: the switch (off by default), the two macOS permissions with a button to the right System
-- Settings pane, the apps agents may never control, and the user's own additions.
local T = require("../kit/tokens")
local B = require("../kit/button")
local H = require("../host")
local K = require("./settings_kit")

local C = T.color
local S = {}

local NEVER = "Kite itself; Terminal, iTerm, Warp, Ghostty and other terminals; Script Editor, Automator, Shortcuts, Raycast and Alfred; code editors with a terminal (VS Code, Cursor, Zed, Xcode, JetBrains); "
	.. "Keychain Access; System Settings and macOS password prompts; Passwords, 1Password, Bitwarden and other password managers."

local function permission(key: string, title: string, note: string): any
	local granted = function(): boolean
		return (H.computer:get() :: any)[key] == true
	end
	return K.row {
		title = title,
		note = note,
		control = ui.row {
			gap = 8,
			items = "center",
			ui.show(granted, function()
				return K.pill("Allowed", C.working, C.accent_wash)
			end, function()
				return ui.row {
					gap = 8,
					items = "center",
					K.pill("Not allowed", C.warning, C.warning_wash),
					K.action { label = "Open System Settings", on_click = function()
						H.act("computer_permission", key)
					end },
				}
			end),
		},
	}
end

local function denyRow(entry: string): any
	return K.row {
		title = entry,
		control = B.icon { icon = "close", tooltip = "Remove", on_click = function()
			H.act("computer_deny_remove", entry)
		end },
	}
end

local added = ui.state("computer_deny_new", "")

local function add()
	local v = string.gsub(added:peek(), "^%s*(.-)%s*$", "%1")
	if v ~= "" then
		H.act("computer_deny_add", v)
		added:set("")
	end
end

function S.page(): any
	H.act("computer_refresh")
	local deny = ui.computed(function(): { string }
		return H.computer:get().deny
	end)
	return K.page(
		"Computer use",
		"Let agents use other apps on this Mac: read what a window shows, press buttons, type and use menus. "
			.. "You approve every action, or allow one app until Kite quits.",
		K.card({
			K.toggleRow {
				title = "Let agents control other apps",
				note = "Off by default. Stop an agent at any time: Esc twice in any app, or Stop on the red banner.",
				on = function()
					return H.computer:get().enabled
				end,
				on_change = function(on: boolean)
					H.act("computer_set_enabled", on)
				end,
			},
		}),
		K.section {
			title = "macOS permissions",
			K.card({
				permission("accessibility", "Accessibility", "Needed for anything: reading windows, pressing and typing."),
				permission("screen_recording", "Screen Recording", "Screenshots, the picture on approval cards and the live preview."),
			}),
		},
		K.section {
			title = "Never controlled",
			K.card({
				ui.column {
					px = 16,
					py = 12,
					gap = 4,
					ui.text { "Agents can't use these apps, even with Full Access.", text_size = T.type.body.size },
					ui.text { NEVER, color = C.text_muted, text_size = T.type.small.size + 0.5, wrap = true, line_height = 17 },
				},
			}),
		},
		K.section {
			title = "Also never",
			action = K.hint("Your own additions"),
			ui.show(function()
				return #deny:get() > 0
			end, function()
				return K.listCard(deny, denyRow, function(e: string)
					return e
				end)
			end),
			K.card({
				K.row {
					title = "Add an app",
					note = "Its name or bundle id, such as Messages or com.apple.MobileSMS.",
					controls = {
						ui.input {
							label = "App name or bundle id",
							value = added,
							placeholder = "Messages",
							placeholder_color = C.text_faint,
							w = 200,
							h = 28,
							px = 10,
							rounded = T.radius.md,
							bg = C.raised,
							border = 1,
							border_color = C.clear,
							focus = { border_color = C.accent },
							color = C.text,
							caret_color = C.accent,
							font = T.font.mono,
							text_size = T.type.mono.size,
							on_key = function(e: any): boolean?
								if e.key == "Enter" then
									add()
									return true
								end
								return nil
							end,
						},
						K.action { label = "Add", on_click = add },
					},
				},
			}),
		}
	)
end

return S
