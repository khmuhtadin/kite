--!strict
-- Page features (contract.luau "Pages"), minimal and functional: the active page's dialog, the private-tab lock,
-- running and finished downloads, and a status strip (private, blocked count with the per-site toggle, zoom). Sits
-- above the web view in the page card (a native view covers anything drawn over it). Restyled by the redesign.
local T = require("../kit/tokens")
local B = require("../kit/button")
local H = require("../host")

local C = T.color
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
	ui.command { id = "new_private_tab", title = "New Private Tab", menu = "File", key = "cmd+shift+n", run = function()
		H.act("new_private_tab")
	end }
	-- ⌘+/⌘−/⌘0 zoom the page; the UI's own zoom is the `kite.zoom.ui` setting.
	ui.window.zoomable:set(false)
	ui.effect(function()
		ui.window.zoom:set(H.zoom:get().ui)
	end)
end

local function site(url: string): string
	local host = string.match(url, "^%a+://([^/?#]+)") or ""
	return (string.gsub(string.lower(host), "^www%.", ""))
end

local function activePrivate(): boolean
	local t = H.active()
	return t ~= nil and table.find(H.private:get().tabs, t.id) ~= nil
end

local function activeDialog(): any
	local t = H.active()
	if not t then
		return nil
	end
	for _, d in H.dialogs:get() do
		if d.tab == t.id then
			return d
		end
	end
	return nil
end

local function strip(children: { any }): any
	local node: { [any]: any } = { px = 12, py = 8, gap = 8, items = "center", bg = C.raised }
	for _, c in children do
		table.insert(node, c)
	end
	return ui.row(node)
end

local function dialogBar(): any
	return ui.show(function()
		return activeDialog() ~= nil
	end, function()
		local d = activeDialog()
		local text = ui.state("page_dialog_text", d.default)
		text:set(d.default)
		local function answer(accept: boolean)
			H.act("respond_dialog", { tab = d.tab, accept = accept, text = if d.kind == "prompt" then text:peek() else nil })
		end
		return strip {
			ui.column {
				grow = 1,
				gap = 4,
				ui.text { site(d.url) .. (if d.kind == "beforeunload" then " asks: leave this page?" else " says"), color = C.text_muted, text_size = T.type.small.size },
				ui.text { d.message },
				if d.kind == "prompt"
					then ui.input { label = "Answer", value = text, grow = 1, on_key = function(e)
						if e.key == "Enter" then
							answer(true)
						end
					end }
					else nil,
			},
			if d.kind == "alert" then nil else B.button { "Cancel", size = "sm", on_click = function()
				answer(false)
			end },
			B.button { if d.kind == "beforeunload" then "Leave" else "OK", tone = "primary", size = "sm", on_click = function()
				answer(true)
			end },
		}
	end)
end

local function lockBar(): any
	return ui.show(function()
		return H.private:get().locked and activePrivate()
	end, function()
		return strip {
			ui.text { "Private tabs are locked", grow = 1 },
			B.button { "Unlock", tone = "primary", size = "sm", on_click = function()
				H.act("unlock_private")
			end },
		}
	end)
end

local function mb(bytes: number): string
	return string.format("%.1f MB", bytes / 1e6)
end

-- The latest download while one runs or just finished (not after `clear_downloads`).
local function latest(): any
	local list = H.downloads:get()
	for _, d in list do
		if d.state == "progress" then
			return d
		end
	end
	return list[1]
end

local function downloadsBar(): any
	return ui.show(function()
		local d = latest()
		return d ~= nil and d.state ~= "canceled"
	end, function()
		local id = latest().id
		local function get(): any
			for _, d in H.downloads:get() do
				if d.id == id then
					return d
				end
			end
			return { name = "", received = 0, total = 0, state = "canceled" }
		end
		return strip {
			ui.text { function()
				local d = get()
				if d.state == "progress" then
					local of = if d.total > 0 then " of " .. mb(d.total) else ""
					return "Downloading " .. d.name .. " — " .. mb(d.received) .. of
				end
				return if d.state == "done" then "Downloaded " .. d.name else "Download of " .. d.name .. " failed"
			end, grow = 1, truncate = true },
			B.button { "Cancel", size = "sm", on_click = function()
				H.act("cancel_download", id)
			end },
			B.button { "Open", size = "sm", on_click = function()
				H.act("open_download", id)
			end },
			B.button { "Show in Finder", size = "sm", on_click = function()
				H.act("reveal_download", id)
			end },
			B.button { "Clear", tone = "ghost", size = "sm", on_click = function()
				H.act("clear_downloads")
			end },
		}
	end)
end

local function statusBar(): any
	local function activeSite(): string
		local t = H.active()
		return if t then site(t.url) else ""
	end
	return ui.row {
		px = 12,
		py = 4,
		gap = 12,
		items = "center",
		color = C.text_muted,
		text_size = T.type.small.size,
		ui.text { function()
			return if activePrivate() then "Private" else ""
		end },
		ui.text { function()
			local t = H.active()
			if not t then
				return ""
			end
			if table.find(H.adblock:get().off, activeSite()) then
				return "Ad blocking off for this site"
			end
			for _, b in H.adblock:get().blocked do
				if b.tab == t.id then
					return b.count .. " ads and trackers blocked"
				end
			end
			return "No ads blocked"
		end, grow = 1 },
		B.button { ui.text { function()
			return if table.find(H.adblock:get().off, activeSite()) then "Block ads here" else "Allow ads here"
		end }, tone = "ghost", size = "sm", on_click = function()
			H.act("toggle_adblock")
		end },
		ui.show(function()
			return (H.zoom:get().sites[activeSite()] or 100) ~= 100
		end, function()
			return B.button { ui.text { function()
				return (H.zoom:get().sites[activeSite()] or 100) .. "%"
			end }, tone = "ghost", size = "sm", on_click = function()
				H.act("zoom_reset")
			end }
		end),
	}
end

-- Everything above the web view, in the page card.
function Pages.bar(): any
	return ui.column {
		dialogBar(),
		lockBar(),
		downloadsBar(),
		statusBar(),
	}
end

return Pages
