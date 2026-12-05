//! One Kite at a time: the first holds a lock on `<data>/kite.lock` and
//! listens on `<data>/kite.sock`. A second launch sends its URL arguments
//! there (one a line) and exits; the first opens them as tabs and comes to
//! the front.
use std::{
    io::{Read, Write},
    os::{fd::AsRawFd, unix::net::{UnixListener, UnixStream}},
    path::Path,
};

unsafe extern "C" {
    fn flock(fd: i32, operation: i32) -> i32;
}
const LOCK_EX: i32 = 2;
const LOCK_NB: i32 = 4;

/// True when this is the only Kite (it then listens for later launches).
/// Otherwise the URLs in our arguments went to the running one.
pub fn claim(data: &Path) -> bool {
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(data.join("kite.lock")).unwrap();
    let sock = data.join("kite.sock");
    if unsafe { flock(lock.as_raw_fd(), LOCK_EX | LOCK_NB) } != 0 {
        let urls: Vec<String> = std::env::args().skip(1).filter(|a| !a.starts_with('-')).collect();
        match UnixStream::connect(&sock) {
            Ok(mut stream) => {
                let _ = stream.write_all(urls.join("\n").as_bytes());
            }
            Err(e) => eprintln!("kite: another Kite is running, but not reachable: {e}"),
        }
        return false;
    }
    // Held until the process exits.
    std::mem::forget(lock);
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).unwrap();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut text = String::new();
            let _ = stream.read_to_string(&mut text);
            let urls: Vec<String> = text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
            crate::main_thread::run(move || {
                for url in urls {
                    let url = crate::tabs::fix_url(&url);
                    crate::tabs::with(|t| t.open(crate::tabs::next_id(), &url));
                }
                let mtm = objc2::MainThreadMarker::new().unwrap();
                #[allow(deprecated)]
                objc2_app_kit::NSApp(mtm).activateIgnoringOtherApps(true);
            });
        }
    });
    true
}
