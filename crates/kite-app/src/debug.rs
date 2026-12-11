//! A development driver, on only with `KITE_DEBUG=1`: every 300 ms it reads
//! `/tmp/kite-cmd` (one command a line), runs it and deletes the file. Lets
//! a script (or an agent without Screen Recording or Accessibility access)
//! check the app end to end:
//!
//!   snap <path.png>       the window as shown, pages included (an app may
//!                         capture its own windows without permission)
//!   run <command id>      a Luau command, as its menu item or shortcut would
//!   new <url> | nav <text> | close | select <index> | back | forward | reload
//!   sleep <index>         put that tab to sleep now (tab sleep, tabs.rs)
//!   dump <path.json>      the tab model as published to Luau
//!   js <code>             run JavaScript in the active page
//!   views [path]          the window's view tree, frames and flags
//!   quit                  quit as ⌘Q does
//!   cmdkey <char>         ⌘<char> sent into the active page (CEF SendKeyEvent)
//!   pagekey <char>        ⌘<char> as typed with the page focused (an NSEvent)
//!   key <char>            ⌘<char> as typed wherever the focus is (Kite's own fields too)
//!   type <text>           plain keys typed wherever the focus is
//!   press <keys>          one key with modifiers wherever the focus is: "enter", "esc", "tab", "cmd+shift+a", "opt+1"
//!   drag <x> <y> <x2> <y2> [<x3> <y3> …] [ms] a left drag through those points (window points), as a hand does:
//!                         the window made key, one event per frame, resting `ms` at each point after the first
//!   scroll <x> <y> <dy>   the wheel over that point (window points), dy lines (positive: down the content)
//!   click <x> <y>         a left click at window points from the top left (as `snap` shows them, halved)
//!   invoke <action> [json] a host action, as `ui.invoke(action, arg)` (agent_runner.rs)
//!
//! While the folder dialog (a modal panel) is up, write
//! `<dir>` or `cancel` to `/tmp/kite-panel` to answer the folder dialog
//! (pick_folder) as a person would.
//!   state <path.json>     the agent/chat keys as published (kite.chat, kite.agents, ...)
//!   settings <page>       Settings on that page (general, permissions, passwords, ...)
use crate::tabs;
use std::{ffi::c_void, time::Duration};
use zgx_script::ScriptHost;

/// `/tmp/kite-cmd`, or `KITE_CMD` so several Kites (each with its own `KITE_DATA_DIR`) can be driven at once.
fn request() -> String {
    std::env::var("KITE_CMD").unwrap_or("/tmp/kite-cmd".into())
}

/// `/tmp/kite-panel`, or `<KITE_CMD>-panel`.
fn panel() -> String {
    std::env::var("KITE_CMD").map_or("/tmp/kite-panel".into(), |c| format!("{c}-panel"))
}

pub fn start(host: &ScriptHost, _cx: &mut zgx_desktop::WindowContext) {
    if std::env::var_os("KITE_DEBUG").is_none() {
        return;
    }
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_millis(300));
        if let Ok(text) = std::fs::read_to_string(panel()) {
            let _ = std::fs::remove_file(panel());
            crate::main_thread::run_in_modal(move || answer_panel(text.trim()));
        }
    });
    poll(host.clone());
}

// A main-queue timer: runs with the display asleep too (zgx timers don't).
fn poll(host: ScriptHost) {
    crate::engine::run_after(Duration::from_millis(300), move || {
        if let Ok(text) = std::fs::read_to_string(request()) {
            let _ = std::fs::remove_file(request());
            for line in text.lines() {
                run(&host, line.trim());
            }
        }
        poll(host);
    });
}

