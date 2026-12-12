//! Kite: a light AI browser. One process: CEF (Chrome runtime) for pages,
//! zgx + Luau (`ui/`) for the shell. See PLAN.md.
mod activity;
mod adblock;
mod agent_runner;
mod agentux;
mod ai;
mod automations;
mod awareness;
mod appearance;
mod approval_edits;
mod approvals;
mod assistant;
mod bin_ui;
mod browser_prefs;
mod boosts;
mod browser_api;
mod notify;
mod cdp;
mod composer;
mod computer;
mod computer_mac;
mod control;
mod click_preview;
mod closed;
mod cookies_import;
mod debug;
mod dialogs;
mod dictation;
mod downloads;
mod engine;
mod errors;
mod extension_bridge;
mod extensions;
mod external;
mod fullscreen;
mod import_engine;
mod import_more;
mod importer;
mod library;
mod lifecycle;
mod loadouts;
mod mac_app;
mod main_thread;
mod mcp_host;
mod mcp_servers;
mod memory;
mod orchestra;
mod page_summary;
mod pages;
mod palette;
mod permissions;
mod popups;
mod prefs;
mod previews;
mod private;
mod privacy;
mod update;
mod profiles;
mod projects;
mod providers;
mod questions;
mod rich;
mod safety;
mod secure_input;
mod secure_target;
mod selection;
mod sidebar;
mod single;
mod skills;
mod steer;
mod store_glue;
mod tab_actions;
mod tab_model;
mod tab_sleep;
mod timeline;
mod tabs;
mod tasks;
mod vault;
mod zoom;

use cef::{args::Args, *};
use objc2::MainThreadMarker;
use objc2_app_kit::NSView;
use std::{
    any::Any,
    cell::Cell,
    path::PathBuf,
    rc::Rc,
    sync::{atomic::Ordering, Arc},
    time::{Duration, Instant},
};
use zgx::native_view::NativeContent;
use zgx_desktop::{Application, FontData, Titlebar, WindowOptions};
use zgx_script::{ScriptHost, Value};

