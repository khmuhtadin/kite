//! "Use Kite with Claude Code / Codex": register Kite's MCP bridge (`<exe> mcp`) and the kite-browser
//! skill in the user's own agent config, and take them out again. `home` is the user's home folder (a
//! temp folder in tests); nothing else of the user's config is touched.
use anyhow::{bail, Context};
use std::path::{Path, PathBuf};
use std::process::Command;

const SKILL: &str = "kite-browser";

/// The entry-point skill other agents get (it tells them to run `kite guide`).
pub const SKILL_MD: &str = include_str!("../../kite-app/skills/external/kite-browser/SKILL.md");

/// Claude Code: `claude mcp add --scope user kite -- <exe> mcp` through the login shell (a `claude` shell
/// function may pick CLAUDE_CONFIG_DIR), and the skill in that config dir's `skills/`.
pub fn connect_claude(home: &Path, exe: &Path) -> anyhow::Result<()> {
    let dir = claude(home, exe, "claude mcp remove --scope user kite >/dev/null 2>&1; claude mcp add --scope user kite -- \"$0\" mcp")?;
    write_skill(&dir.join("skills"), SKILL_MD)
}

pub fn disconnect_claude(home: &Path, exe: &Path) -> anyhow::Result<()> {
    let dir = claude(home, exe, "claude mcp remove --scope user kite >/dev/null 2>&1; true")?;
    remove_skill(&dir.join("skills"))
}

/// Run `script` in the user's login shell with `$0` = exe. Returns the Claude config dir it used.
fn claude(home: &Path, exe: &Path, script: &str) -> anyhow::Result<PathBuf> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let script = format!("{script} || exit 1; printf '\\nKITE_DIR=%s\\n' \"${{CLAUDE_CONFIG_DIR:-$HOME/.claude}}\"");
    let out = Command::new(shell).args(["-lic", &script]).arg(exe).env("HOME", home).stdin(std::process::Stdio::null()).output()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let Some(dir) = text.lines().rev().find_map(|l| l.strip_prefix("KITE_DIR=")) else {
        bail!("claude mcp failed: {}{}", text.trim(), String::from_utf8_lossy(&out.stderr).trim());
    };
    Ok(PathBuf::from(dir))
}

/// `$CODEX_HOME/config.toml`, else `~/.codex/config.toml`.
pub fn codex_config(home: &Path) -> PathBuf {
    match std::env::var_os("CODEX_HOME") {
        Some(dir) => PathBuf::from(dir).join("config.toml"),
        None => home.join(".codex/config.toml"),
    }
}

/// Codex: a `[mcp_servers.kite]` table appended to config.toml, and the skill in `~/.agents/skills`
/// (Codex's user skills folder).
pub fn connect_codex(home: &Path, exe: &Path) -> anyhow::Result<()> {
    let path = codex_config(home);
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut text = without_kite(&text);
    if !text.is_empty() && !text.ends_with("\n\n") {
        text.push_str(if text.ends_with('\n') { "\n" } else { "\n\n" });
    }
    let exe = exe.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
    text.push_str(&format!("[mcp_servers.kite]\ncommand = \"{exe}\"\nargs = [\"mcp\"]\ntool_timeout_sec = 3600\n"));
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
    write_skill(&home.join(".agents/skills"), SKILL_MD)
}

/// `kite guide --install-skill`: the skill into Claude Code's skills (its config dir from the login shell)
/// and Codex's `~/.agents/skills`. Returns the folders written.
pub fn install_skill(home: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let dirs = vec![claude(home, Path::new("kite"), "true")?.join("skills"), home.join(".agents/skills")];
    for dir in &dirs {
        write_skill(dir, SKILL_MD)?;
    }
    Ok(dirs.iter().map(|d| d.join(SKILL)).collect())
}

/// Where the skill may be installed, cheaply (no login shell): `$CLAUDE_CONFIG_DIR` or `~/.claude`, and `~/.agents`.
pub fn skill_paths(home: &Path) -> Vec<PathBuf> {
    let claude = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| home.join(".claude"));
    vec![claude.join("skills").join(SKILL).join("SKILL.md"), home.join(".agents/skills").join(SKILL).join("SKILL.md")]
}

/// The `version:` of a SKILL.md's front matter; 0 without one (the old skills had none).
pub fn skill_version(text: &str) -> u32 {
    text.lines().take_while(|l| !l.starts_with("# ")).find_map(|l| l.strip_prefix("version:")).and_then(|v| v.trim().parse().ok()).unwrap_or(0)
}

/// The installed skills (of `paths`) older than [`SKILL_MD`]. Missing files are not outdated.
pub fn outdated_skills(paths: &[PathBuf]) -> Vec<PathBuf> {
    let bundled = skill_version(SKILL_MD);
    paths.iter().filter(|p| std::fs::read_to_string(p).is_ok_and(|t| skill_version(&t) < bundled)).cloned().collect()
}

pub fn disconnect_codex(home: &Path) -> anyhow::Result<()> {
    let path = codex_config(home);
    if let Ok(text) = std::fs::read_to_string(&path) {
        std::fs::write(&path, without_kite(&text).trim_end().to_string() + "\n")?;
    }
    remove_skill(&home.join(".agents/skills"))
}

pub fn codex_connected(home: &Path) -> bool {
    std::fs::read_to_string(codex_config(home)).is_ok_and(|t| t.lines().any(|l| l.trim() == "[mcp_servers.kite]"))
}

