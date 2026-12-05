//! The helper executable every Chromium child process runs (GPU, renderer,
//! alerts, utilities): bundled four times as `Kite Helper (…).app`.
use cef::{args::Args, sandbox::Sandbox, *};

fn main() {
    let args = Args::new();

    // Enter the seatbelt sandbox the browser process chose for this child
    // (a no-op for unsandboxed kinds), before the framework is loaded.
    let mut sandbox = Sandbox::new();
    sandbox.initialize(args.as_main_args());

    let exe = std::env::current_exe().unwrap();
    let loader = library_loader::LibraryLoader::new(&exe, true);
    assert!(loader.load(), "cannot load the Chromium Embedded Framework");
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);

    let code = execute_process(Some(args.as_main_args()), None::<&mut App>, std::ptr::null_mut());
    std::process::exit(code);
}
