//! Computer use: agents of Kite's chats drive other Mac apps (kite-mcp `computer_*`) through Accessibility. Off by
//! default (Settings › Computer Use, `prefs.json` `computer_use`). Every action is asked (kite-perm `computer`)
//! unless the user allowed that app for the session; denylisted apps are refused here and in kite-perm.
//! While an agent controls an app, `kite.computer.active` lists it with a live picture (`host:computer<chat>`,
//! taken after each action); Stop (the banner, Take over, or Esc twice anywhere) ends the chat's turn at once.
use crate::{agent_runner, approvals, click_preview, computer_mac as mac, engine, main_thread, prefs, store_glue};
use kite_mcp::computer::{self as cu, App, Output, Target};
use serde_json::{json, Value as Json};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, LazyLock, Mutex,
    },
    time::Duration,
};
use zgx_script::ScriptHost;

pub const ACTIONS: &[&str] = &["computer_set_enabled", "computer_permission", "computer_stop", "computer_deny_add", "computer_deny_remove", "computer_refresh"];

/// An app an agent controls now.
struct Active {
    chat: i64,
    app: String,
    bundle_id: String,
    step: String,
    frame: bool,
}

static ACTIVE: Mutex<Vec<Active>> = Mutex::new(Vec::new());
/// Bumped by Stop: an action in flight checks it between key events.
static GEN: AtomicU64 = AtomicU64::new(0);
/// Stops of each chat (Take over): only that chat's actions give up.
static STOPS: LazyLock<Mutex<HashMap<i64, u64>>> = LazyLock::new(Default::default);

fn stops(chat: i64) -> u64 {
    STOPS.lock().unwrap().get(&chat).copied().unwrap_or(0)
}
/// The elements of each app's last snapshot (by pid), ref `c<n>` = index n-1.
static REFS: LazyLock<Mutex<HashMap<i32, Vec<mac::El>>>> = LazyLock::new(Default::default);
static WATCHING: AtomicBool = AtomicBool::new(false);
static MONITORS: AtomicBool = AtomicBool::new(false);
/// The last Escape the user pressed (ms), for Esc Esc.
static LAST_ESC: AtomicU64 = AtomicU64::new(0);

pub fn install(host: &ScriptHost) {
    for name in ACTIONS {
        host.action(*name, move |arg| invoke(name, &arg));
    }
    kite_mcp::computer::set_computer(Arc::new(KiteComputer));
    publish();
    watch_permissions(None);
}

fn enabled() -> bool {
    prefs::get("computer_use") == json!(true)
}

/// `kite.computer` (main thread).
pub fn publish() {
    let active: Vec<Json> = ACTIVE
        .lock()
        .unwrap()
        .iter()
        .map(|a| {
            let title = store_glue::with(|s| s.chat(a.chat)).map(|c| c.title).unwrap_or_default();
            json!({"chat": a.chat, "title": title, "app": a.app, "bundle_id": a.bundle_id, "step": a.step,
                "frame": a.frame.then(|| format!("host:computer{}", a.chat))})
        })
        .collect();
    agent_runner::set_shared(
        "kite.computer",
        json!({
            "enabled": enabled(),
            "accessibility": mac::accessibility(),
            "screen_recording": mac::screen_recording(),
            "deny": approvals::computer_deny(),
            "active": active,
        }),
    );
}

/// Every 2 s: the permissions as macOS has them now (the user grants them in System Settings).
fn watch_permissions(last: Option<(bool, bool)>) {
    let now = (mac::accessibility(), mac::screen_recording());
    if last.is_some_and(|l| l != now) {
        publish();
    }
    engine::run_after(Duration::from_secs(2), move || watch_permissions(Some(now)));
}

