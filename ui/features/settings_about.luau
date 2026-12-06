--!strict
-- Settings › About Kite: the version (`kite.version`) and the open-source software Kite is built on.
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
		gap = 32,
		ui.row {
			gap = 14,
			items = "center",
			ui.div {
				w = 44,
				h = 44,
				rounded = 12,
				items = "center",
				justify = "center",
				bg = C.accent_wash,
				color = C.accent_text,
				Icons.icon("kite", 26),
			},
			ui.column {
				gap = 3,
				ui.text { "About Kite", font = T.font.display, text_size = 23, weight = T.type.heading.weight, line_height = 29 },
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