fn run(host: &ScriptHost, line: &str) {
    let (verb, arg) = line.split_once(' ').unwrap_or((line, ""));
    match verb {
        // A sleeping display draws nothing: the capture would be the last frame from before. Wake it first.
        "snap" if unsafe { CGDisplayIsAsleep(CGMainDisplayID()) } != 0 => {
            eprintln!("kite debug: the display is asleep; waking it, the snap follows in 2 s");
            let _ = std::process::Command::new("caffeinate").args(["-u", "-t", "5"]).spawn();
            let path = arg.to_string();
            crate::engine::run_after(Duration::from_secs(2), move || snapshot(&path));
        }
        "snap" => snapshot(arg),
        "run" => {
            host.run_command(arg);
        }
        "new" => {
            tabs::with(|t| t.open(tabs::next_id(), &tabs::fix_url(arg)));
        }
        "nav" => {
            tabs::with(|t| t.navigate(arg));
        }
        "close" => {
            tabs::with(|t| {
                if let Some(id) = t.active_id() {
                    t.close(id)
                }
            });
        }
        "select" => {
            let index: usize = arg.parse().unwrap_or(0);
            let id = tabs::SNAPSHOT.lock().unwrap().get(index).map(|t| t.id);
            if let Some(id) = id {
                tabs::with(|t| t.select(id));
            }
        }
        "back" => {
            tabs::with(|t| t.back());
        }
        "forward" => {
            tabs::with(|t| t.forward());
        }
        // Put the tab at <index> to sleep now (as if idle for the timeout).
        "sleep" => {
            let index: usize = arg.parse().unwrap_or(0);
            let id = tabs::SNAPSHOT.lock().unwrap().get(index).map(|t| t.id);
            if let Some(id) = id {
                tabs::with(|t| t.sleep(id));
            }
        }
        "reload" => {
            tabs::with(|t| t.reload());
        }
        "dump" => {
            let value = host.shared("kite.tabs", zgx_script::Value::Nil);
            let json = value.with_untracked(|v| v.to_json());
            let _ = std::fs::write(arg, json);
        }
        "quit" => tabs::request_quit(),
        "settings" => crate::control::open_settings(arg, None),
        // A ⌘-key sent into the active page, as if typed there: checks that
        // CEF hands Kite's shortcuts back (tabs.rs `shortcut`).
        "cmdkey" => {
            tabs::with(|t| t.send_cmd_key(arg.chars().next().unwrap_or('t')));
        }
        // ⌘<char> typed with the page focused: a real NSEvent through
        // NSApp's sendEvent:, as the keyboard would deliver it.
        "pagekey" => {
            tabs::with(|t| t.focus_page());
            cmd_key(arg.chars().next().unwrap_or('t'));
        }
        "click" => {
            let mut xy = arg.split_whitespace().filter_map(|v| v.parse::<f64>().ok());
            if let (Some(x), Some(y)) = (xy.next(), xy.next()) {
                mouse(&[(x, y), (x, y)]);
            }
        }
        "drag" => {
            let v: Vec<f64> = arg.split_whitespace().filter_map(|v| v.parse().ok()).collect();
            if v.len() >= 4 {
                // x y pairs; an odd last number: a rest at each point after the first (ms, one move per frame), for
                // spring-loading, or to look at the drag there.
                let rest = if v.len() % 2 == 1 { v[v.len() - 1] / 16. } else { 0. };
                let points: Vec<(f64, f64)> = v.chunks_exact(2).map(|p| (p[0], p[1])).collect();
                let mut path = vec![points[0]];
                for w in points.windows(2) {
                    let ((x, y), (x2, y2)) = (w[0], w[1]);
                    path.extend((1..=20).map(|i| (x + (x2 - x) * i as f64 / 20., y + (y2 - y) * i as f64 / 20.)));
                    path.extend(std::iter::repeat_n((x2, y2), rest as usize));
                }
                // The release where the last point is.
                path.push(*points.last().unwrap());
                mouse(&path);
            }
        }
        "scroll" => {
            let v: Vec<f64> = arg.split_whitespace().filter_map(|v| v.parse().ok()).collect();
            if v.len() == 3 {
                scroll(v[0], v[1], v[2] as i32);
            }
        }
        // The main window's size in points, its top left kept.
        "size" => {
            let v: Vec<f64> = arg.split_whitespace().filter_map(|v| v.parse().ok()).collect();
            let mtm = objc2::MainThreadMarker::new().unwrap();
            if let (2, Some(window)) = (v.len(), main_window(mtm)) {
                let f = window.frame();
                let top = f.origin.y + f.size.height;
                let rect = objc2_foundation::NSRect::new(objc2_foundation::NSPoint::new(f.origin.x, top - v[1]), objc2_foundation::NSSize::new(v[0], v[1]));
                window.setFrame_display(rect, true);
            }
        }
        "key" => cmd_key(arg.chars().next().unwrap_or('a')),
        "press" => press(arg),
        "type" => {
            for c in arg.chars() {
                key_event(c, objc2_app_kit::NSEventModifierFlags::empty(), 0);
            }
        }
        "js" => {
            tabs::with(|t| t.eval(arg));
        }
        "views" => {
            let mtm = objc2::MainThreadMarker::new().unwrap();
            let mut out = String::new();
            for window in objc2_app_kit::NSApp(mtm).windows().iter() {
                let f = window.frame();
                out.push_str(&format!("window visible={} key={} frame=({:.0},{:.0} {:.0}x{:.0})\n", window.isVisible(), window.isKeyWindow(), f.origin.x, f.origin.y, f.size.width, f.size.height));
                if let Some(view) = window.contentView() {
                    describe(&view, 0, &mut out);
                }
            }
            let _ = std::fs::write(if arg.is_empty() { "/tmp/kite-views.txt" } else { arg }, out);
        }
        "invoke" => {
            let (name, json) = arg.split_once(' ').unwrap_or((arg, "null"));
            let value = zgx_script::Value::from_json(json).unwrap_or(zgx_script::Value::Nil);
            if crate::safety::ACTIONS.contains(&name) {
                crate::safety::invoke(name, &value);
            } else if crate::pages::ACTIONS.contains(&name) {
                crate::pages::invoke(name, &value);
            } else if crate::tab_actions::ACTIONS.contains(&name) {
                let json = serde_json::from_str(&value.to_json()).unwrap_or(serde_json::Value::Null);
                crate::tab_actions::invoke(name, &json);
            } else if crate::profiles::ACTIONS.contains(&name) {
                crate::profiles::invoke(name, &serde_json::from_str(&value.to_json()).unwrap_or(serde_json::Value::Null));
            } else if crate::vault::ACTIONS.contains(&name) {
                crate::vault::invoke(name, &value);
            } else if crate::palette::ACTIONS.contains(&name) {
                crate::palette::invoke(name, &serde_json::from_str(&value.to_json()).unwrap_or(serde_json::Value::Null));
            } else if crate::sidebar::ACTIONS.contains(&name) {
                crate::sidebar::invoke(name, &value);
            } else if crate::extensions::ACTIONS.contains(&name) {
                crate::extensions::invoke(name, &value);
            } else if crate::computer::ACTIONS.contains(&name) {
                crate::computer::invoke(name, &value);
            } else if crate::assistant::ACTIONS.contains(&name) {
                crate::assistant::invoke(name, &serde_json::from_str(&value.to_json()).unwrap_or(serde_json::Value::Null));
            } else if crate::browser_prefs::ACTIONS.contains(&name) {
                crate::browser_prefs::invoke(name, &serde_json::from_str(&value.to_json()).unwrap_or(serde_json::Value::Null));
            } else if crate::tab_sleep::ACTIONS.contains(&name) {
                crate::tab_sleep::invoke(name, &serde_json::from_str(&value.to_json()).unwrap_or(serde_json::Value::Null));
            } else if crate::privacy::ACTIONS.contains(&name) {
                crate::privacy::invoke(name, &value);
            } else if crate::update::ACTIONS.contains(&name) {
                crate::update::invoke(name);
            } else if crate::import_engine::ACTIONS.contains(&name) {
                crate::import_engine::invoke(name, &serde_json::from_str(&value.to_json()).unwrap_or(serde_json::Value::Null));
            } else if name == "toggle_sidebar" {
                host.run_command(name);
            } else {
                crate::agent_runner::invoke(name, &value);
            }
        }
        "state" => {
            let keys = ["kite.chat", "kite.agents", "kite.chats", "kite.panel", "kite.providers", "kite.mcp", "kite.write_in_project", "kite.permission_mode", "kite.browsers", "kite.suggestions", "kite.notice", "kite.adblock", "kite.boosts", "kite.downloads", "kite.dialogs", "kite.zoom", "kite.private", "kite.running", "kite.pending_count", "kite.board", "kite.projects", "kite.automations", "kite.memory", "kite.ai_enabled", "kite.spaces", "kite.space", "kite.folders", "kite.archive", "kite.split", "kite.peek", "kite.switcher", "kite.checks", "kite.bin", "kite.appearance", "kite.sidebar", "kite.profiles", "kite.mentions", "kite.notifications", "kite.activity", "kite.activity_open", "kite.timeline", "kite.cli_installed", "kite.cli_full_access", "kite.save_login", "kite.autofill", "kite.passwords", "kite.password_revealed", "kite.awareness", "kite.computer", "kite.open_settings", "kite.page_summary", "kite.sidebar_width", "kite.bookmarks", "kite.extensions", "kite.site_info", "kite.space_profiles", "kite.closed", "kite.palette", "kite.import", "kite.assistant", "kite.capabilities", "kite.permission_prompt", "kite.site_permissions", "kite.dictation", "kite.loadouts", "kite.fullscreen", "kite.browser", "kite.remembered", "kite.tab_sleep", "kite.privacy", "kite.version"];
            let parts: Vec<String> = keys
                .iter()
                .map(|k| format!("{k:?}: {}", host.shared(k, zgx_script::Value::Nil).with_untracked(|v| v.to_json())))
                .collect();
            let _ = std::fs::write(arg, format!("{{{}}}", parts.join(",\n")));
        }
        _ => eprintln!("kite debug: unknown command {line:?}"),
    }
}

