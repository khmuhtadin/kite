//! The helper executable every Chromium child process runs (GPU, renderer,
//! plugin, alerts): bundled four times as `Kite Helper (…).app`.
use cef::{args::Args, *};

fn main() {
    let args = Args::new();

    let exe = std::env::current_exe().unwrap();
    let loader = library_loader::LibraryLoader::new(&exe, true);
    assert!(loader.load(), "cannot load the Chromium Embedded Framework");
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);

    let code = execute_process(Some(args.as_main_args()), None::<&mut App>, std::ptr::null_mut());
    std::process::exit(code);
}
