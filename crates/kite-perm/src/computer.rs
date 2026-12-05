//! Computer use (kite-mcp `computer_*`): apps an agent may never drive, whatever the user answers.
//! Kite itself, shells and script runners (a way around the shell checks), the Keychain, System Settings
//! (its privacy panes hand out permissions), macOS's own password and permission prompts, and password managers.

/// Bundle ids, matched exactly or as a prefix followed by `.` ("dev.kite.browser" covers its helpers).
pub const DENIED_BUNDLES: &[&str] = &[
    // Kite
    "dev.kite.browser",
    // Terminals and script runners
    "com.apple.Terminal",
    "com.googlecode.iterm2",
    "dev.warp.Warp-Stable",
    "dev.warp.Warp",
    "com.mitchellh.ghostty",
    "org.alacritty",
    "net.kovidgoyal.kitty",
    "com.github.wez.wezterm",
    "co.zeit.hyper",
    "org.tabby",
    "com.apple.ScriptEditor2",
    "com.apple.Automator",
    "com.apple.AutomatorRunner",
    "com.apple.automator.runner",
    "com.apple.shortcuts",
    "com.apple.ScriptMenuApp",
    "com.apple.FolderActionsSetup",
    "com.apple.ScriptMonitor",
    // Apps with a terminal or a script runner inside
    "com.microsoft.VSCode",
    "com.todesktop.230313mzl4w4u92",
    "dev.zed.Zed",
    "com.apple.dt.Xcode",
    "com.jetbrains",
    "com.raycast.macos",
    "com.runningwithcrayons.Alfred",
    "com.stairways.keyboardmaestro",
    "org.hammerspoon.Hammerspoon",
    "com.raphaelamorim.rio",
    "com.termius-dmg.mac",
    "dev.commandline.waveterm",
    // Keychain, System Settings, macOS prompts
    "com.apple.keychainaccess",
    "com.apple.systempreferences",
    "com.apple.SecurityAgent",
    "com.apple.LocalAuthentication.UIAgent",
    "com.apple.coreautha",
    "com.apple.UserNotificationCenter",
    "com.apple.loginwindow",
    // Password managers
    "com.apple.Passwords",
    "com.1password.1password",
    "com.agilebits.onepassword7",
    "com.agilebits.onepassword",
    "com.bitwarden.desktop",
    "org.keepassxc.keepassxc",
    "com.dashlane.dashlanephonefinal",
    "in.sinew.Enpass-Desktop",
    "me.proton.pass.electron",
    "com.lastpass.LastPass",
    "com.nordpass.macos.NordPass",
];

/// App names (case-insensitive, whole name), for apps whose bundle id is not listed or differs by edition.
pub const DENIED_NAMES: &[&str] = &[
    "Kite",
    "Terminal",
    "iTerm",
    "iTerm2",
    "Warp",
    "Ghostty",
    "Alacritty",
    "kitty",
    "WezTerm",
    "Hyper",
    "Tabby",
    "Script Editor",
    "AppleScript Editor",
    "Automator",
    "Automator Application Stub",
    "Shortcuts",
    "Folder Actions Setup",
    "Visual Studio Code",
    "Code",
    "Cursor",
    "Zed",
    "Xcode",
    "Raycast",
    "Alfred",
    "Keyboard Maestro",
    "Hammerspoon",
    "Termius",
    "Keychain Access",
    "System Settings",
    "System Preferences",
    "Passwords",
    "1Password",
    "1Password 7",
    "Bitwarden",
    "KeePassXC",
    "Dashlane",
    "Enpass",
    "Proton Pass",
    "LastPass",
    "NordPass",
];

/// Whether an agent must never drive the app with this bundle id and name. `extra`: the user's additions
/// (Settings › Computer Use), each a bundle id or an app name.
pub fn denied(bundle_id: &str, name: &str, extra: &[String]) -> bool {
    if bundle_id.trim().is_empty() && name.trim().is_empty() {
        return true;
    }
    let bundle_id = bundle_id.trim().to_lowercase();
    let name = name.trim().trim_end_matches(".app").to_lowercase();
    let bundle_match = |b: &str| {
        let b = b.trim().to_lowercase();
        !b.is_empty() && (bundle_id == b || bundle_id.starts_with(&format!("{b}.")))
    };
    let name_match = |n: &str| {
        let n = n.trim().trim_end_matches(".app").to_lowercase();
        !n.is_empty() && name == n
    };
    DENIED_BUNDLES.iter().any(|b| bundle_match(b))
        || DENIED_NAMES.iter().any(|n| name_match(n))
        || extra.iter().any(|e| bundle_match(e) || name_match(e))
}

