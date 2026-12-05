--!strict
-- The only door to app state. Live in the app (Rust publishes `kite.*`, contract.luau), a small mock otherwise
-- (`zgx run ui/` alone), which keeps the same keys and implements every action locally.
--
--   local H = require("../host")
--   H.tabs:get()             -- kite.tabs
--   H.active()               -- the active tab (tracked), or nil
--   H.act("select_tab", id)  -- an action
local contract = require("@self/contract")
type Tab = contract.Tab

local H = {}
H.contract = contract
H.live = ui.shared("kite.live", false):peek() == true
H.tabs = ui.shared("kite.tabs", {} :: { Tab })

-- Tab ids in sidebar order (tracked): changes only when tabs come, go or move, so a list keyed on it rebuilds no
-- row when a title or progress changes; rows read their tab with `H.tab(id)`.
H.tabIds = ui.computed(function(): { number }
	local ids = {}
	for _, tab in H.tabs:get() do
		table.insert(ids, tab.id)
	end
	return ids
end)

-- The tab with id `id` (tracked), or nil once it closed.
function H.tab(id: number): Tab?
	for _, tab in H.tabs:get() do
		if tab.id == id then
			return tab
		end
	end
	return nil
end

-- The active tab, tracked.
function H.active(): Tab?
	for _, tab in H.tabs:get() do
		if tab.active then
			return tab
		end
	end
	return nil
end

-- The mock: enough to lay the shell out and click through it without Rust.
local mock: { [string]: (any) -> () } = {}
local nextId = 100
local function mockOpen(url: string?)
	nextId += 1
	H.tabs:update(function(tabs: { Tab })
		for _, t in tabs do
			t.active = false
		end
		table.insert(tabs, {
			id = nextId, title = url or "New Tab", url = url or "https://www.google.com/", favicon = nil,
			loading = false, progress = 1, active = true, can_back = false, can_forward = false,
		})
	end)
end
mock.new_tab = mockOpen
mock.close_tab = function(id: number?)
	H.tabs:update(function(tabs: { Tab })
		for i, t in tabs do
			if t.id == id or (id == nil and t.active) then
				table.remove(tabs, i)
				if t.active and #tabs > 0 then
					tabs[math.min(i, #tabs)].active = true
				end
				return
			end
		end
	end)
end
mock.select_tab = function(id: number)
	H.tabs:update(function(tabs: { Tab })
		for _, t in tabs do
			t.active = t.id == id
		end
	end)
end
mock.navigate = function(text: string)
	H.tabs:update(function(tabs: { Tab })
		for _, t in tabs do
			if t.active then
				t.url, t.title = text, text
			end
		end
	end)
end
for _, name in { "back", "forward", "reload", "stop", "focus_page" } do
	mock[name] = function() end
end
if not H.live and #H.tabs:peek() == 0 then
	mockOpen("https://kite.dev/")
	mockOpen("https://news.ycombinator.com/")
end

function H.act(name: string, arg: any?)
	if H.live then
		ui.invoke(name, arg)
	else
		mock[name](arg)
	end
end

return H
