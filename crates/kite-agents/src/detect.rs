//! Find agent CLIs on this Mac. GUI apps get a tiny PATH, so the usual install dirs are searched too.
use crate::{AgentKind, Installed};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// (binary, ACP args). Claude Code and Codex have their own drivers. `agy` is Google Antigravity's CLI
/// (`~/.local/bin`; Antigravity.app itself ships no CLI).
const ACP_AGENTS: &[(&str, &[&str])] = &[
    ("agy", &["acp"]),
    ("gemini", &["--acp"]),
    ("opencode", &["acp"]),
    ("copilot", &["--acp"]),
    ("kimi", &["acp"]),
    ("qwen", &["--acp"]),
    ("goose", &["acp"]),
];

pub fn search_dirs() -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let mut dirs: Vec<PathBuf> = std::env::var("PATH").unwrap_or_default().split(':').map(PathBuf::from).collect();
    dirs.push("/opt/homebrew/bin".into());
    dirs.push("/usr/local/bin".into());
    for d in [".local/bin", ".npm-global/bin", ".bun/bin", ".claude/local", ".opencode/bin"] {
        dirs.push(home.join(d));
    }
    if let Ok(rd) = std::fs::read_dir(home.join(".nvm/versions/node")) {
        let mut nvm: Vec<PathBuf> = rd.flatten().map(|e| e.path().join("bin")).collect();
        nvm.sort();
        nvm.reverse(); // newest node first
        dirs.extend(nvm);
    }
    dirs
}

pub fn find(name: &str) -> anyhow::Result<PathBuf> {
    search_dirs()
        .into_iter()
        .map(|d| d.join(name))
        .find(|p| p.is_file())
        .ok_or_else(|| anyhow::anyhow!("{name} not found"))
}

pub fn detect() -> Vec<Installed> {
    let mut found: Vec<(AgentKind, PathBuf)> = Vec::new();
    if let Ok(p) = find("claude") {
        found.push((AgentKind::ClaudeCode, p));
    }
    if let Ok(p) = find("codex") {
        found.push((AgentKind::Codex, p));
    }
    for (bin, args) in ACP_AGENTS {
        if let Ok(p) = find(bin) {
            let mut command = vec![p.to_string_lossy().into_owned()];
            command.extend(args.iter().map(|a| a.to_string()));
            found.push((AgentKind::Acp { name: bin.to_string(), command }, p));
        }
    }
    std::thread::scope(|s| {
        let handles: Vec<_> = found
            .into_iter()
            .map(|(kind, path)| {
                s.spawn(move || {
                    let version = run(&path, &["--version"]).map(|(_, out)| first_line(&out)).unwrap_or_default();
                    let signed_in = signed_in(&kind, &path);
                    Installed { kind, path, version, signed_in }
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

fn signed_in(kind: &AgentKind, path: &Path) -> Option<bool> {
    match kind {
        AgentKind::ClaudeCode => {
            // Through the login shell, as sessions start: a `claude` shell function may pick the config dir.
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
            let (_, out) = run(Path::new(&shell), &["-lic", "\"$0\" \"$@\"", "claude", "auth", "status"])?;
            let v: serde_json::Value = serde_json::from_str(&out).ok()?;
            v["loggedIn"].as_bool()
        }
        AgentKind::Codex => run(path, &["login", "status"]).map(|(ok, out)| ok && out.contains("Logged in")),
        // The sign-in lives in the Keychain (`~/.gemini/antigravity-acp/acp_token.json` is only an old token it
        // imported once), so ask: `agy usage` fails with "Please sign in ..." when signed out. Other failures
        // (offline): unknown.
        AgentKind::Acp { name, .. } if name == "agy" => match run(path, &["usage"])? {
            (true, _) => Some(true),
            (false, out) if out.to_ascii_lowercase().contains("sign in") => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn first_line(s: &str) -> String {
    s.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string()
}

/// Run with a 10 s limit. Returns (success, stdout + stderr).
fn run(path: &Path, args: &[&str]) -> Option<(bool, String)> {
    let out_file = tempfile_path();
    let f = std::fs::File::create(&out_file).ok()?;
    let mut child = Command::new(path)
        .args(args)
        .env("PATH", crate::proc::path_env(path))
        .stdin(Stdio::null())
        .stdout(f.try_clone().ok()?)
        .stderr(f)
        .spawn()
        .ok()?;
    let start = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait().ok()? {
            break Some(st);
        }
        if start.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let out = std::fs::read_to_string(&out_file).unwrap_or_default();
    let _ = std::fs::remove_file(&out_file);
    Some((status?.success(), out))
}

fn tempfile_path() -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().join(format!("kite-detect-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn detect_runs() {
        // Machine dependent: only checks that it does not hang or panic.
        for i in super::detect() {
            println!("{:?} {} {:?} {:?}", i.kind, i.version, i.signed_in, i.path);
        }
    }
}