/// Files that run code when opened: scripts, apps and installers, Automator and Shortcuts files, terminal settings.
pub const RUNNABLE: &[&str] = &[
    "command", "sh", "bash", "zsh", "csh", "ksh", "fish", "tool", "py", "pyc", "rb", "pl", "php", "js", "jar", "lua",
    "app", "scpt", "scptd", "applescript", "workflow", "action", "shortcut", "terminal", "pkg", "mpkg", "dmg",
    "prefpane", "osax", "kext", "plugin", "bundle", "service", "fileloc",
];

/// Whether `name` (a file name, or a path) runs code when opened: its extension is in [`RUNNABLE`], or it is an
/// existing file someone may execute.
pub fn runnable(name: &str) -> bool {
    let name = name.trim().trim_end_matches('/');
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    if !ext.contains('/') && RUNNABLE.contains(&ext.as_str()) {
        return true;
    }
    use std::os::unix::fs::PermissionsExt;
    name.starts_with('/') && std::fs::metadata(name).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Whether one `computer_key` combo ("cmd+o", "super+O", "o+command", "return") opens the selected item:
/// Return or Enter (with any modifiers), ⌘O, ⌘↓. Modifier names and order as kite-mcp's `parse_keys` takes them.
fn opening_combo(combo: &str) -> bool {
    let mut cmd = false;
    let mut key = String::new();
    for part in combo.to_lowercase().split('+') {
        match part.strip_prefix("arrow").unwrap_or(part) {
            "cmd" | "command" | "meta" | "super" => cmd = true,
            "shift" | "ctrl" | "control" | "alt" | "opt" | "option" => {}
            k => key = k.to_string(),
        }
    }
    matches!(key.as_str(), "return" | "enter" | "kp_enter" | "keypadenter") || (cmd && matches!(key.as_str(), "o" | "down"))
}

/// Whether the computer action opens what it acts on: a double click, a press, an opening key (also a typed line
/// break), or a menu item starting with "Open".
pub fn opens(tool: &str, args: &serde_json::Value) -> bool {
    match tool {
        "computer_click" => args["double"].as_bool() == Some(true),
        "computer_press" => true,
        "computer_type" => args["text"].as_str().is_some_and(|t| t.contains(['\n', '\r'])),
        "computer_key" => args["keys"].as_str().unwrap_or("").split_whitespace().any(opening_combo),
        "computer_menu" => args["path"].as_array().is_some_and(|p| p.iter().any(|i| i.as_str().is_some_and(|i| i.trim().to_lowercase().starts_with("open")))),
        _ => false,
    }
}

/// Apps whose opening gestures open files: there an action is refused when Kite cannot tell what it opens.
pub const FILE_BROWSERS: &[&str] = &["com.apple.finder"];

/// Why a computer action is refused because it would open or run a script or an executable; None: it would not.
/// `names`: what it acts on (the clicked or pressed element and the app's selected items: their names, values or
/// paths). `computer_open_app` takes an app's name or bundle id, never a path or a file.
pub fn runs_file(tool: &str, bundle_id: &str, args: &serde_json::Value, names: &[String]) -> Option<String> {
    if tool == "computer_open_app" {
        let given = [args["name"].as_str().unwrap_or(""), args["bundle_id"].as_str().unwrap_or("")];
        let file = given.iter().any(|g| g.contains(['/', '~']) || (runnable(g) && !g.to_lowercase().ends_with(".app")));
        return file.then(|| "computer_open_app opens apps by name or bundle id, never a file or a path".to_string());
    }
    if !opens(tool, args) {
        return None;
    }
    if let Some(n) = names.iter().find(|n| runnable(n)) {
        return Some(format!("Kite never lets agents open or run {:?} (a script, an app or an installer). Ask the user to do this step.", n.trim()));
    }
    let browser = FILE_BROWSERS.iter().any(|b| b.eq_ignore_ascii_case(bundle_id.trim()));
    (browser && names.iter().all(|n| n.trim().is_empty()))
        .then(|| "Kite cannot tell what this would open in the Finder, so it does not. Select one item first, or ask the user.".to_string())
}