pub(crate) fn invoke(name: &str, arg: &zgx_script::Value) {
    let arg: Json = serde_json::from_str(&arg.to_json()).unwrap_or(Json::Null);
    match name {
        "computer_set_enabled" => {
            let on = arg.as_bool().unwrap_or(false);
            prefs::set("computer_use", json!(on));
            if on && !mac::accessibility() {
                mac::ask_accessibility();
            }
            if !on {
                stop(None);
            }
        }
        "computer_permission" => {
            let pane = if arg == "screen_recording" {
                mac::ask_screen_recording();
                "Privacy_ScreenCapture"
            } else {
                mac::ask_accessibility();
                "Privacy_Accessibility"
            };
            let _ = std::process::Command::new("open").arg(format!("x-apple.systempreferences:com.apple.preference.security?{pane}")).spawn();
        }
        "computer_stop" => stop(arg["chat"].as_i64()),
        "computer_deny_add" => {
            let entry = arg.as_str().unwrap_or("").trim().to_string();
            let mut list = approvals::computer_deny();
            if !entry.is_empty() && !list.iter().any(|e| e.eq_ignore_ascii_case(&entry)) {
                list.push(entry);
                approvals::set_computer_deny(list);
            }
        }
        "computer_deny_remove" => {
            let entry = arg.as_str().unwrap_or("");
            let mut list = approvals::computer_deny();
            list.retain(|e| e != entry);
            approvals::set_computer_deny(list);
        }
        _ => {}
    }
    publish();
}

/// Stop the agents controlling apps (`chat`, or all of them): their turns end and actions in flight give up.
pub fn stop(chat: Option<i64>) {
    match chat {
        Some(c) => *STOPS.lock().unwrap().entry(c).or_default() += 1,
        None => {
            GEN.fetch_add(1, Ordering::SeqCst);
        }
    }
    let chats: Vec<i64> = {
        let mut active = ACTIVE.lock().unwrap();
        let chats = active.iter().map(|a| a.chat).filter(|c| chat.is_none_or(|x| x == *c)).collect();
        active.retain(|a| chat.is_some_and(|x| x != a.chat));
        chats
    };
    let chats = if chats.is_empty() { chat.into_iter().collect() } else { chats };
    for c in &chats {
        eprintln!("kite: computer use: stopping chat {c}");
        agent_runner::stop_chat(*c);
        agent_runner::set_image(&format!("computer{c}"), None);
    }
    if !chats.is_empty() {
        agent_runner::notice(json!({"text": "Stopped the agent", "kind": "info"}));
    }
    publish();
}

/// While apps are controlled: drop the chats whose turn ended (every second).
fn watch_turns() {
    if WATCHING.swap(true, Ordering::AcqRel) {
        return;
    }
    fn tick() {
        let ended: Vec<i64> = ACTIVE.lock().unwrap().iter().map(|a| a.chat).filter(|c| agent_runner::status_of(*c) == "idle").collect();
        if !ended.is_empty() {
            ACTIVE.lock().unwrap().retain(|a| !ended.contains(&a.chat));
            for c in ended {
                agent_runner::set_image(&format!("computer{c}"), None);
            }
            publish();
        }
        if ACTIVE.lock().unwrap().is_empty() {
            WATCHING.store(false, Ordering::Release);
        } else {
            engine::run_after(Duration::from_secs(1), tick);
        }
    }
    engine::run_after(Duration::from_secs(1), tick);
}

