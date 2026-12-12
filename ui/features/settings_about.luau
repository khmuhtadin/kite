--!strict
-- Settings › About Kite: the version (`kite.version`), updates (`kite.update`) and the open-source software Kite
-- is built on.
local T = require("../kit/tokens")
local Icons = require("../kit/icons")
local H = require("../host")
local K = require("./settings_kit")

local C = T.color
local P = {}

local function outward(title: string, note: string, url: string): any
	return K.row {
		title = title,
		note = note,
		on_click = function()
			H.act("new_tab", url)
		end,
		controls = { ui.div { color = C.text_faint, Icons.icon("external", 14) } },
	}
end

function P.page(): any
	return ui.column {
		w_full = true,
		gap = 16,
		ui.row {
			gap = 14,
			items = "center",
			ui.div {
				w = 56,
				h = 56,
				rounded = T.radius.card,
				items = "center",
				justify = "center",
				bg = C.accent,
				color = C.on_accent,
				Icons.icon("kite", 26),
			},
			ui.column {
				gap = 3,
				ui.text { "About Kite", font = T.font.display, text_size = T.type.display.size, weight = T.type.display.weight, line_height = 40, letter_spacing = -0.02 * T.type.display.size },
				ui.text {
					function()
						return "Version " .. H.version:get()
					end,
					color = C.text_muted,
					text_size = T.type.label.size,
				},
			},
		},
		K.section {
			title = "Updates",
			K.card({
				K.row {
					title = function()
						local u = H.update:get()
						return if u then "Kite " .. u.version .. " is available" else "Kite " .. H.version:get()
					end,
					note = function()
						local u = H.update:get()
						if not u then
							return "Checks for a newer version every few hours."
						elseif u.state == "downloading" then
							return "Downloading, " .. math.floor(u.progress * 100) .. "%"
						elseif u.state == "installing" then
							return "Restarting Kite"
						elseif u.state == "failed" then
							return u.error or "The update didn't install"
						end
						return if u.notes ~= "" then u.notes else "Downloads the new version, then restarts Kite."
					end,
					-- One button: check, or update once there is something to update to; none while it works.
					control = ui.presence(function()
						local u = H.update:get()
						return if u then u.state else "none"
					end, function(state: string)
						if state == "downloading" or state == "installing" then
							return ui.div {}
						elseif state == "none" then
							return K.action { label = "Check now", on_click = function()
								H.act("check_update")
							end }
						end
						return K.action { label = if state == "failed" then "Try again" else "Update and restart", tone = "primary", on_click = function()
							H.act("install_update")
						end }
					end),
				},
			}),
		},
		K.section {
			title = "Versions",
			K.card({
				K.row { title = "Kite", control = K.hint(function()
					return H.version:get()
				end) },
				K.row { title = "Licence", control = K.hint("MIT") },
			}),
		},
		K.section {
			title = "More",
			K.card({
				outward("Open source", "Chromium's licences, and those of the software it includes.", "chrome://credits"),
			}),
		},
	}
end

return P