fn main() {
    // The `kite` command (kite-mcp cli.rs): `kite "task"`, `kite session ...`, `kite mcp` (the stdio bridge
    // for agents outside Kite), ... They talk to the running Kite; no command starts the browser.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = kite_mcp::cli::main(&args) {
        std::process::exit(code);
    }
    // Started through the `kite` symlink: the browser only runs from its bundle.
    let exe = std::env::current_exe().unwrap();
    if std::fs::symlink_metadata(&exe).is_ok_and(|m| m.file_type().is_symlink()) {
        let Some(app) = kite_mcp::cli::bundle() else {
            eprintln!("kite: this link does not point into Kite.app");
            std::process::exit(1);
        };
        let opened = std::process::Command::new("open").arg("-a").arg(app).args(&args).status();
        std::process::exit(if opened.is_ok_and(|s| s.success()) { 0 } else { 1 });
    }
    let started = Instant::now();
    // Kite restores its own session. AppKit's window restoration only adds, after a crash, a "reopen windows?"
    // alert that holds the window back until it is answered.
    unsafe {
        let defaults: *mut objc2::runtime::AnyObject = objc2::msg_send![objc2::class!(NSUserDefaults), standardUserDefaults];
        let key = objc2_foundation::NSString::from_str("ApplePersistenceIgnoreState");
        let _: () = objc2::msg_send![defaults, setBool: true, forKey: &*key];
    }
    // A second launch hands its URLs to the running Kite and quits (CEF
    // can't open the same profile twice).
    let data = data_dir();
    std::fs::create_dir_all(&data).unwrap();
    // History, cookies, chats and rules live here: owner only.
    std::fs::set_permissions(&data, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    if !single::claim(&data) {
        return;
    }
    let loader = library_loader::LibraryLoader::new(&exe, false);
    assert!(loader.load(), "cannot load the Chromium Embedded Framework");
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    eprintln!("kite: framework loaded {} ms after launch", started.elapsed().as_millis());

    // Before anything touches NSApp (winit, CEF).
    mac_app::install();

    let args = Args::new();
    let mut app = engine::KiteApp::new();
    let code = execute_process(Some(args.as_main_args()), Some(&mut app), std::ptr::null_mut());
    assert_eq!(code, -1, "the main executable only runs the browser process");

    eprintln!("kite: execute_process {} ms after launch", started.elapsed().as_millis());
    let logs = start_logs();
    store_glue::open(&data.join("kite.db"));
    let settings = Settings {
        external_message_pump: 1,
        // No browser_subprocess_path: CEF then finds `Kite Helper.app` and
        // Chromium picks its (GPU)/(Renderer)/(Plugin) variants by role (an
        // explicit path would run every child as the plain helper).
        root_cache_path: CefString::from(data.join("Web").to_str().unwrap()),
        cache_path: CefString::from(data.join("Web/Default").to_str().unwrap()),
        persist_session_cookies: 1,
        // Cookies and saved logins are encrypted with a key kept in the
        // login keychain under Kite's own name (not "Chromium Safe Storage").
        keychain_service_name: CefString::from("Kite Safe Storage"),
        keychain_account_name: CefString::from("Kite"),
        log_severity: LogSeverity::ERROR,
        log_file: CefString::from(logs.join("cef.log").to_str().unwrap()),
        ..Default::default()
    };
    let ui_dir = ui_dir(&exe);
    let mut application = Application::new();
    // The wordmark and last-resort UI fallback. A damaged optional font must
    // not stop the window opening: normal text uses the system UI family.
    for name in ["Urbanist-Regular.ttf", "Urbanist-Medium.ttf", "Urbanist-SemiBold.ttf"] {
        if let Ok(bytes) = std::fs::read(ui_dir.join("assets/fonts").join(name)) {
            if let Ok(font) = FontData::new(Arc::<[u8]>::from(bytes)) {
                application = application.font(font);
            }
        }
    }
    eprintln!("kite: starting the window {} ms after launch", started.elapsed().as_millis());
    application
        .window(WindowOptions {
            title: "Kite".into(),
            width: 1280.,
            height: 820.,
            min_size: Some((640., 420.)),
            titlebar: Titlebar::Inset,
            frame_autosave: Some("main".into()),
            ..Default::default()
        })
        .run(move |cx| {
            eprintln!("kite: window open {} ms after launch", started.elapsed().as_millis());
            let mtm = MainThreadMarker::new().unwrap();
            let host = ScriptHost::new(&cx.ui.runtime, ui_dir.join("app.luau")).storage(data_dir().join("script-state"));

            // One container view for every tab's browser view; the layout
            // places it where the script puts `ui.host_view { name = "web" }`.
            let container = NSView::new(mtm);
            container.setAutoresizesSubviews(true);
            let content: Rc<dyn Any> = Rc::new(container.clone());
            zgx_script::host_view("web", move || {
                zgx::web_view::native_view(NativeContent::Platform(content.clone()))
            });

            private::set_container(container.clone());
            actions(&host);
            agent_runner::install(&host);
            safety::install(&host);
            assistant::install();
            for name in assistant::ACTIONS {
                host.action(*name, move |arg| assistant::invoke(name, &serde_json::from_str(&arg.to_json()).unwrap_or_default()));
            }
            computer::install(&host);
            pages::install(&host);
            tab_actions::install(&host);
            tab_sleep::install(&host);
            palette::install(&host);
            profiles::install(&host);
            sidebar::install(&host);
            extensions::install(&host);
            import_engine::install(&host);
            browser_prefs::install(&host);
            privacy::install(&host);
            update::install(&host);
            tabs::install(tabs::Tabs::new(container, host.clone(), cx.window.clone()));
            if tabs::CONTEXT_READY.load(Ordering::Acquire) {
                tabs::send(tabs::Ev::Ready);
            }

            if let Err(error) = host.reload() {
                eprintln!("kite: ui: {error}");
            }
            cx.tasks.spawn(host.watch(Duration::from_millis(250)));
            tabs::start_sleep_timer();
            store_glue::start_session_timer();
            let menus = serve_menus(&host, cx);
            debug::start(&host, cx);
            host.window_chrome(cx.window_info.titlebar_area.clone(), cx.window_info.controls.clone());
            // `ui.window.zoom`: the whole app's zoom (zoom.rs), which Luau sets from `kite.zoom.ui`.
            host.window_zoom(&cx.ui);
            // The close button quits as ⌘Q does: browsers first, then the window.
            cx.on_close_requested(|| {
                tabs::request_quit();
                false
            });
            cx.on_closed(move || {
                drop(menus);
                tabs::with(|tabs| tabs.close_all());
            });
            cx.render(host.view());
            eprintln!("kite: window built {} ms after launch", started.elapsed().as_millis());

            // CEF takes about a second to start: after the window's first
            // frame, so the shell shows at once. The first tab opens when its
            // context is ready (tabs::context_ready).
            // A main-queue timer, not a zgx one: zgx timers wait for frames,
            // and a Mac with its display asleep draws none.
            engine::run_after(Duration::from_millis(16), move || {
                assert_eq!(
                    initialize(Some(args.as_main_args()), Some(&settings), Some(&mut app), std::ptr::null_mut()),
                    1,
                    "CEF failed to initialize"
                );
                eprintln!("kite: CEF initialized {} ms after launch", started.elapsed().as_millis());
            });
        })
        .unwrap();
    let quit_at = tabs::QUIT_AT.lock().unwrap().unwrap_or_else(Instant::now);
    eprintln!("kite: quit: window closed after {} ms", quit_at.elapsed().as_millis());
    store_glue::save_session();
    agent_runner::shutdown();
    eprintln!("kite: quit: session saved, agents stopped after {} ms", quit_at.elapsed().as_millis());

    // Browsers close asynchronously; let CEF finish before shutting down. The timers stop first: they'd pump CEF
    // from inside this loop's `do_message_loop_work`.
    engine::stop_pump();
    let deadline = Instant::now() + Duration::from_secs(3);
    while tabs::LIVE_BROWSERS.load(Ordering::Acquire) > 0 && Instant::now() < deadline {
        do_message_loop_work();
        std::thread::sleep(Duration::from_millis(10));
    }
    eprintln!("kite: quit: browsers gone ({} left) after {} ms", tabs::LIVE_BROWSERS.load(Ordering::Acquire), quit_at.elapsed().as_millis());
    shutdown();
    eprintln!("kite: quit: CEF shut down after {} ms", quit_at.elapsed().as_millis());
    drop(loader);
}

