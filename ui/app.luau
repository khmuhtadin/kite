--!strict
-- Kite's shell. The Rust host (crates/kite-app) loads this with `kite.live = true`, publishes `kite.*` and registers
-- the actions (host/contract.luau). Saving any .luau file reloads the window, keeping state.
local Shell = require("./shell")

Shell.commands()
return Shell.root(function()
	return { Shell.view() }
end)
