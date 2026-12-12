//! Kite's Bin: what agents delete goes to `~/Kite/.bin/<YYYY-MM-DD>/<secs>-<n>-<name>`, next to a
//! `<same>.kite-bin.json` with the original path, for 30 days. Kite's own `delete_file` tool moves files here,
//! and an approved `rm` can be rewritten to move its files here instead (`bin_command`).
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const KEEP_DAYS: u64 = 30;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// `<day>/<file name>` inside the bin.
    pub id: String,
    pub original: String,
    /// Unix seconds.
    pub deleted_at: u64,
}

/// `~/Kite/.bin`.
pub fn root() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Kite/.bin")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

/// `YYYY-MM-DD` (UTC) of unix seconds.
pub fn day(secs: u64) -> String {
    // Howard Hinnant's civil_from_days.
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A place in the bin for `original` (absolute), with its metadata already written.
pub fn slot(root: &Path, original: &Path) -> anyhow::Result<PathBuf> {
    let secs = now();
    let dir = root.join(day(secs));
    std::fs::create_dir_all(&dir)?;
    let name = original.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "item".into());
    let dest = dir.join(format!("{secs}-{}-{name}", NEXT.fetch_add(1, Ordering::Relaxed)));
    let meta = serde_json::json!({"original": original.display().to_string(), "deleted_at": secs});
    std::fs::write(meta_path(&dest), meta.to_string())?;
    Ok(dest)
}

const META: &str = ".kite-bin.json";

fn meta_path(item: &Path) -> PathBuf {
    let mut p = item.as_os_str().to_owned();
    p.push(META);
    PathBuf::from(p)
}

/// The item a metadata file describes, or None for anything else.
fn item_of(meta: &Path) -> Option<PathBuf> {
    let s = meta.to_str()?;
    s.strip_suffix(META).map(PathBuf::from)
}

/// Move a file or folder into the bin. Returns where it went.
pub fn move_to_bin(root: &Path, path: &Path) -> anyhow::Result<PathBuf> {
    let original = original_path(path)?;
    let dest = slot(root, &original)?;
    if let Err(e) = std::fs::rename(&original, &dest) {
        let _ = std::fs::remove_file(meta_path(&dest));
        return Err(e.into());
    }
    Ok(dest)
}

fn original_path(path: &Path) -> std::io::Result<PathBuf> {
    if path.is_symlink() {
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        Ok(parent.canonicalize()?.join(path.file_name().unwrap()))
    } else {
        path.canonicalize()
    }
}

/// Everything in the bin, newest first.
pub fn list(root: &Path) -> Vec<Entry> {
    let mut out = Vec::new();
    for day in std::fs::read_dir(root).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(day.path()).into_iter().flatten().flatten() {
            let p = f.path();
            let Some(item) = item_of(&p) else { continue };
            let Ok(text) = std::fs::read_to_string(&p) else { continue };
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
            // An `rm` rewritten to `mv` that then failed leaves metadata with no item.
            if !item.exists() && item.symlink_metadata().is_err() {
                continue;
            }
            out.push(Entry {
                id: format!("{}/{}", day.file_name().to_string_lossy(), item.file_name().unwrap().to_string_lossy()),
                original: v["original"].as_str().unwrap_or("").to_string(),
                deleted_at: v["deleted_at"].as_u64().unwrap_or(0),
            });
        }
    }
    out.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at).then(b.id.cmp(&a.id)));
    out
}

fn item(root: &Path, id: &str) -> anyhow::Result<PathBuf> {
    if id.split('/').count() != 2 || id.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
        anyhow::bail!("bad bin id {id}");
    }
    Ok(root.join(id))
}

/// Put an item back where it was. Fails when something else is there now.
pub fn restore(root: &Path, id: &str) -> anyhow::Result<PathBuf> {
    let src = item(root, id)?;
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(meta_path(&src))?)?;
    let original = PathBuf::from(v["original"].as_str().unwrap_or(""));
    if original.as_os_str().is_empty() || original.symlink_metadata().is_ok() {
        anyhow::bail!("{} already exists", original.display());
    }
    if let Some(dir) = original.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::rename(&src, &original)?;
    std::fs::remove_file(meta_path(&src))?;
    Ok(original)
}

