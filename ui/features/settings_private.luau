--!strict
-- Settings › Private browsing: what private tabs keep (nothing on disk), when they lock, whether their session is
-- erased once the last one closes (`kite.privacy.private_erase`), and the shortcut.
local T = require("../kit/tokens")
local H = require("../host")
local K = require("./settings_kit")

local C = T.color
local P = {}

local function keycap(text: string): any
	return ui.text {
		text,
		px = 7,
		h = 22,
		rounded = T.radius.xs,
		bg = C.inset,
		border = 1,
		border_color = C.line_subtle,
		font = T.font.mono,
		text_size = T.type.mono.size,
		color = C.text,
	}
end

function P.page(): any
	return K.page(
		"Private browsing",
		"Private tabs keep nothing once closed.",
		K.section {
			title = "Private tabs",
			action = K.action { label = "New private tab", icon = "lock", on_click = function()
				H.act("new_private_tab")
			end },
			K.card({
				K.row {
					py = 12,
					lead = K.iconTile("lock"),
					title = "Nothing is saved",
					note = "No history, cache or cookies are written to disk, and agents never see these tabs.",
					control = K.hint(function()
						local n = #H.private:get().tabs
						return if n == 0 then "None open" elseif n == 1 then "1 open" else n .. " open"
					end),
				},
				K.row {
					py = 12,
					lead = K.iconTile("fingerprint"),
					title = "Lock when away",
					note = "After a minute with Kite in the background, private pages hide until Touch ID or your Mac password unlocks them.",
				},
				K.toggleRow {
					py = 12,
					lead = K.iconTile("trash"),
					title = "Erase when the last private tab closes",
					note = "Sign-ins and cache from private tabs are gone once none is open. Off, they last until Kite quits.",
					on = function()
						return H.privacy:get().private_erase == true
					end,
					on_change = function(v: boolean)
						H.act("set_privacy", { private_erase = v })
					end,
				},
			}),
		},
		K.section {
			title = "Shortcuts",
			K.card({
				K.row { title = "New private tab", control = keycap("⌘⇧N") },
			}),
		}
	)
end

return P
