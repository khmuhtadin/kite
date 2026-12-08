--!strict
-- Settings › Developer: the `kite` command and its agent skill, Claude Code and Codex set up to use Kite, what
-- terminal tasks may ask for, and the tasks running from outside Kite (`kite.running[]` with an `origin`).
local T = require("../kit/tokens")
local B = require("../kit/button")
local Toggle = require("../kit/toggle")
local H = require("../host")
local K = require("./settings_kit")
local General = require("./settings_general")
local AI = require("./settings_ai")

local C = T.color
local P = {}

local function agentRow(id: string, name: string, skills: string): any
	local on = ui.computed(function()
		return H.external:get()[id] == true
	end)
	return K.row {
		title = name,
		note = "Kite's MCP bridge, and the kite-browser skill in " .. skills,
		control = ui.show(on, function()
			return ui.row {
				gap = 8,
				items = "center",
				K.pill("Connected", C.done, C.done_wash),
				B.button { "Disconnect", tone = "ghost", size = "sm", on_click = function()
					H.act("disconnect_external", { agent = id })
				end },
			}
		end, function()
			return B.button { "Connect", size = "sm", icon = "link", on_click = function()
				H.act("connect_external", { agent = id })
			end }
		end),
	}
end

local sessions = ui.computed(function(): { any }
	local list = {}
	for _, r in H.running:get() do
		if r.origin then
			table.insert(list, r)
		end
	end
	return list
end)

local function sessionRow(r: any): any
	local state = if r.pending_approval then "waiting for your approval" else r.status
	return K.row {
		title = r.title,
		note = "via " .. r.origin .. " · " .. state,
		control = B.button { "Open", tone = "ghost", size = "sm", on_click = function()
			H.act("open_chat", r.chat)
			AI.close()
		end },
	}
end

function P.page(): any
	return K.page(
		"Developer",
		"The kite command and the tools agents reach Kite with.",
		K.card({
			K.row {
				lead = K.iconTile("terminal"),
				title = "Terminal tool and agent skill",
				note = "Lets Claude Code, Codex and other coding agents use Kite through the kite command.",
				control = ui.show(H.cli_installed, function()
					return K.pill("Installed", C.done, C.done_wash)
				end, function()
					return K.action { label = "Install", tone = "primary", on_click = function()
						H.act("install_cli")
					end }
				end),
			},
			K.row {
				lead = K.iconTile("shield"),
				title = "Approvals",
				note = "Terminal tasks pause for what's marked in Permissions, for you to approve.",
				chevron = true,
				on_click = function()
					General.go("permissions")
				end,
			},
			K.row {
				lead = K.iconTile("warning", C.danger_text, C.danger_wash),
				title = "Allow CLI to request Full Access",
				note = "Off: kite run --permission full-access is refused. On: a task started that way runs without asking.",
				control = Toggle {
					label = "Allow CLI to request Full Access",
					tone = "danger",
					on = H.cli_full_access,
					on_change = function(on: boolean)
						H.act("set_cli_full_access", on)
					end,
				},
			},
		}),
		K.section {
			title = "Sessions",
			ui.show(function()
				return #sessions:get() > 0
			end, function()
				return K.listCard(sessions, sessionRow, function(r: any)
					return r.chat
				end)
			end, function()
				return K.emptyNote("No sessions", "Tasks started with kite \"task\" or by an outside agent show here while they run.")
			end),
		},
		K.section {
			title = "Coding agents",
			K.card({
				agentRow("claude-code", "Claude Code", "~/.claude/skills"),
				agentRow("codex", "Codex", "~/.agents/skills"),
				K.row {
					title = "Skill only",
					note = "kite guide --install-skill  ·  the skill into both, without the MCP bridge",
					mono_note = true,
				},
			}),
		}
	)
end

return P