fn remove(p: &Path) -> std::io::Result<()> {
    if p.is_dir() && !p.is_symlink() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    }
}

/// Delete for good the items older than `days` (and leftover metadata). Returns how many items went.
pub fn purge(root: &Path, days: u64) -> usize {
    let cutoff = now().saturating_sub(days * 86_400);
    let mut n = 0;
    for day in std::fs::read_dir(root).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(day.path()).into_iter().flatten().flatten() {
            let p = f.path();
            let Some(item) = item_of(&p) else { continue };
            let at = std::fs::read_to_string(&p)
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|v| v["deleted_at"].as_u64())
                .unwrap_or(0);
            if at <= cutoff {
                if remove(&item).is_ok() {
                    n += 1;
                }
                let _ = std::fs::remove_file(&p);
            }
        }
        let _ = std::fs::remove_dir(day.path()); // only when empty
    }
    n
}

/// Delete everything in the bin.
pub fn empty(root: &Path) -> usize {
    let n = list(root).len();
    let _ = std::fs::remove_dir_all(root);
    n
}

/// The paths of a plain `rm [flags] path...`, or None when the command is anything else
/// (pipes, `;`, `&&`, variables, globs, escapes...).
pub fn rm_paths(cmd: &str) -> Option<Vec<String>> {
    if cmd.contains(['\\', '$', '`', ';', '|', '&', '<', '>', '(', ')', '*', '?', '[', '{', '\n', '~']) {
        return None;
    }
    let words = split_words(cmd)?;
    let (prog, rest) = words.split_first()?;
    if prog != "rm" && prog != "/bin/rm" {
        return None;
    }
    let mut paths = Vec::new();
    let mut flags_done = false;
    for w in rest {
        if !flags_done && w == "--" {
            flags_done = true;
        } else if !flags_done && w.starts_with('-') {
            if !w[1..].chars().all(|c| "rRfvid".contains(c)) || w.len() < 2 {
                return None;
            }
        } else {
            paths.push(w.clone());
        }
    }
    (!paths.is_empty()).then_some(paths)
}