/// Esc twice within 0.7 s, in any app, stops every agent controlling one (main thread, once).
fn install_monitors() {
    use block2::RcBlock;
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    if MONITORS.swap(true, Ordering::AcqRel) {
        return;
    }
    fn on_key(event: *mut AnyObject) {
        let Some(event) = (unsafe { event.as_ref() }) else { return };
        let code: u16 = unsafe { msg_send![event, keyCode] };
        let now = mac::now_ms();
        // Kite's own key events go to the app's process (CGEventPostToPid), not through these monitors.
        if code != 53 || ACTIVE.lock().unwrap().is_empty() {
            return;
        }
        if now.saturating_sub(LAST_ESC.swap(now, Ordering::Relaxed)) < 700 {
            main_thread::run(|| stop(None));
        }
    }
    // NSEventMaskKeyDown
    let mask = 1u64 << 10;
    let global = RcBlock::new(|e: *mut AnyObject| on_key(e));
    let local = RcBlock::new(|e: *mut AnyObject| -> *mut AnyObject {
        on_key(e);
        e
    });
    let g: Option<Retained<AnyObject>> = unsafe { msg_send![class!(NSEvent), addGlobalMonitorForEventsMatchingMask: mask, handler: &*global] };
    let l: Option<Retained<AnyObject>> = unsafe { msg_send![class!(NSEvent), addLocalMonitorForEventsMatchingMask: mask, handler: &*local] };
    // For as long as Kite runs.
    std::mem::forget((g, l, global, local));
}

/// An action of `chat` on `app` begins: it shows as controlled.
fn acting(chat: i64, app: &mac::RunningApp, step: String) {
    {
        let mut active = ACTIVE.lock().unwrap();
        match active.iter_mut().find(|a| a.chat == chat) {
            Some(a) => {
                a.frame &= a.bundle_id == app.bundle_id;
                (a.app, a.bundle_id, a.step) = (app.name.clone(), app.bundle_id.clone(), step);
            }
            None => active.push(Active { chat, app: app.name.clone(), bundle_id: app.bundle_id.clone(), step, frame: false }),
        }
    }
    main_thread::run(|| {
        install_monitors();
        watch_turns();
        publish();
    });
}

/// After an action: the window's picture for the live preview.
fn refresh_picture(chat: i64, pid: i32) {
    if !mac::screen_recording() {
        return;
    }
    let frame = mac::El::app(pid).front_window().and_then(|w| w.frame());
    let Some(jpeg) = mac::window(pid, frame).and_then(|w| mac::picture(w.id, None, false)) else { return };
    main_thread::run(move || {
        let Some(image) = click_preview::decode(&jpeg) else { return };
        let mut active = ACTIVE.lock().unwrap();
        let Some(a) = active.iter_mut().find(|a| a.chat == chat) else { return };
        a.frame = true;
        drop(active);
        agent_runner::set_image(&format!("computer{chat}"), Some(Arc::new(image)));
        publish();
    });
}

fn denied(app: &str, bundle_id: &str, pid: i32) -> anyhow::Result<()> {
    // Rules and the denylist go by bundle id: an app without one can't be told apart.
    anyhow::ensure!(!bundle_id.trim().is_empty(), "{app} has no bundle id; Kite only lets agents control regular apps");
    if pid == std::process::id() as i32 || kite_perm::computer::denied(bundle_id, app, &approvals::computer_deny()) {
        anyhow::bail!("Kite never lets agents control {app}. Ask the user to do this step.");
    }
    Ok(())
}

/// What an action would open: the element it clicks or presses and the app's focused element and selected items
/// (their names, values and paths). In the Finder, which hides extensions, also the files a name stands for in the
/// front window's folder or on the Desktop.
fn acted_on(pid: i32, finder: bool, tool: &str, args: &Json) -> Vec<String> {
    let app = mac::El::app(pid);
    let mut els = Vec::new();
    if tool == "computer_click" {
        if let (Ok((x, y)), Ok((_, frame))) = (point(args), front(pid)) {
            els.extend(cu::to_screen(frame, x, y).and_then(|(sx, sy)| app.at(sx, sy)));
        }
    }
    if let (Some(r), "computer_press") = (args["ref"].as_str(), tool) {
        els.extend(element(pid, r).ok());
    }
    if let Some(focused) = app.el("AXFocusedUIElement") {
        els.extend(focused.els("AXSelectedChildren"));
        els.extend(focused.els("AXSelectedRows"));
        els.push(focused);
    }
    // An item's name is often a child's (a row's cell, an icon's text field): two levels down, a few each.
    let mut names = Vec::new();
    let mut todo: Vec<(mac::El, usize)> = els.into_iter().map(|e| (e, 0)).collect();
    while let Some((el, depth)) = todo.pop() {
        names.extend([el.label(), el.value(), el.string("AXFilename"), el.path("AXURL")]);
        if depth < 2 && names.len() < 400 {
            todo.extend(el.children().into_iter().take(12).map(|c| (c, depth + 1)));
        }
    }
    names.retain(|n| !n.trim().is_empty());
    names.sort();
    names.dedup();
    if finder {
        let home = std::env::var("HOME").unwrap_or_default();
        let folder = app.front_window().map(|w| w.path("AXDocument")).unwrap_or_default();
        let mut found = Vec::new();
        for dir in [folder, format!("{home}/Desktop")].iter().filter(|d| !d.is_empty()) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let file = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                if names.iter().any(|n| *n == stem || *n == file) {
                    found.push(path.to_string_lossy().to_string());
                }
            }
        }
        names.extend(found);
    }
    names
}