fn cmd_key(key: char) {
    // macOS virtual key codes for the keys Kite binds and the Edit menu's.
    let code: u16 = match key {
        'a' => 0,
        'c' => 8,
        'v' => 9,
        'x' => 7,
        'z' => 6,
        't' => 17,
        'w' => 13,
        'l' => 37,
        'r' => 15,
        '[' => 33,
        ']' => 30,
        _ => 0,
    };
    key_event(key, objc2_app_kit::NSEventModifierFlags::Command, code);
}

/// Kite's window: the largest visible one (DevTools and popups are smaller).
fn main_window(mtm: objc2::MainThreadMarker) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    let area = |w: &objc2_app_kit::NSWindow| (w.frame().size.width * w.frame().size.height) as i64;
    objc2_app_kit::NSApp(mtm).windows().iter().filter(|w| w.isVisible()).max_by_key(|w| area(w))
}

/// A press at the first point, dragged through the rest, released at the last (a click: the same point twice).
fn mouse(path: &[(f64, f64)]) {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
    use objc2_foundation::NSPoint;
    let mtm = objc2::MainThreadMarker::new().unwrap();
    let app = objc2_app_kit::NSApp(mtm);
    let Some(main) = main_window(mtm) else { return };
    // The press point on screen (from the main window's top left), then the frontmost Kite window there (a popup
    // is a window of its own); points in it start at its bottom left.
    let f = main.frame();
    let screen = |(x, y): (f64, f64)| NSPoint::new(f.origin.x + x, f.origin.y + f.size.height - y);
    let start = screen(path[0]);
    let inside = |w: &objc2_app_kit::NSWindow| {
        let r = w.frame();
        w.isVisible() && start.x >= r.origin.x && start.x < r.origin.x + r.size.width && start.y >= r.origin.y && start.y < r.origin.y + r.size.height
    };
    let main_number = main.windowNumber();
    let window = app.windows().iter().filter(|w| w.windowNumber() != main_number).find(|w| inside(w)).unwrap_or(main);
    let r = window.frame();
    let number = window.windowNumber();
    let at = |p: (f64, f64)| {
        let s = screen(p);
        NSPoint::new(s.x - r.origin.x, s.y - r.origin.y)
    };
    // The view under the press gets the press, the moves and the release, as AppKit hands them to it. Straight to
    // the view: a window that isn't key (another app in front) would take the press only to become key.
    let view = if window.windowNumber() == main_number {
        // Kite's window: the winit view takes the mouse (overlay planes and cut views over it only draw); a page's
        // own view under the press keeps it, as it would a hand's.
        let content = window.contentView();
        let hit = content.as_ref().and_then(|c| c.hitTest(at(path[0])));
        match (hit, content) {
            (Some(hit), _) if hit.class().name().to_str().is_ok_and(|n| n.starts_with("RenderWidget")) => hit,
            (_, Some(content)) => content,
            _ => return,
        }
    } else {
        let Some(view) = window.contentView().and_then(|c| c.hitTest(at(path[0]))) else { return };
        view
    };
    let last = path.len() - 1;
    // One event a frame, so the UI sees each move (hover, drag over, drop) as it would a hand's.
    for (i, p) in path.iter().enumerate() {
        let point = at(*p);
        let kind = if i == 0 { NSEventType::LeftMouseDown } else if i == last { NSEventType::LeftMouseUp } else { NSEventType::LeftMouseDragged };
        let view = view.clone();
        crate::engine::run_after(std::time::Duration::from_millis(16 * i as u64), move || {
            let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,
                point,
                NSEventModifierFlags::empty(),
                0.,
                number,
                None,
                0,
                1,
                1.,
            );
            let Some(event) = event else { return };
            match kind {
                // As NSWindow's sendEvent: does, the view pressed takes the keyboard first (a page then has focus).
                NSEventType::LeftMouseDown => {
                    if view.acceptsFirstResponder() {
                        if let Some(window) = view.window() {
                            window.makeFirstResponder(Some(&view));
                        }
                    }
                    view.mouseDown(&event)
                }
                NSEventType::LeftMouseUp => view.mouseUp(&event),
                _ => view.mouseDragged(&event),
            }
        });
    }
}

