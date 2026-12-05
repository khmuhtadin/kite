--!strict
-- Settings › Memory: what Kite remembers about the user, as Markdown files in ~/Kite/memory (`kite.memory`).
-- Four tabs: Overview (the files; open one to read, edit or delete it), History (every change, with the lines it
-- took out and put in, and Revert), Awareness (context awareness, settings_awareness.luau) and Configure (on/off,
-- how long daily notes are kept, Forget everything).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Field = require("../kit/field")
local Toggle = require("../kit/toggle")
local Toast = require("../kit/toast")
local Icons = require("../kit/icons")
local Segmented = require("../kit/segmented")
local H = require("../host")
local K = require("./settings_kit")
local Awareness = require("./settings_awareness")

local C = T.color
local P = {}

P.tab = ui.state("memory_tab", "overview") -- "overview" | "history" | "awareness" | "configure"
-- Overview: "" = the file list; "new" = a new file; else the open file's path.
local viewing = ui.state("memory_viewing", "")
local draft = ui.state("memory_draft", "")
local newName = ui.state("memory_new_name", "")
local confirmDelete = ui.state("memory_confirm_delete", false)
local confirmForget = ui.state("memory_confirm_forget", false)

local function size(bytes: number): string
	return if bytes < 1024 then bytes .. " B" else string.format("%.1f KB", bytes / 1024)
end

local function openFile(file: string)
	confirmDelete:set(false)
	viewing:set(file)
	H.act("memory_open", file)
end