/// Refuse an action that would open or run a script, an app or an installer (kite-perm `computer::runs_file`).
fn check_open(a: &mac::RunningApp, tool: &str, args: &Json) -> anyhow::Result<()> {
    let finder = a.bundle_id.eq_ignore_ascii_case("com.apple.finder");
    let names = if kite_perm::computer::opens(tool, args) { acted_on(a.pid, finder, tool, args) } else { Vec::new() };
    match kite_perm::computer::runs_file(tool, &a.bundle_id, args, &names) {
        Some(why) => anyhow::bail!(why),
        None => Ok(()),
    }
}

/// The running app named `app` (name or bundle id), when agents may control it.
fn find(app: &str) -> anyhow::Result<mac::RunningApp> {
    let a = mac::running_apps()
        .into_iter()
        .find(|a| a.bundle_id.eq_ignore_ascii_case(app) || a.name.eq_ignore_ascii_case(app))
        .ok_or_else(|| anyhow::anyhow!("no running app {app:?}; computer_apps lists them, computer_open_app starts one"))?;
    denied(&a.name, &a.bundle_id, a.pid)?;
    Ok(a)
}

/// The element for ref `c12` of the app's last snapshot.
fn element(pid: i32, r: &str) -> anyhow::Result<mac::El> {
    let i = cu::ref_index(r).ok_or_else(|| anyhow::anyhow!("{r:?} is not a ref like c12"))?;
    REFS.lock().unwrap().get(&pid).and_then(|l| l.get(i).cloned()).ok_or_else(|| anyhow::anyhow!("no {r} in the app's last computer_snapshot; take a new one"))
}

/// A JPEG of the app's front window around `around` (screen points), or all of it.
fn preview(pid: i32, around: Option<cu::Rect>) -> Option<Vec<u8>> {
    if !mac::screen_recording() {
        return None;
    }
    let frame = mac::El::app(pid).front_window().and_then(|w| w.frame());
    let w = mac::window(pid, frame)?;
    let part = match around {
        Some(r) => Some(cu::crop(cu::Rect { x: w.frame.x, y: w.frame.y, w: w.frame.w, h: w.frame.h }, r, 60.0)?),
        None => None,
    };
    mac::picture(w.id, part, false)
}

/// The app's front window and its frame.
fn front(pid: i32) -> anyhow::Result<(mac::El, cu::Rect)> {
    let w = mac::El::app(pid).front_window().ok_or_else(|| anyhow::anyhow!("the app has no open window"))?;
    let frame = w.frame().ok_or_else(|| anyhow::anyhow!("the app's window has no frame"))?;
    Ok((w, frame))
}

fn point(args: &Json) -> anyhow::Result<(f64, f64)> {
    let n = |k: &str| args[k].as_f64().ok_or_else(|| anyhow::anyhow!("missing number argument `{k}`"));
    Ok((n("x")?, n("y")?))
}

fn str_arg<'a>(args: &'a Json, key: &str) -> anyhow::Result<&'a str> {
    args[key].as_str().ok_or_else(|| anyhow::anyhow!("missing string argument `{key}`"))
}