/// The pointer moved to (x, y) of the main window, then the wheel turned `lines` there: to the frontmost Kite
/// window at that point (a popup or dialog is a window of its own), as AppKit would hand them to its view.
fn scroll(x: f64, y: f64, lines: i32) {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
    use objc2_foundation::NSPoint;
    let mtm = objc2::MainThreadMarker::new().unwrap();
    let Some(main) = main_window(mtm) else { return };
    let f = main.frame();
    let at_screen = NSPoint::new(f.origin.x + x, f.origin.y + f.size.height - y);
    let inside = |w: &objc2_app_kit::NSWindow| {
        let r = w.frame();
        w.isVisible() && at_screen.x >= r.origin.x && at_screen.x < r.origin.x + r.size.width && at_screen.y >= r.origin.y && at_screen.y < r.origin.y + r.size.height
    };
    let main_number = main.windowNumber();
    let window = objc2_app_kit::NSApp(mtm).windows().iter().filter(|w| w.windowNumber() != main_number).find(|w| inside(w)).unwrap_or(main);
    let Some(view) = window.contentView() else { return };
    let r = window.frame();
    let point = NSPoint::new(at_screen.x - r.origin.x, at_screen.y - r.origin.y);
    let moved = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::MouseMoved, point, NSEventModifierFlags::empty(), 0., window.windowNumber(), None, 0, 0, 0.,
    );
    if let Some(moved) = moved {
        view.mouseMoved(&moved);
    }
    let screen_h = objc2_app_kit::NSScreen::screens(mtm).firstObject().map_or(0., |s| s.frame().size.height);
    let global = CGPoint { x: point.x, y: screen_h - point.y };
    unsafe {
        let cg = CGEventCreateScrollWheelEvent2(std::ptr::null(), 1, 1, -lines, 0, 0);
        if cg.is_null() {
            return;
        }
        // An NSEvent made from a CGEvent has no window: its location is the screen's (from the bottom left). Placed
        // so that it reads as the point in the window.
        CGEventSetLocation(cg, global);
        let event: Option<objc2::rc::Retained<NSEvent>> = objc2::msg_send![objc2::class!(NSEvent), eventWithCGEvent: cg.cast::<CGEvent>()];
        CFRelease(cg);
        if let Some(event) = event {
            view.scrollWheel(&event);
        }
    }
}