-- ── Overview ────────────────────────────────────────────────────────────────────────────────────────────────────
-- The files as rows: the ones at the top level first, then each folder under its name.
local function tree(): any
	return ui.computed(function()
		local rows: { any } = {}
		local folders: { [string]: { any } } = {}
		local order: { string } = {}
		for _, f in H.memory:get().files do
			local folder, name = string.match(f.file, "^(.*)/([^/]+)$")
			if not folder then
				table.insert(rows, { key = f.file, file = f.file, name = f.file, size = f.size, modified = f.modified })
			else
				if not folders[folder] then
					folders[folder] = {}
					table.insert(order, folder)
				end
				table.insert(folders[folder], { key = f.file, file = f.file, name = name, size = f.size, modified = f.modified, nested = true })
			end
		end
		for _, folder in order do
			table.insert(rows, { key = folder .. "/", folder = folder, count = #folders[folder] })
			-- Daily notes: newest first.
			if folder == "episodic" then
				table.sort(folders[folder], function(x: any, y: any)
					return x.name > y.name
				end)
			end
			for _, f in folders[folder] do
				table.insert(rows, f)
			end
		end
		return rows
	end)
end

local function fileRow(r: any): any
	if r.folder then
		return ui.row {
			h = 34,
			px = 16,
			gap = 8,
			items = "center",
			bg = C.inset,
			color = C.text_muted,
			Icons.icon("folder", 14),
			ui.text { r.folder, grow = 1, font = T.font.mono, text_size = T.type.mono.size, color = C.text_secondary },
			ui.text { tostring(r.count), text_size = T.type.small.size, color = C.text_faint },
		}
	end
	return B.pressable {
		press_scale = 1,
		h = 40,
		pl = if r.nested then 38 else 16,
		pr = 12,
		gap = 10,
		items = "center",
		role = "button",
		label = r.file,
		focusable = true,
		hover = { bg = C.raised },
		on_click = function()
			openFile(r.file)
		end,
		ui.div { color = if r.file == "MEMORY.md" then C.accent_text else C.text_muted, Icons.icon("file", 14) },
		ui.text { r.name, grow = 1, truncate = true, font = T.font.mono, text_size = T.type.mono.size },
		ui.row { w = 56, shrink = 0, justify = "end", ui.text { size(r.size), color = C.text_faint, text_size = T.type.small.size } },
		ui.row { w = 60, shrink = 0, justify = "end", ui.text { K.ago(r.modified), color = C.text_faint, text_size = T.type.small.size } },
		ui.div { color = C.text_faint, Icons.icon("chevron_right", 13) },
	}
end

local function fileList(): any
	local rows = tree()
	return ui.column {
		gap = 22,
		K.label("Files", B.button { "New file", tone = "ghost", size = "sm", icon = "plus", on_click = function()
			newName:set("")
			draft:set("")
			viewing:set("new")
		end }),
		ui.show(function()
			return #rows:get() > 0
		end, function()
			return K.listCard(rows, fileRow, function(r: any)
				return r.key .. (r.size or r.count) .. (r.modified or "")
			end)
		end, function()
			return K.emptyNote(
				"Nothing remembered yet",
				"After a chat, Kite notes what is worth keeping: how you like things done, the people, projects and sites you work with."
			)
		end),
	}
end

-- One file: its text in a field, Save, Delete (asked twice). `file` nil: a new file, named in a field.
local function editor(file: string?): any
	local function back()
		confirmDelete:set(false)
		viewing:set("")
	end
	local function save()
		local name = file or (string.match(newName:peek(), "^%s*(.-)%s*$") :: string)
		if name == "" then
			Toast.show("Name the file, for example people/ana.md")
			return
		end
		if not string.match(name, "%.md$") then
			name ..= ".md"
		end
		H.act("memory_save", { file = name, text = draft:peek() })
		Toast.show("Saved " .. name)
		viewing:set(name)
	end
	local missing = function(): boolean
		return file ~= nil and H.memory:get().open == nil
	end
	return ui.column {
		gap = 14,
		ui.row {
			gap = 8,
			items = "center",
			ml = -6,
			B.icon { icon = "arrow_left", tooltip = "All files", size = 15, on_click = back },
			ui.text { file or "New file", grow = 1, truncate = true, font = T.font.mono, text_size = T.type.mono.size + 1, weight = 500 },
			if file
				then ui.show(confirmDelete, function()
					return ui.row {
						gap = 6,
						items = "center",
						ui.text { "Delete this file?", color = C.danger_text, text_size = T.type.small.size },
						B.button { "Cancel", tone = "ghost", size = "sm", on_click = function()
							confirmDelete:set(false)
						end },
						B.button { "Delete", tone = "danger", size = "sm", on_click = function()
							H.act("memory_delete", file)
							Toast.show("Deleted " .. file .. ". History can bring it back.")
							back()
						end },
					}
				end, function()
					return B.button { "Delete…", tone = "ghost", size = "sm", icon = "trash", on_click = function()
						confirmDelete:set(true)
					end }
				end)
				else nil,
		},
		if file then nil else Field { label = "File", value = newName, placeholder = "people/ana.md", mono = true, on_enter = save },
		ui.show(missing, function()
			return K.emptyNote("This file is gone", "It was deleted or renamed. History can bring it back.")
		end, function()
			return ui.column {
				gap = 12,
				K.textarea { label = file or "New memory file", value = draft, placeholder = "- Prefers aisle seats on short flights.", h = 330, mono = true },
				ui.row {
					gap = 8,
					items = "center",
					ui.text {
						if file == "MEMORY.md"
							then "The index: every agent reads it at the start of a chat. At most 60 lines."
							else "Plain Markdown. Agents find it with memory_search.",
						grow = 1,
						color = C.text_muted,
						text_size = T.type.small.size,
					},
					B.button { "Save", tone = "primary", on_click = save },
				},
			}
		end),
	}
end

local function overview(): any
	-- The open file's text goes into the field when the file is opened, and when it changes on disk while the
	-- field still holds what was read (what the user typed is never replaced).
	local file, text = "", ""
	ui.effect(function()
		local o = H.memory:get().open
		if o and o.file == viewing:get() and (o.file ~= file or draft:peek() == text) then
			draft:set(o.text)
		end
		file, text = if o then o.file else "", if o then o.text else ""
	end)
	return ui.presence(function()
		return viewing:get()
	end, function(which: string)
		return if which == "" then fileList() elseif which == "new" then editor(nil) else editor(which)
	end, { mode = "wait", enter = { opacity = { 0, 1 }, duration = T.motion.base }, exit = { opacity = { 1, 0 }, duration = T.motion.exit } })
end

-- ── History ─────────────────────────────────────────────────────────────────────────────────────────────────────
local KIND = { created = "Created", edited = "Edited", deleted = "Deleted" }

local function diffLine(sign: string, text: string, ink: string): any
	return ui.row {
		gap = 8,
		items = "start",
		ui.text { sign, w = 8, shrink = 0, color = ink, font = T.font.mono, text_size = T.type.mono.size, line_height = 18 },
		ui.text { text, grow = 1, wrap = true, color = ink, font = T.font.mono, text_size = T.type.mono.size, line_height = 18, selectable = true },
	}
end

local function changeRow(c: any): any
	local lines: { any } = { px = 12, py = 9, gap = 2, rounded = T.radius.md, bg = C.inset }
	for _, l in c.removed do
		table.insert(lines, diffLine("−", l, C.danger_text))
	end
	for _, l in c.added do
		table.insert(lines, diffLine("+", l, C.done))
	end
	if c.more > 0 then
		table.insert(lines, ui.text { "and " .. c.more .. " more lines", pt = 2, color = C.text_faint, text_size = T.type.small.size })
	end
	return ui.column {
		px = 16,
		py = 14,
		gap = 10,
		ui.row {
			gap = 10,
			items = "center",
			ui.column {
				grow = 1,
				min_w = 0,
				gap = 4,
				ui.row {
					gap = 8,
					items = "center",
					ui.text { KIND[c.kind] or c.kind, shrink = 0, weight = 500, text_size = T.type.label.size + 0.5 },
					ui.text { c.file, truncate = true, font = T.font.mono, text_size = T.type.mono.size, color = C.text_secondary },
				},
				ui.text {
					K.ago(c.at) .. (if c.chat_title then " · from “" .. c.chat_title .. "”" elseif c.chat then " · from a chat" else " · in Settings"),
					truncate = true,
					color = C.text_muted,
					text_size = T.type.small.size,
				},
			},
			B.button { "Revert", tone = "secondary", size = "sm", on_click = function()
				H.act("memory_revert", c.id)
				Toast.show(c.file .. " is back to how it was")
			end },
		},
		if #c.removed + #c.added > 0 then ui.column(lines) else nil,
	}
end

local function history(): any
	local changes = ui.computed(function()
		return H.memory:get().changes
	end)
	return ui.show(function()
		return #changes:get() > 0
	end, function()
		return K.listCard(changes, changeRow, function(c: any)
			return c.id
		end)
	end, function()
		return K.emptyNote("No changes yet", "Every change to a memory file is listed here, and can be reverted.")
	end)
end

-- ── Configure ───────────────────────────────────────────────────────────────────────────────────────────────────
local function configure(): any
	local function on(): boolean
		return H.memory:get().enabled
	end
	return ui.column {
		gap = 22,
		K.card({
			K.row {
				title = "Remember across chats",
				note = "After a chat goes quiet, Kite notes what is worth keeping, and agents start the next chat knowing it. Passwords, keys and tokens are never kept.",
				control = Toggle { on = on, label = "Remember across chats", on_change = function(v: boolean)
					H.act("set_memory_enabled", v)
				end },
			},
			K.row {
				title = "Keep daily notes",
				note = "What was done each day (episodic/). Everything else is kept until you delete it.",
				control = Segmented {
					label = "Keep daily notes",
					size = "sm",
					value = function()
						return H.memory:get().retention
					end,
					options = { { 30, "30 days" }, { 90, "90 days" }, { 0, "Forever" } },
					on_pick = function(days: number)
						H.act("set_memory_retention", days)
					end,
				},
			},
		}),
		K.callout("To keep one chat out of memory, use the memory button under its message box."),
		K.label("Danger zone"),
		K.card({
			K.row {
				title = "Forget everything",
				note = "Deletes every memory file and the history of changes. This cannot be undone.",
				control = ui.show(confirmForget, function()
					return ui.row {
						gap = 6,
						items = "center",
						B.button { "Cancel", tone = "ghost", size = "sm", on_click = function()
							confirmForget:set(false)
						end },
						B.button { "Forget everything", tone = "danger", size = "sm", on_click = function()
							confirmForget:set(false)
							viewing:set("")
							H.act("memory_forget_all")
							Toast.show("Memory is empty")
						end },
					}
				end, function()
					return B.button { "Forget everything…", tone = "danger", size = "sm", on_click = function()
						confirmForget:set(true)
					end }
				end),
			},
		}),
	}
end

-- The gallery: a tab ("history" | "awareness" | "configure"), or "file" for Overview with MEMORY.md open.
function P.show(tab: string?)
	P.tab:set(if tab == "history" or tab == "awareness" or tab == "configure" then tab else "overview")
	if tab == "file" then
		openFile("MEMORY.md")
	else
		viewing:set("")
	end
end

function P.page(): any
	confirmForget:set(false)
	local open = H.memory:peek().open
	if viewing:peek() ~= "" and viewing:peek() ~= "new" and not (open and open.file == viewing:peek()) then
		H.act("memory_open", viewing:peek())
	end
	return K.page(
		"Memory",
		"What Kite remembers about you across chats: Markdown files in ~/Kite/memory on this Mac, yours to read and edit.",
		ui.row {
			Segmented {
				label = "Memory",
				value = function()
					return P.tab:get()
				end,
				options = { { "overview", "Overview" }, { "history", "History" }, { "awareness", "Awareness" }, { "configure", "Configure" } },
				on_pick = function(tab: string)
					P.tab:set(tab)
				end,
			},
		},
		ui.presence(function()
			return P.tab:get()
		end, function(tab: string)
			return if tab == "history" then history()
				elseif tab == "awareness" then Awareness.page()
				elseif tab == "configure" then configure()
				else overview()
		end, { mode = "wait", enter = { opacity = { 0, 1 }, duration = T.motion.base }, exit = { opacity = { 1, 0 }, duration = T.motion.exit } })
	)
end

return P