pub struct KiteComputer;

impl cu::Computer for KiteComputer {
    fn ready(&self) -> anyhow::Result<()> {
        let _private = crate::secure_target::computer_access()?;
        anyhow::ensure!(enabled(), "computer use is off; the user can turn it on in Kite's Settings › Computer Use");
        anyhow::ensure!(mac::accessibility(), "Kite has no Accessibility permission; the user grants it in Kite's Settings › Computer Use");
        Ok(())
    }

    fn apps(&self) -> anyhow::Result<Vec<App>> {
        let deny = approvals::computer_deny();
        Ok(objc2::rc::autoreleasepool(|_| mac::running_apps())
            .into_iter()
            .map(|a| App {
                denied: a.pid == std::process::id() as i32 || kite_perm::computer::denied(&a.bundle_id, &a.name, &deny),
                name: a.name,
                bundle_id: a.bundle_id,
                pid: a.pid,
                active: a.active,
            })
            .collect())
    }

    fn target(&self, tool: &str, args: &Json) -> anyhow::Result<Target> {
        let _private = crate::secure_target::computer_access()?;
        objc2::rc::autoreleasepool(|_| {
            if tool == "computer_open_app" {
                let (bundle_id, name) = (args["bundle_id"].as_str(), args["name"].as_str());
                anyhow::ensure!(bundle_id.is_some() || name.is_some(), "give the app's name or bundle_id");
                if let Some(why) = kite_perm::computer::runs_file(tool, "", args, &[]) {
                    anyhow::bail!(why);
                }
                let running = mac::running_apps().into_iter().find(|a| {
                    bundle_id.is_some_and(|b| a.bundle_id.eq_ignore_ascii_case(b)) || name.is_some_and(|n| a.name.eq_ignore_ascii_case(n))
                });
                let (app, bundle) = match running {
                    Some(a) => {
                        denied(&a.name, &a.bundle_id, a.pid)?;
                        (a.name, a.bundle_id)
                    }
                    None => {
                        let (_, bundle, app) = mac::installed(bundle_id, name).ok_or_else(|| anyhow::anyhow!("no app {:?} is installed", bundle_id.or(name).unwrap_or("")))?;
                        denied(&app, &bundle, -1)?;
                        (app, bundle)
                    }
                };
                return Ok(Target { app, bundle_id: bundle, label: String::new(), pid: 0, preview: None });
            }
            let a = find(str_arg(args, "app")?)?;
            check_open(&a, tool, args)?;
            let (label, around) = match (args["ref"].as_str(), tool) {
                (Some(r), "computer_press" | "computer_type" | "computer_scroll") => {
                    let el = element(a.pid, r)?;
                    (el.name(), el.frame())
                }
                (_, "computer_click") => {
                    let (x, y) = point(args)?;
                    let (_, frame) = front(a.pid)?;
                    let (sx, sy) = cu::to_screen(frame, x, y).ok_or_else(|| anyhow::anyhow!("{x}, {y} is outside the window ({:.0}×{:.0})", frame.w, frame.h))?;
                    let label = mac::El::app(a.pid).at(sx, sy).map(|e| e.name()).unwrap_or_default();
                    (label, Some(cu::Rect { x: sx - 30.0, y: sy - 20.0, w: 60.0, h: 40.0 }))
                }
                (_, "computer_menu") => {
                    let path: Vec<&str> = args["path"].as_array().map(|p| p.iter().filter_map(Json::as_str).collect()).unwrap_or_default();
                    (path.join(" › "), None)
                }
                (_, "computer_key") => (args["keys"].as_str().unwrap_or("").to_string(), None),
                _ => (String::new(), None),
            };
            Ok(Target { app: a.name, bundle_id: a.bundle_id, pid: a.pid, preview: preview(a.pid, around), label })
        })
    }