/// config.toml without `[mcp_servers.kite]` and its sub-tables (`[mcp_servers.kite.env]`).
fn without_kite(text: &str) -> String {
    let mut out = String::new();
    let mut skip = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            skip = t == "[mcp_servers.kite]" || t.starts_with("[mcp_servers.kite.");
        }
        if !skip {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn write_skill(skills: &Path, text: &str) -> anyhow::Result<()> {
    let dir = skills.join(SKILL);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("SKILL.md"), text)?;
    Ok(())
}

fn remove_skill(skills: &Path) -> anyhow::Result<()> {
    let dir = skills.join(SKILL);
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_home(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kite-external-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    #[test]
    fn codex_keeps_the_rest_of_the_config() {
        if std::env::var_os("CODEX_HOME").is_some() {
            eprintln!("SKIP: CODEX_HOME is set");
            return;
        }
        let home = temp_home("codex");
        let config = home.join(".codex/config.toml");
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        let before = "model = \"gpt-5\"\n\n[mcp_servers.other]\ncommand = \"x\"\n";
        std::fs::write(&config, before).unwrap();
        let exe = Path::new("/Applications/Kite.app/Contents/MacOS/Kite");
        connect_codex(&home, exe).unwrap();
        connect_codex(&home, exe).unwrap();
        let text = std::fs::read_to_string(&config).unwrap();
        assert_eq!(text.matches("[mcp_servers.kite]").count(), 1, "{text}");
        assert!(text.starts_with(before) && text.contains("command = \"/Applications/Kite.app/Contents/MacOS/Kite\"\nargs = [\"mcp\"]\ntool_timeout_sec = 3600"), "{text}");
        assert!(codex_connected(&home));
        assert_eq!(std::fs::read_to_string(home.join(".agents/skills/kite-browser/SKILL.md")).unwrap(), SKILL_MD);
        // A sub-table the user added goes too; the table after it stays.
        std::fs::write(&config, format!("{text}\n[mcp_servers.kite.env]\nA = \"1\"\n\n[profiles.x]\nmodel = \"y\"\n")).unwrap();
        disconnect_codex(&home).unwrap();
        let text = std::fs::read_to_string(&config).unwrap();
        assert!(!codex_connected(&home) && !text.contains("kite"), "{text}");
        assert!(text.starts_with(before.trim_end()) && text.contains("[profiles.x]\nmodel = \"y\""), "{text}");
        assert!(!home.join(".agents/skills/kite-browser").exists());
    }

    /// Runs the real `claude` CLI against a temp HOME and CLAUDE_CONFIG_DIR (skipped without it).
    #[test]
    fn claude_in_a_temp_config() {
        let home = temp_home("claude");
        let config = home.join("claude-config");
        // SAFETY: no other test reads these variables; the child inherits them.
        // /bin/sh: no zsh rc file (and no `claude` function) can point it at the real config.
        unsafe {
            std::env::set_var("CLAUDE_CONFIG_DIR", &config);
            std::env::set_var("SHELL", "/bin/sh");
        }
        // `kite guide --install-skill` needs no `claude`, only the login shell's CLAUDE_CONFIG_DIR.
        let written = install_skill(&home).unwrap();
        assert_eq!(written, vec![config.join("skills/kite-browser"), home.join(".agents/skills/kite-browser")]);
        for dir in &written {
            assert_eq!(std::fs::read_to_string(dir.join("SKILL.md")).unwrap(), SKILL_MD);
        }
        // The test's own login shell finds `claude` through PATH; the temp HOME has no rc files.
        let found = Command::new("sh").args(["-c", "command -v claude"]).output().is_ok_and(|o| o.status.success());
        if !found {
            eprintln!("SKIP: claude not on PATH");
            return;
        }
        let exe = Path::new("/Applications/Kite.app/Contents/MacOS/Kite");
        connect_claude(&home, exe).unwrap();
        let json = std::fs::read_to_string(config.join(".claude.json")).unwrap();
        assert!(json.contains("\"kite\"") && json.contains("/Applications/Kite.app/Contents/MacOS/Kite"), "{json}");
        assert_eq!(std::fs::read_to_string(config.join("skills/kite-browser/SKILL.md")).unwrap(), SKILL_MD);
        disconnect_claude(&home, exe).unwrap();
        let json = std::fs::read_to_string(config.join(".claude.json")).unwrap();
        assert!(!json.contains("Kite.app"), "{json}");
        assert!(!config.join("skills/kite-browser").exists());
    }

    #[test]
    fn skill_versions() {
        assert_eq!(skill_version(SKILL_MD), 1, "the bundled skill has a version");
        assert_eq!(skill_version("---\nname: kite-browser\nversion: 7\n---\n# Kite\nversion: 9\n"), 7);
        assert_eq!(skill_version("---\nname: kite-browser\n---\n# Using Kite\n"), 0, "the old internal skill");
        let home = temp_home("versions");
        let (old, same, missing) = (home.join("old.md"), home.join("same.md"), home.join("missing.md"));
        std::fs::write(&old, "---\nname: kite-browser\n---\n").unwrap();
        std::fs::write(&same, SKILL_MD).unwrap();
        assert_eq!(outdated_skills(&[old.clone(), same, missing]), vec![old]);
    }
}