/// Whitespace-split with plain '...' and "..." quoting.
fn split_words(cmd: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    for ch in cmd.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => cur.push(ch),
            None if ch == '\'' || ch == '"' => {
                quote = Some(ch);
                started = true;
            }
            None if ch.is_whitespace() => {
                if started {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            None => {
                cur.push(ch);
                started = true;
            }
        }
    }
    if quote.is_some() {
        return None;
    }
    if started {
        out.push(cur);
    }
    Some(out)
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// `rm -rf a b` (run in `cwd`) -> `mv -- '/abs/a' '<bin slot>' && mv -- '/abs/b' '<bin slot>'`. The bin's
/// metadata is written now; an item whose `mv` fails is not listed. None when `cmd` is not a plain rm
/// or a path does not exist.
pub fn bin_command(root: &Path, cmd: &str, cwd: &Path) -> Option<String> {
    let paths = rm_paths(cmd)?;
    let mut parts = Vec::new();
    for p in paths {
        let abs = original_path(&cwd.join(&p)).ok()?;
        let dest = slot(root, &abs).ok()?;
        parts.push(format!("mv -- {} {}", sh_quote(&abs.to_string_lossy()), sh_quote(&dest.to_string_lossy())));
    }
    Some(parts.join(" && "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binning_a_symlink_keeps_its_target() {
        let d = tmp("symlinks");
        let root = d.join("bin");
        let target = d.join("target");
        std::fs::write(&target, "keep").unwrap();
        for (name, command) in [("direct", false), ("shell", true), ("dangling", false)] {
            let link = d.join(name);
            let points_to = if name == "dangling" { d.join("missing") } else { target.clone() };
            std::os::unix::fs::symlink(&points_to, &link).unwrap();
            if command {
                let cmd = bin_command(&root, "rm shell", &d).unwrap();
                assert!(std::process::Command::new("/bin/sh").args(["-c", &cmd]).status().unwrap().success());
            } else {
                let dest = move_to_bin(&root, &link).unwrap();
                assert!(dest.is_symlink());
            }
            assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep");
            assert!(!link.is_symlink());
            let entry = list(&root).into_iter().find(|e| e.original == link.to_string_lossy()).unwrap();
            assert_eq!(restore(&root, &entry.id).unwrap(), link);
            assert_eq!(std::fs::read_link(&link).unwrap(), points_to);
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kite-bin-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::canonicalize(&d).unwrap()
    }

    #[test]
    fn days() {
        assert_eq!(day(0), "1970-01-01");
        assert_eq!(day(1_709_164_800), "2024-02-29");
        assert_eq!(day(1_796_428_800), "2026-12-05");
    }

    #[test]
    fn move_list_restore() {
        let d = tmp("restore");
        let root = d.join("bin");
        let f = d.join("notes.txt");
        std::fs::write(&f, "hi").unwrap();
        let sub = d.join("dir");
        std::fs::create_dir_all(sub.join("x")).unwrap();
        move_to_bin(&root, &f).unwrap();
        move_to_bin(&root, &sub).unwrap();
        assert!(!f.exists() && !sub.exists());
        let items = list(&root);
        assert_eq!(items.len(), 2);
        let e = items.iter().find(|e| e.original == f.display().to_string()).unwrap();
        assert_eq!(restore(&root, &e.id).unwrap(), f);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "hi");
        assert_eq!(list(&root).len(), 1);
        // Restoring over something that exists fails and keeps the item.
        std::fs::create_dir_all(&sub).unwrap();
        let e = list(&root).remove(0);
        assert!(restore(&root, &e.id).is_err());
        assert!(restore(&root, "../../etc").is_err());
        assert_eq!(empty(&root), 1);
        assert!(list(&root).is_empty());
    }

    #[test]
    fn purge_old_items() {
        let d = tmp("purge");
        let root = d.join("bin");
        let f = d.join("a.txt");
        std::fs::write(&f, "a").unwrap();
        let dest = move_to_bin(&root, &f).unwrap();
        assert_eq!(purge(&root, KEEP_DAYS), 0);
        // Make it 31 days old.
        let old = now() - 31 * 86_400;
        std::fs::write(meta_path(&dest), serde_json::json!({"original": f, "deleted_at": old}).to_string()).unwrap();
        assert_eq!(purge(&root, KEEP_DAYS), 1);
        assert!(!dest.exists() && list(&root).is_empty());
    }

    #[test]
    fn rm_rewrite() {
        assert_eq!(rm_paths("rm -rf build 'my file.txt'"), Some(vec!["build".into(), "my file.txt".into()]));
        assert_eq!(rm_paths("rm -- -x"), Some(vec!["-x".into()]));
        for bad in ["rm *.log", "rm a; ls", "rm $HOME", "rm -rf a && b", "ls a", "rm", "rm --no-preserve-root /", "rm ~/x"] {
            assert_eq!(rm_paths(bad), None, "{bad}");
        }
        let d = tmp("rewrite");
        let root = d.join("bin");
        std::fs::write(d.join("a b.txt"), "x").unwrap();
        let cmd = bin_command(&root, "rm -f 'a b.txt'", &d).unwrap();
        assert!(cmd.starts_with(&format!("mv -- '{}/a b.txt' '{}/", d.display(), root.display())), "{cmd}");
        assert!(list(&root).is_empty(), "nothing moved yet");
        let ok = std::process::Command::new("/bin/sh").arg("-c").arg(&cmd).status().unwrap().success();
        assert!(ok);
        assert_eq!(list(&root).len(), 1);
        assert!(bin_command(&root, "rm missing.txt", &d).is_none());
    }
}