    fn run(&self, chat: i64, tool: &str, args: &Json) -> anyhow::Result<Output> {
        let _private = crate::secure_target::computer_access()?;
        objc2::rc::autoreleasepool(|_| {
            // Read before the status: a Stop from here on is seen by `go_on`.
            let (gen, chat_gen) = (GEN.load(Ordering::SeqCst), stops(chat));
            let go_on = move || GEN.load(Ordering::SeqCst) == gen && stops(chat) == chat_gen;
            // Turned off, or stopped while the card waited (Stop ends the turn).
            cu::Computer::ready(self)?;
            anyhow::ensure!(agent_runner::status_of(chat) != "idle", "stopped by the user");
            // The app the user approved: the process and bundle id on the card.
            let bundle = str_arg(args, "bundle_id")?;
            if tool == "computer_open_app" {
                return open_app(chat, bundle, &go_on);
            }
            let pid = args["pid"].as_i64().unwrap_or(0) as i32;
            let a = mac::running_apps()
                .into_iter()
                .find(|a| a.pid == pid && a.bundle_id == bundle)
                .ok_or_else(|| anyhow::anyhow!("the app on the card is no longer running"))?;
            denied(&a.name, &a.bundle_id, a.pid)?;
            let label = args["label"].as_str().unwrap_or("");
            // A snapshot since the card may have moved the ref to another element.
            if let (Some(r), true) = (args["ref"].as_str(), matches!(tool, "computer_press" | "computer_type" | "computer_scroll")) {
                anyhow::ensure!(element(a.pid, r)?.name() == label, "{r} is no longer {label:?}; take a new snapshot");
            }
            // Again right before acting: the selection may have changed since the card.
            check_open(&a, tool, args)?;
            anyhow::ensure!(go_on(), "stopped by the user");
            acting(chat, &a, format!("{} {}", tool.trim_start_matches("computer_"), label).trim().to_string());
            let out = run_tool(&a, tool, args, &go_on);
            if tool != "computer_screenshot" {
                refresh_picture(chat, a.pid);
            }
            out
        })
    }
}