fn press(keys: &str) {
    use objc2_app_kit::NSEventModifierFlags as M;
    let mut flags = M::empty();
    let mut key = "";
    for part in keys.split('+') {
        match part {
            "cmd" => flags |= M::Command,
            "shift" => flags |= M::Shift,
            "opt" | "alt" => flags |= M::Option,
            "ctrl" => flags |= M::Control,
            k => key = k,
        }
    }
    let (c, code) = match key {
        "enter" => ('\r', 36),
        "esc" => ('\u{1b}', 53),
        "tab" => ('\t', 48),
        k => {
            let c = k.chars().next().unwrap_or('a');
            // US layout key codes.
            let code = "asdfhgzxcv_bqweryt123465=97-80]ou[ip_lj'k;\\,/nm.".find(c).unwrap_or(0) as u16;
            (c, code)
        }
    };
    key_event(c, flags, code);
}

fn key_event(key: char, flags: objc2_app_kit::NSEventModifierFlags, code: u16) {
    use objc2_app_kit::{NSEvent, NSEventType};
    use objc2_foundation::{NSPoint, NSString};
    let mtm = objc2::MainThreadMarker::new().unwrap();
    let app = objc2_app_kit::NSApp(mtm);
    let Some(window) = app.keyWindow().or_else(|| main_window(mtm)) else { return };
    // Kite may be in the background (the driver never brings it forward): its window is made key so the
    // responder chain and the menu bar's key equivalents (the Edit menu) behave as when it is in front.
    window.makeKeyWindow();
    let text = NSString::from_str(&key.to_string());
    for kind in [NSEventType::KeyDown, NSEventType::KeyUp] {
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            kind,
            NSPoint::new(0., 0.),
            flags,
            0.,
            window.windowNumber(),
            None,
            &text,
            &text,
            false,
            code,
        );
        let Some(event) = event else { continue };
        // A ⌘ key goes to the menu bar first, as AppKit does for the app in front: an item with that key
        // equivalent sends its action to the window's first responder (Kite in the background has no key window,
        // so this is done by hand).
        let menu = flags.contains(objc2_app_kit::NSEventModifierFlags::Command) && kind == NSEventType::KeyDown;
        if menu && menu_key(&app, &window, key, flags) {
            continue;
        }
        app.sendEvent(&event);
    }
}

