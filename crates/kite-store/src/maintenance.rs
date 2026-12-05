use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::Store;

impl Store {
    /// VACUUM when more than a quarter of the file is free pages. Returns true if it vacuumed.
    pub fn vacuum_if_needed(&self) -> anyhow::Result<bool> {
        let pages: i64 = self.conn.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        let free: i64 = self
            .conn
            .query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
        if free == 0 || free * 4 < pages {
            return Ok(false);
        }
        self.conn.execute_batch("VACUUM")?;
        Ok(true)
    }
}

/// Delete the oldest entries (files or whole folders) directly inside `dir`
/// until the total size is at most `max_bytes`. Returns how many entries were deleted.
pub fn prune_dir(dir: &Path, max_bytes: u64) -> anyhow::Result<usize> {
    let mut entries: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let modified = fs::metadata(&path)?.modified()?;
        entries.push((modified, size_of(&path)?, path));
    }
    entries.sort();

    let mut total: u64 = entries.iter().map(|e| e.1).sum();
    let mut deleted = 0;
    for (_, size, path) in entries {
        if total <= max_bytes {
            break;
        }
        if path.is_dir() {
            fs::remove_dir_all(&path)?;
        } else {
            fs::remove_file(&path)?;
        }
        total -= size;
        deleted += 1;
    }
    Ok(deleted)
}

fn size_of(path: &Path) -> anyhow::Result<u64> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() {
        return Ok(meta.len());
    }
    let mut total = 0;
    for entry in fs::read_dir(path)? {
        total += size_of(&entry?.path())?;
    }
    Ok(total)
}