/// The actions Luau calls (`ui.invoke` / `ui.action`); see ui/host/contract.luau.
fn actions(host: &ScriptHost) {
    fn id(arg: &Value) -> Option<tabs::TabId> {
        arg.as_f64().map(|id| id as tabs::TabId)
    }
    fn text(arg: &Value) -> Option<String> {
        match arg {
            Value::Str(s) => Some(s.to_string()),
            _ => None,
        }
    }
    host.action("new_tab", |arg| {
        // A System Settings pane (the import wizard's Full Disk Access button) is macOS's to open, not a page.
        if let Some(pane) = text(&arg).filter(|t| t.starts_with("x-apple.systempreferences:")) {
            let _ = std::process::Command::new("/usr/bin/open").arg(pane).spawn();
            return;
        }
        let url = text(&arg).map(|t| tabs::fix_url(&t)).unwrap_or_else(|| tabs::NEW_TAB_URL.to_string());
        // In the current space's profile (`set_space_profile`).
        profiles::open(&profiles::for_new_tab(), &url);
        if url == tabs::NEW_TAB_URL {
            fullscreen::leave();
            tabs::focus_new_tab_field();
        }
    });
    host.action("close_tab", |arg| {
        tabs::with(|t| {
            if let Some(id) = id(&arg).or(t.active_id()) {
                t.close_remembered(id);
            }
        });
    });
    host.action("select_tab", |arg| {
        if let Some(id) = id(&arg) {
            orchestra::seen(id);
            tabs::with(|t| t.select(id));
        }
    });
    host.action("navigate", |arg| {
        if let Some(text) = text(&arg) {
            tabs::with(|t| t.navigate(&text));
        }
    });
    host.action("back", |_| {
        tabs::with(|t| t.back());
    });
    host.action("forward", |_| {
        tabs::with(|t| t.forward());
    });
    host.action("reload", |_| {
        tabs::with(|t| t.reload());
    });
    host.action("stop", |_| {
        tabs::with(|t| t.stop());
    });
    host.action("focus_page", |_| {
        tabs::with(|t| t.focus_page());
    });
    // The sidebar foot menu's Quit Kite: as ⌘Q.
    host.action("quit", |_| tabs::request_quit());
    // `kite.sidebar`: whether the tab sidebar shows, kept in `sidebar.json`.
    let path = data_dir().join("sidebar.json");
    let shown = Cell::new(std::fs::read_to_string(&path).map_or(true, |s| s.trim() != "false"));
    let sidebar = host.shared("kite.sidebar", Value::Bool(shown.get()));
    host.action("toggle_sidebar", move |_| {
        shown.set(!shown.get());
        sidebar.set(Value::Bool(shown.get()));
        if let Err(e) = std::fs::write(&path, if shown.get() { "true" } else { "false" }) {
            eprintln!("kite: sidebar.json: {e}");
        }
    });
}