/// The menu item for ⌘`key` (with `flags`), its action sent to `window`'s first responder; false when none.
fn menu_key(app: &objc2_app_kit::NSApplication, window: &objc2_app_kit::NSWindow, key: char, flags: objc2_app_kit::NSEventModifierFlags) -> bool {
    use objc2_app_kit::{NSEventModifierFlags as M, NSMenu};
    use objc2_foundation::NSObjectProtocol;
    fn find(menu: &NSMenu, key: &str, flags: M) -> Option<objc2::rc::Retained<objc2_app_kit::NSMenuItem>> {
        for item in menu.itemArray().iter() {
            let mask = item.keyEquivalentModifierMask() & (M::Command | M::Shift | M::Option | M::Control);
            if item.keyEquivalent().to_string().to_lowercase() == key && mask == flags & (M::Command | M::Shift | M::Option | M::Control) {
                return Some(item);
            }
            if let Some(sub) = item.submenu().and_then(|m| find(&m, key, flags)) {
                return Some(sub);
            }
        }
        None
    }
    let Some(item) = app.mainMenu().and_then(|m| find(&m, &key.to_string(), flags)) else { return false };
    let Some(action) = item.action() else { return false };
    // Who would take it: the first in the responder chain that answers the action; nobody: the key goes on as
    // a key event (zgx's own fields take ⌘A, ⌘C, ... that way).
    let mut responder = window.firstResponder();
    while let Some(r) = responder.as_ref().filter(|r| !r.respondsToSelector(action)) {
        responder = unsafe { r.nextResponder() };
    }
    let Some(target) = item.target().or_else(|| responder.map(|r| r.into_super().into_super())) else { return false };
    eprintln!("kite debug: menu {:?} ⌘{key}", item.title().to_string());
    let target: Option<objc2::rc::Retained<objc2::runtime::AnyObject>> = Some(target);
    unsafe { app.sendAction_to_from(action, target.as_deref(), Some(&item)) }
}

fn describe(view: &objc2_app_kit::NSView, depth: usize, out: &mut String) {
    let f = view.frame();
    out.push_str(&format!(
        "{}{} frame=({:.0},{:.0} {:.0}x{:.0}) hidden={} flipped={} layer={}\n",
        "  ".repeat(depth),
        view.class().name().to_str().unwrap_or("?"),
        f.origin.x,
        f.origin.y,
        f.size.width,
        f.size.height,
        view.isHidden(),
        view.isFlipped(),
        view.wantsLayer(),
    ));
    for child in view.subviews().iter() {
        describe(&child, depth + 1, out);
    }
}

// --- Capturing the app's own window (CoreGraphics + ImageIO). ---

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
type CFTypeRef = *const c_void;

/// Opaque, typed so objc2's checks see `^{__CGEvent=}` for `eventWithCGEvent:`.
#[repr(C)]
struct CGEvent {
    _private: [u8; 0],
}
unsafe impl objc2::encode::RefEncode for CGEvent {
    const ENCODING_REF: objc2::encode::Encoding = objc2::encode::Encoding::Pointer(&objc2::encode::Encoding::Struct("__CGEvent", &[]));
}