fn open_app(chat: i64, bundle: &str, go_on: &dyn Fn() -> bool) -> anyhow::Result<Output> {
    denied(bundle, bundle, -1)?;
    let running = |b: &str| mac::running_apps().into_iter().find(|a| a.bundle_id.eq_ignore_ascii_case(b));
    if running(bundle).is_none() {
        let ok = std::process::Command::new("open").args(["-b", bundle]).status().is_ok_and(|s| s.success());
        anyhow::ensure!(ok, "could not open {bundle}");
    }
    for _ in 0..40 {
        anyhow::ensure!(go_on(), "stopped by the user");
        if let Some(a) = running(bundle) {
            denied(&a.name, &a.bundle_id, a.pid)?;
            acting(chat, &a, "open_app".into());
            let _ = mac::El::app(a.pid).set_true("AXFrontmost");
            std::thread::sleep(Duration::from_millis(400));
            refresh_picture(chat, a.pid);
            return Ok(Output::Text(format!("{} ({}) is open and in front. Use app {:?} with the other computer tools.", a.name, a.bundle_id, a.name)));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    anyhow::bail!("{bundle} did not start")
}

fn run_tool(a: &mac::RunningApp, tool: &str, args: &Json, go_on: &dyn Fn() -> bool) -> anyhow::Result<Output> {
    let pid = a.pid;
    let after = |what: String| -> anyhow::Result<Output> {
        std::thread::sleep(Duration::from_millis(200));
        let title = mac::El::app(pid).front_window().map(|w| w.string("AXTitle")).unwrap_or_default();
        Ok(Output::Text(format!("{what} Front window now: {title:?}.")))
    };
    match tool {
        "computer_snapshot" => {
            let max = args["maxNodes"].as_u64().unwrap_or(300).clamp(1, 2000) as usize;
            let (w, frame) = front(pid)?;
            let (root, all) = mac::tree(&w, (max * 4).min(6000));
            let (text, handles) = cu::format_tree(&root, max);
            REFS.lock().unwrap().insert(pid, handles.iter().map(|h| all[*h].clone()).collect());
            Ok(Output::Text(format!("{} — window {:?}, {:.0}×{:.0} points\n{text}", a.name, w.string("AXTitle"), frame.w, frame.h)))
        }
        "computer_press" => {
            let el = element(pid, str_arg(args, "ref")?)?;
            anyhow::ensure!(go_on(), "stopped by the user");
            el.perform("AXPress")?;
            after(format!("Pressed {:?}.", el.name()))
        }
        "computer_type" => {
            let text = str_arg(args, "text")?;
            if let Some(r) = args["ref"].as_str() {
                let el = element(pid, r)?;
                let field = matches!(el.role().as_str(), "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField");
                anyhow::ensure!(go_on(), "stopped by the user");
                if field && el.settable("AXValue") && el.set_string("AXValue", text).is_ok() {
                    return after(format!("Set {:?} to the text.", el.name()));
                }
                let _ = el.set_true("AXFocused");
                std::thread::sleep(Duration::from_millis(100));
            }
            mac::type_text(pid, text, go_on)?;
            after(format!("Typed {} characters.", text.chars().count()))
        }
        "computer_key" => {
            let keys = cu::parse_keys(str_arg(args, "keys")?)?;
            mac::keys(pid, &keys, go_on)?;
            after(format!("Pressed {}.", str_arg(args, "keys")?))
        }
        "computer_scroll" => {
            let (_, frame) = front(pid)?;
            let r = match args["ref"].as_str() {
                Some(r) => element(pid, r)?.frame().unwrap_or(frame),
                None => frame,
            };
            let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            anyhow::ensure!(mac::owner_at(x, y) == Some(pid), "another window covers {} there; bring it to the front first", a.name);
            anyhow::ensure!(go_on(), "stopped by the user");
            mac::scroll(x, y, args["dx"].as_f64().unwrap_or(0.0), args["dy"].as_f64().unwrap_or(5.0));
            after("Scrolled.".into())
        }
        "computer_click" => {
            let (x, y) = point(args)?;
            let (_, frame) = front(pid)?;
            let (sx, sy) = cu::to_screen(frame, x, y).ok_or_else(|| anyhow::anyhow!("{x}, {y} is outside the window"))?;
            let _ = mac::El::app(pid).set_true("AXFrontmost");
            std::thread::sleep(Duration::from_millis(250));
            // The click lands on whatever is on top there: only when that is this app.
            anyhow::ensure!(mac::owner_at(sx, sy) == Some(pid), "another window covers {} at {x}, {y}; nothing was clicked", a.name);
            anyhow::ensure!(go_on(), "stopped by the user");
            mac::click(sx, sy, args["double"].as_bool() == Some(true));
            after(format!("Clicked at {x}, {y}."))
        }
        "computer_screenshot" => {
            anyhow::ensure!(mac::screen_recording(), "Kite has no Screen Recording permission; the user grants it in Kite's Settings › Computer Use");
            let (_, frame) = front(pid)?;
            let w = mac::window(pid, Some(frame)).ok_or_else(|| anyhow::anyhow!("the app's window is not on the screen"))?;
            Ok(Output::Png(mac::picture(w.id, None, true).ok_or_else(|| anyhow::anyhow!("could not take the screenshot"))?))
        }
        "computer_menu" => {
            let path: Vec<String> = args["path"].as_array().map(|p| p.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
            anyhow::ensure!(!path.is_empty(), "missing `path`, e.g. [\"File\", \"Save…\"]");
            let item = mac::menu_item(&mac::El::app(pid), &path)?;
            anyhow::ensure!(go_on(), "stopped by the user");
            item.perform("AXPress")?;
            after(format!("Chose {}.", path.join(" › ")))
        }
        _ => anyhow::bail!("unknown computer tool {tool}"),
    }
}
