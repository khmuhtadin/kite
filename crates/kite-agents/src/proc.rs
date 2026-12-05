//! Child process with JSON lines on stdin/stdout.
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};

pub struct Proc {
    pub child: Child,
    pub stdin: Arc<Mutex<ChildStdin>>,
    pub stdout: BufReader<ChildStdout>,
    /// Last few KB of stderr, for error messages.
    pub stderr: Arc<Mutex<String>>,
}

/// PATH for a child: its own dir first (node CLIs need `node` next to them), then the usual dirs.
pub fn path_env(bin: &Path) -> String {
    let mut dirs = vec![bin.parent().unwrap_or(Path::new("/")).to_path_buf()];
    dirs.extend(crate::detect::search_dirs());
    dirs.extend(["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(Into::into));
    dirs.iter().map(|d| d.to_string_lossy()).collect::<Vec<_>>().join(":")
}

/// Run `cmd` through the user's login shell (`$SHELL -lic '"$0" "$@"' cmd...`), so shell functions and
/// the env set in rc files apply (e.g. a `claude` function exporting CLAUDE_CONFIG_DIR). `cmd[0]` may be a
/// bare name. The child leads its own process group, so `kill_group` ends the agent and everything it started.
///
/// Trust assumption: the login shell may wrap the agent (an alias or function), and Kite cannot see the
/// final command line, so it cannot refuse one that adds bypass flags (`--dangerously-skip-permissions`,
/// `--yolo`). The user's rc files are trusted for that; Kite itself never passes a bypass flag, Claude
/// always gets `--permission-mode default`, and agents writing to rc files or agent config need an
/// approval every time (kite-perm WriteConfig).
pub fn spawn(cmd: &[String], cwd: &Path, env: &[(&str, String)]) -> anyhow::Result<Proc> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let mut c = Command::new(&shell);
    c.args(["-lic", "\"$0\" \"$@\""])
        .args(cmd)
        .process_group(0)
        .current_dir(cwd)
        .env("PATH", path_env(Path::new(&cmd[0])))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        c.env(k, v);
    }
    only_std_fds(&mut c);
    let mut child = c.spawn().map_err(|e| anyhow::anyhow!("spawn {}: {e}", cmd[0]))?;
    let stdin = Arc::new(Mutex::new(child.stdin.take().unwrap()));
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let stderr = Arc::new(Mutex::new(String::new()));
    let mut err_pipe = child.stderr.take().unwrap();
    let tail = stderr.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = err_pipe.read(&mut buf) {
            if n == 0 {
                break;
            }
            let mut t = tail.lock().unwrap();
            t.push_str(&String::from_utf8_lossy(&buf[..n]));
            if t.len() > 8192 {
                let cut = t.len() - 4096;
                let cut = (cut..t.len()).find(|i| t.is_char_boundary(*i)).unwrap();
                t.drain(..cut);
            }
        }
    });
    Ok(Proc { child, stdin, stdout, stderr })
}

/// The child gets stdin/out/err only. The host app (Chromium) holds many descriptors without
/// close-on-exec; an agent that inherits them keeps the host's IPC channels open after their
/// other end is gone, and the browser hangs waiting for them to close.
pub fn only_std_fds(c: &mut Command) -> &mut Command {
    unsafe extern "C" {
        fn close(fd: i32) -> i32;
        fn getdtablesize() -> i32;
    }
    // Runs in the child between fork and exec: close() only (async-signal-safe).
    unsafe {
        c.pre_exec(|| {
            for fd in 3..getdtablesize() {
                close(fd);
            }
            Ok(())
        })
    }
}

/// SIGTERM the process group led by `pid` (see `spawn`).
pub fn kill_group(pid: u32) {
    // stderr off: a group that already ended makes kill print "Operation not permitted".
    let _ = Command::new("/bin/kill").args(["-TERM", &format!("-{pid}")]).stderr(Stdio::null()).status();
}

pub fn write_json(stdin: &Mutex<ChildStdin>, v: &Value) -> anyhow::Result<()> {
    let mut line = serde_json::to_string(v)?;
    line.push('\n');
    let mut w = stdin.lock().unwrap();
    w.write_all(line.as_bytes())?;
    w.flush()?;
    Ok(())
}

/// Next JSON line. Non-JSON lines (logs) are skipped. None at EOF.
pub fn read_json(r: &mut impl BufRead) -> Option<Value> {
    let mut line = String::new();
    loop {
        line.clear();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if let Ok(v) = serde_json::from_str(line.trim()) {
            return Some(v);
        }
    }
}

/// Read until the JSON-RPC response with this id, skipping notifications.
pub fn wait_result(r: &mut impl BufRead, id: u64) -> anyhow::Result<Value> {
    while let Some(v) = read_json(r) {
        if v["id"] == id && v.get("method").is_none() {
            if let Some(err) = v.get("error") {
                anyhow::bail!("{}", err["message"].as_str().unwrap_or("error"));
            }
            return Ok(v["result"].clone());
        }
    }
    anyhow::bail!("agent exited during startup")
}

pub fn id_str(id: &Value) -> String {
    match id {
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

/// Message for a process that ended without finishing the turn.
pub fn exit_error(stderr: &Mutex<String>) -> String {
    let tail = stderr.lock().unwrap();
    let tail = tail.trim();
    let mut start = tail.len().saturating_sub(1000);
    while !tail.is_char_boundary(start) {
        start += 1;
    }
    format!("agent process exited: {}", &tail[start..])
}