// computer_mac.rs declares it too, with its own CGRect.
#[allow(clashing_extern_declarations)]
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowListCreateImageFromArray(bounds: CGRect, windows: CFTypeRef, image_option: u32) -> CFTypeRef;
    fn CGMainDisplayID() -> u32;
    fn CGDisplayIsAsleep(display: u32) -> u32;
    fn CGEventCreateScrollWheelEvent2(source: CFTypeRef, units: u32, count: u32, w1: i32, w2: i32, w3: i32) -> CFTypeRef;
    fn CGEventSetLocation(event: CFTypeRef, at: CGPoint);
}
#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}
#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CGImageDestinationCreateWithURL(url: CFTypeRef, kind: CFTypeRef, count: usize, options: CFTypeRef) -> CFTypeRef;
    fn CGImageDestinationAddImage(dest: CFTypeRef, image: CFTypeRef, properties: CFTypeRef);
    fn CGImageDestinationFinalize(dest: CFTypeRef) -> bool;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFURLCreateFromFileSystemRepresentation(alloc: CFTypeRef, path: *const u8, len: isize, dir: bool) -> CFTypeRef;
    fn CFStringCreateWithCString(alloc: CFTypeRef, s: *const u8, encoding: u32) -> CFTypeRef;
    fn CFRelease(value: CFTypeRef);
    fn CFArrayCreate(alloc: CFTypeRef, values: *const CFTypeRef, count: isize, callbacks: CFTypeRef) -> CFTypeRef;
}

fn snapshot(path: &str) {
    let mtm = objc2::MainThreadMarker::new().unwrap();
    let Some(window) = main_window(mtm) else {
        eprintln!("kite debug: no window to snap");
        return;
    };
    // Kite's windows only, front to back (its popups and menus are windows of their own), over the main window's
    // frame; CG's global coordinates start at the top left of the main screen.
    let f = window.frame();
    let screen_h = objc2_app_kit::NSScreen::screens(mtm).firstObject().map_or(0., |s| s.frame().size.height);
    let rect = CGRect { x: f.origin.x, y: screen_h - f.origin.y - f.size.height, w: f.size.width, h: f.size.height };
    // Popups in front, the main window behind them.
    let mut ids: Vec<CFTypeRef> = objc2_app_kit::NSApp(mtm)
        .windows()
        .iter()
        .filter(|w| w.isVisible() && w.windowNumber() != window.windowNumber())
        .map(|w| w.windowNumber() as usize as CFTypeRef)
        .collect();
    ids.push(window.windowNumber() as usize as CFTypeRef);
    unsafe {
        let list = CFArrayCreate(std::ptr::null(), ids.as_ptr(), ids.len() as isize, std::ptr::null());
        let image = CGWindowListCreateImageFromArray(rect, list, 1 << 0);
        CFRelease(list);
        if image.is_null() {
            eprintln!("kite debug: window capture failed");
            return;
        }
        let url = CFURLCreateFromFileSystemRepresentation(std::ptr::null(), path.as_ptr(), path.len() as isize, false);
        let kind = CFStringCreateWithCString(std::ptr::null(), c"public.png".as_ptr().cast(), 0x0800_0100);
        let dest = CGImageDestinationCreateWithURL(url, kind, 1, std::ptr::null());
        CGImageDestinationAddImage(dest, image, std::ptr::null());
        if !CGImageDestinationFinalize(dest) {
            eprintln!("kite debug: could not write {path}");
        }
        for value in [dest, kind, url, image] {
            CFRelease(value);
        }
    }
}

/// Answer the modal NSOpenPanel `pick_folder` shows: point it at `dir` and
/// end it with OK, or cancel it. (The panel runs in a macOS service process:
/// its buttons can't be pressed from here, so this ends the modal session.)
fn answer_panel(arg: &str) {
    use objc2_app_kit::{NSApplication, NSModalResponseCancel, NSModalResponseOK, NSOpenPanel};
    let mtm = objc2::MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(mtm);
    let Some(window) = app.modalWindow() else {
        eprintln!("kite debug: no modal panel");
        return;
    };
    let Ok(panel) = window.downcast::<NSOpenPanel>() else { return };
    if arg == "cancel" {
        app.stopModalWithCode(NSModalResponseCancel);
    } else {
        let url = objc2_foundation::NSURL::fileURLWithPath(&objc2_foundation::NSString::from_str(arg));
        panel.setDirectoryURL(Some(&url));
        // The service applies the folder asynchronously.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(1500));
            crate::main_thread::run_in_modal(|| {
                let mtm = objc2::MainThreadMarker::new().unwrap();
                NSApplication::sharedApplication(mtm).stopModalWithCode(NSModalResponseOK);
            });
        });
    }
}
