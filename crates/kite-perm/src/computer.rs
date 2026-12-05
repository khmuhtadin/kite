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
    "com.apple.shortcuts",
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
    "Automator",
    "Shortcuts",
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
