//! Downloads: CEF's download handler saves to ~/Downloads (no dialog), with
//! progress, cancel, open and reveal in Finder. Finished downloads are kept in
//! `<data>/downloads.json` (not those of private tabs).
//! Publishes `kite.downloads`: { { id, name, path, url, received, total, state } } newest first;
//! state: "progress" | "done" | "canceled" | "failed".
use crate::tabs::TabId;
use cef::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
struct Download {
    id: u32,
    name: String,
    path: String,
    url: String,
    received: i64,
    total: i64,
    state: String,
    #[serde(skip)]
    private: bool,
}

thread_local! {
    static LIST: RefCell<Vec<Download>> = const { RefCell::new(Vec::new()) };
    /// Cancel handles of running downloads.
    static RUNNING: RefCell<HashMap<u32, DownloadItemCallback>> = RefCell::new(HashMap::new());
}

fn file() -> PathBuf {
    crate::data_dir().join("downloads.json")
}

pub fn install() {
    let saved: Vec<Download> =
        std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    LIST.with(|l| *l.borrow_mut() = saved);
    publish();
}

fn publish() {
    let list = LIST.with(|l| serde_json::to_value(&*l.borrow()).unwrap());
    crate::pages::publish("kite.downloads", list);
}

fn save() {
    let list: Vec<Download> = LIST.with(|l| l.borrow().iter().filter(|d| !d.private && d.state != "progress").cloned().collect());
    let _ = std::fs::write(file(), serde_json::to_vec(&list).unwrap());
}

/// `dir/name`, or `name (1).ext`, `name (2).ext`... when taken.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let name = if name.is_empty() { "download" } else { name };
    let name = name.replace('/', "_");
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.clone(), String::new()),
    };
    let mut path = dir.join(&name);
    let mut n = 1;
    while path.exists() {
        path = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    path
}

pub fn cancel(id: u32) {
    if let Some(callback) = RUNNING.with(|r| r.borrow_mut().remove(&id)) {
        callback.cancel();
    }
}

/// Open the file, or show it in Finder (`reveal`).
pub fn open(id: u32, reveal: bool) {
    let Some(path) = LIST.with(|l| l.borrow().iter().find(|d| d.id == id).map(|d| d.path.clone())) else { return };
    let mut cmd = std::process::Command::new("/usr/bin/open");
    if reveal {
        cmd.arg("-R");
    }
    if let Err(e) = cmd.arg(&path).spawn() {
        eprintln!("kite: open {path}: {e}");
    }
}

/// Forget every finished download.
pub fn clear() {
    LIST.with(|l| l.borrow_mut().retain(|d| d.state == "progress"));
    save();
    publish();
}

wrap_download_handler! {
    pub struct KiteDownloads {
        tab: TabId,
    }

    impl DownloadHandler {
        // The binding's default answers 0, which refuses every download.
        fn can_download(&self, _browser: Option<&mut Browser>, _url: Option<&CefString>, _method: Option<&CefString>) -> i32 {
            1
        }

        fn on_before_download(
            &self,
            _browser: Option<&mut Browser>,
            item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> i32 {
            let (Some(item), Some(callback)) = (item, callback) else { return 0 };
            // Settings › General › Downloads: the folder, and whether macOS's save panel asks first.
            let downloads = crate::browser_prefs::download_dir();
            let name = suggested_name.map(|n| n.to_string()).unwrap_or_default();
            let path = unique_path(&downloads, &name);
            let ask = crate::browser_prefs::download_ask();
            callback.cont(Some(&CefString::from(path.to_string_lossy().as_ref())), ask as i32);
            let download = Download {
                id: item.id(),
                name: path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                path: path.to_string_lossy().to_string(),
                url: CefString::from(&item.url()).to_string(),
                received: 0,
                total: item.total_bytes(),
                state: "progress".into(),
                private: crate::private::is_private(self.tab),
            };
            LIST.with(|l| l.borrow_mut().insert(0, download));
            publish();
            1
        }

        fn on_download_updated(&self, _browser: Option<&mut Browser>, item: Option<&mut DownloadItem>, callback: Option<&mut DownloadItemCallback>) {
            let Some(item) = item else { return };
            let id = item.id();
            let state = if item.is_complete() == 1 {
                "done"
            } else if item.is_canceled() == 1 {
                "canceled"
            } else if item.is_interrupted() == 1 {
                "failed"
            } else {
                "progress"
            };
            if state == "progress" {
                if let Some(callback) = callback {
                    RUNNING.with(|r| r.borrow_mut().insert(id, callback.clone()));
                }
            } else {
                RUNNING.with(|r| r.borrow_mut().remove(&id));
            }
            let mut finished = None;
            LIST.with(|l| {
                if let Some(d) = l.borrow_mut().iter_mut().find(|d| d.id == id) {
                    if d.state == "progress" && state != "progress" {
                        finished = Some(d.name.clone());
                    }
                    // The save panel may have put it elsewhere, under another name.
                    let full = CefString::from(&item.full_path()).to_string();
                    if !full.is_empty() && full != d.path {
                        d.name = std::path::Path::new(&full).file_name().unwrap_or_default().to_string_lossy().to_string();
                        d.path = full;
                    }
                    d.received = item.received_bytes();
                    d.total = item.total_bytes();
                    d.state = state.into();
                }
            });
            if let Some(name) = finished {
                save();
                let (text, kind) = match state {
                    "done" => (format!("Downloaded {name}"), "success"),
                    "canceled" => (format!("Canceled {name}"), "info"),
                    _ => (format!("Download of {name} failed"), "error"),
                };
                crate::engine::run_after(std::time::Duration::ZERO, move || {
                    crate::agent_runner::notice(json!({"text": text, "kind": kind}));
                });
            }
            publish();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::unique_path;

    #[test]
    fn unique_names() {
        let dir = std::env::temp_dir().join(format!("kite-dl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(unique_path(&dir, "a.pdf"), dir.join("a.pdf"));
        std::fs::write(dir.join("a.pdf"), "").unwrap();
        assert_eq!(unique_path(&dir, "a.pdf"), dir.join("a (1).pdf"));
        assert_eq!(unique_path(&dir, ""), dir.join("download"));
        assert_eq!(unique_path(&dir, "../x"), dir.join(".._x"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
