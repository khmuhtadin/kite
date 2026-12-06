--!strict
-- The composer's project pill ("No project ▾") and its menu, as in Ask: No project, the projects with their chat
-- counts, New project; then this chat's switches (Temporary chat, Memory, Personalization) and where it runs
-- (Device: this computer; Guard: Settings › Permissions).
--   ProjectMenu.pill()          the pill with its popover
--   ProjectMenu.open            the popover's state
--   ProjectMenu.openSettings    set by the panel (features/settings), to open a page
local T = require("../../kit/tokens")
local B = require("../../kit/button")
local Icons = require("../../kit/icons")
local Popover = require("../../kit/popover")
local Toggle = require("../../kit/toggle")
local H = require("../../host")
local Projects = require("./projects")

local C = T.color
local ProjectMenu = {}

ProjectMenu.open = ui.state("project_menu_open", false)
ProjectMenu.openSettings = function(_page: string?) end

-- The open chat's project, else the open project.
local function current(): any?
	local chat = H.chat:get() :: any
	if chat and chat.project then
		return H.project(chat.project)
	end
	for _, p in H.projects:get() do
		if p.open then
			return p
		end
	end
	return nil
end

local function close()
	ProjectMenu.open:set(false)
end

local function pick(id: number?)
	local chat = H.chat:peek() :: any
	H.act("open_project", id)
	if chat and chat.project ~= id then
		H.act("move_chat_to_project", { chat = chat.id, project = id })
	end
	close()
end

-- A row: an icon, a label, something at the right; `on` gets the bar at the left (as the loadouts' rows).
local function row(props: { icon: string, label: string, right: any?, on: boolean?, on_click: (() -> ())? }): any
	return B.pressable {
		press_scale = 1,
		w_full = true,
		h = 32,
		px = 10,
		gap = 10,
		min_w = 0,
		relative = true,
		rounded = T.radius.md,
		role = if props.on_click then "button" else nil,
		label = props.label,
		hover = { bg = C.raised },
		focus = { bg = C.raised },
		focusable = props.on_click ~= nil,
		on_click = props.on_click,
		if props.on then ui.div { absolute = true, left = 0, top = 8, w = 2.5, h = 16, rounded = 2, bg = C.text } else nil,
		ui.div { shrink = 0, color = C.text_muted, Icons.icon(props.icon, 15) },
		ui.text { props.label, shrink = 1, min_w = 0, truncate = true, text_size = T.type.label.size, color = C.text },
		ui.div { grow = 1 },
		props.right,
	}
end

local function count(n: number): any
	return ui.text { tostring(n), tabular = true, text_size = T.type.small.size, color = C.text_faint }
end

local function link(text: string): any
	return ui.row {
		gap = 4,
		items = "center",
		color = C.text_faint,
		ui.text { text, text_size = T.type.small.size, color = C.text_muted },
		Icons.icon("chevron_right", 12),
	}
end

local function switch(label: string, on: () -> boolean, set: (boolean) -> ()): any
	return Toggle { label = label, on = on, on_change = set }
end

local function sep(): any
	return ui.div { h = 1, mx = 6, my = 5, bg = C.line_subtle }
end

local function menu(): any
	local here = current()
	local rows = {
		row { icon = "circle", label = "No project", on = here == nil, on_click = function()
			pick(nil)
		end },
		sep(),
	}
	for _, p in H.projects:peek() do
		table.insert(rows, row { icon = "folder", label = p.name, on = here ~= nil and here.id == p.id, right = count(#p.chats),
			on_click = function()
				pick(p.id)
			end })
	end
	table.insert(rows, row { icon = "plus", label = "New project", on_click = function()
		close()
		Projects.creating:set(true)
	end })
	table.insert(rows, sep())
	table.insert(rows, row { icon = "temp", label = "Temporary chat", right = switch("Temporary chat", function()
		local chat = H.chat:get() :: any
		return chat ~= nil and chat.temporary == true
	end, function(v: boolean)
		H.act("set_chat_temporary", v)
	end) })
	table.insert(rows, row { icon = "brain", label = "Memory", right = switch("Memory", function()
		local chat = H.chat:get() :: any
		return chat == nil or chat.remember ~= false
	end, function(v: boolean)
		H.act("set_chat_memory", v)
	end) })
	table.insert(rows, row { icon = "person", label = "Personalization", right = switch("Personalization", function()
		local chat = H.chat:get() :: any
		return chat == nil or chat.personalization ~= false
	end, function(v: boolean)
		H.act("set_chat_personalization", v)
	end) })
	table.insert(rows, sep())
	table.insert(rows, row { icon = "laptop", label = "Device", right = link("This computer") })
	table.insert(rows, row { icon = "shield", label = "Guard", right = link("Your settings"), on_click = function()
		close()
		ProjectMenu.openSettings("permissions")
	end })
	return ui.column { w = 254, gap = 0, table.unpack(rows) }
end

function ProjectMenu.pill(): any
	return Popover {
		open = ProjectMenu.open,
		label = "Project",
		w = 264,
		p = 5,
		placement = { side = "top", align = "start", offset = 8 },
		anchor = B.pressable {
			press_scale = 1,
			h = 28,
			pl = 7,
			pr = 6,
			gap = 5,
			min_w = 0,
			shrink = 1,
			rounded = T.radius.md,
			color = C.text_muted,
			hover = { bg = C.raised, color = C.text_secondary },
			role = "button",
			label = "Project",
			on_click = function()
				ProjectMenu.open:set(not ProjectMenu.open:peek())
			end,
			Icons.icon(if current() then "folder" else "circle", 13),
			ui.text {
				function()
					local p = current()
					return if p then p.name else "No project"
				end,
				text_size = T.type.small.size,
				truncate = true,
				min_w = 0,
				max_w = 110,
			},
			Icons.icon("chevron_down", 11),
		},
		ui.switch(function()
			return tostring(ProjectMenu.open:get())
		end, {}, menu),
	}
end

-- Under the composer, as in Ask: the pill at the left.
function ProjectMenu.footer(): any
	return ui.row { mx = 14, mt = -8, mb = 8, items = "center", ProjectMenu.pill() }
end

return ProjectMenu