/// zgx_run::serve_commands plus an Edit menu of AppKit's own items. Without it ⌘A, ⌘C, ⌘V, ⌘X, ⌘Z and ⇧⌘Z
/// reached nothing: a page answers them through the responder chain (`selectAll:`, ...), and zgx hands
/// their keys to its own text fields only when the menu bar has the items.
fn serve_menus(host: &ScriptHost, cx: &mut zgx_desktop::WindowContext) -> zgx::reactive::Effect {
    let (commands, reserved) = (host.commands(), host.reserved_keys());
    let windows = cx.windows.clone();
    let follow = cx.ui.runtime.effect(move || {
        if let Err(e) = windows.set_menus(with_edit_menu(zgx_run::menus(&commands.get()))) {
            eprintln!("kite: menus: {e}");
        }
        let keys = reserved.get().iter().filter_map(|k| zgx_run::accelerator(k)).collect();
        if let Err(e) = windows.set_reserved_shortcuts(keys) {
            eprintln!("kite: reserved shortcuts: {e}");
        }
    });
    let run = host.clone();
    cx.on_menu_action(move |action| {
        tabs::focus_ui_for(&action.0);
        run.run_command(&action.0);
    });
    follow
}

/// The Edit menu goes after File.
fn with_edit_menu(mut menus: Vec<zgx_desktop::AppMenu>) -> Vec<zgx_desktop::AppMenu> {
    use zgx_desktop::{AppMenuEntry::*, StandardItem::*};
    let edit = zgx_desktop::AppMenu::new(
        "Edit",
        [Standard(Undo), Standard(Redo), Separator, Standard(Cut), Standard(Copy), Standard(Paste), Standard(SelectAll)],
    );
    let at = menus.iter().position(|m| m.label == "File").map_or(menus.len(), |i| i + 1);
    menus.insert(at, edit);
    menus
}

/// `~/Library/Application Support/Kite`, or `KITE_DATA_DIR` (a throwaway folder for tests and import trials).
fn data_dir() -> PathBuf {
    match std::env::var_os("KITE_DATA_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(std::env::var("HOME").unwrap()).join("Library/Application Support/Kite"),
    }
}

/// `~/Library/Logs/Kite`, at most 20 MB (oldest files go first). Without
/// KITE_DEBUG (whose runs log to the terminal or /tmp), stderr goes to a
/// file there.
fn start_logs() -> PathBuf {
    let logs = PathBuf::from(std::env::var("HOME").unwrap()).join("Library/Logs/Kite");
    std::fs::create_dir_all(&logs).unwrap();
    if let Err(e) = kite_store::prune_dir(&logs, 20 << 20) {
        eprintln!("kite: pruning logs: {e:#}");
    }
    if std::env::var_os("KITE_DEBUG").is_none() {
        use std::os::fd::AsRawFd;
        unsafe extern "C" {
            fn dup2(from: i32, to: i32) -> i32;
        }
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let file = std::fs::File::create(logs.join(format!("kite-{secs}.log"))).unwrap();
        unsafe { dup2(file.as_raw_fd(), 2) };
    }
    logs
}

/// The Luau scripts: `KITE_UI` (a checkout's `ui/`, for hot reload while
/// developing), else the bundle's `Contents/Resources/ui`.
fn ui_dir(exe: &std::path::Path) -> PathBuf {
    match std::env::var_os("KITE_UI") {
        Some(dir) => PathBuf::from(dir),
        None => exe.parent().unwrap().join("../Resources/ui"),
    }
}
