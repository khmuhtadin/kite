//! Computer use: tools that drive other Mac apps through the Accessibility API, for agents of Kite's own chats
//! (`?chat=`). kite-app does the work (its [`Computer`]); this file defines what agents see, finds the target and
//! asks the Approver before every action (kite-perm `computer`), and holds the pure parts: the tree as text,
//! key combos and window coordinates.
use crate::{tools::s, Server};
use anyhow::{bail, Context};
use base64::Engine;
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};

/// What an action acts on, as kite-app resolved it.
#[derive(Debug, Clone, Default)]
pub struct Target {
    /// The app's name, as the Dock shows it.
    pub app: String,
    pub bundle_id: String,
    /// The element's label (`ref`) or what is under the point (`computer_click`); "" for the app as a whole.
    pub label: String,
    /// The process acted on (0 for `computer_open_app` of an app not running yet).
    pub pid: i32,
    /// A JPEG around the target, for the approval card. None without Screen Recording.
    pub preview: Option<Vec<u8>>,
}

/// A running app, for `computer_apps`.
#[derive(Debug, Clone)]
pub struct App {
    pub name: String,
    pub bundle_id: String,
    pub pid: i32,
    pub active: bool,
    /// On the denylist: computer tools refuse it.
    pub denied: bool,
}

/// What a tool returns.
pub enum Output {
    Text(String),
    Png(Vec<u8>),
}

/// Implemented by kite-app.
pub trait Computer: Send + Sync {
    /// Ok when the user turned computer use on and macOS lets Kite use Accessibility; else what is missing.
    fn ready(&self) -> anyhow::Result<()>;
    fn apps(&self) -> anyhow::Result<Vec<App>>;
    /// The target of `tool` with `args` (its `app`, `ref`, `x`/`y`; `name`/`bundle_id` for `computer_open_app`).
    /// Fails for apps on the denylist.
    fn target(&self, tool: &str, args: &Value) -> anyhow::Result<Target>;
    /// Run an approved tool for `chat`.
    fn run(&self, chat: i64, tool: &str, args: &Value) -> anyhow::Result<Output>;
}

static COMPUTER: OnceLock<Arc<dyn Computer>> = OnceLock::new();

/// Set once by the app. Without it these tools fail.
pub fn set_computer(c: Arc<dyn Computer>) {
    let _ = COMPUTER.set(c);
}

pub const NAMES: &[&str] = &[
    "computer_apps",
    "computer_snapshot",
    "computer_press",
    "computer_type",
    "computer_key",
    "computer_scroll",
    "computer_click",
    "computer_screenshot",
    "computer_open_app",
    "computer_menu",
];

pub(crate) fn list() -> Vec<Value> {
    let tool = |name: &str, description: &str, props: Value, required: &[&str], read_only: bool| {
        json!({
            "name": name,
            "description": description,
            "inputSchema": {"type": "object", "properties": props, "required": required, "additionalProperties": false},
            "annotations": {"readOnlyHint": read_only},
        })
    };
    let app = json!({"type": "string", "description": "The app's name (\"TextEdit\") or bundle id (\"com.apple.TextEdit\"), from computer_apps."});
    let r = json!({"type": "string", "description": "Element ref from computer_snapshot, like c12. Refs last until the app's next snapshot."});
    vec![
        tool("computer_apps", "Mac apps running now (name, bundle id, which is in front). Use computer tools only when the task needs an app outside the browser; for websites use the browser tools. Apps marked denied (Kite, terminals, Keychain Access, System Settings, password managers, ...) can't be controlled.",
            json!({}), &[], true),
        tool("computer_snapshot", "The front window of an app as an accessibility tree, one element per line: `c12: AXButton \"Send\"` (text fields show their value after `=`). Use the refs with computer_press, computer_type and computer_scroll. The user approves each action, so keep them few.",
            json!({"app": app, "maxNodes": {"type": "integer", "description": "At most this many elements (default 300)."}}), &["app"], false),
        tool("computer_press", "Press an element (AXPress): buttons, checkboxes, menu items, links. Returns the element's state after.",
            json!({"app": app, "ref": r}), &["app", "ref"], false),
        tool("computer_type", "Type text. With `ref`: a text field whose value can be set gets `text` as its whole value; else the element is focused and the text typed at its cursor. Without `ref`: typed into the focused element. \\n is Return.",
            json!({"app": app, "ref": r, "text": {"type": "string"}}), &["app", "text"], false),
        tool("computer_key", "Press a key combo in the app, e.g. \"cmd+s\", \"cmd+shift+z\", \"enter\", \"escape\", \"tab\", \"down\", \"f5\". Several combos separated by spaces run in order.",
            json!({"app": app, "keys": {"type": "string"}}), &["app", "keys"], false),
        tool("computer_scroll", "Scroll the app's window at an element (ref) or at its middle. dy > 0 scrolls down, dx > 0 right, in lines (default dy 5).",
            json!({"app": app, "ref": r, "dx": {"type": "number"}, "dy": {"type": "number"}}), &["app"], false),
        tool("computer_click", "Click at a point of the app's front window: x, y in points from its top-left corner, as on computer_screenshot. A last resort when the element has no ref; prefer computer_press.",
            json!({"app": app, "x": {"type": "number"}, "y": {"type": "number"}, "double": {"type": "boolean", "description": "Double-click."}}), &["app", "x", "y"], false),
        tool("computer_screenshot", "PNG of the app's front window (1 pixel = 1 point, so its coordinates are computer_click's). Needs Screen Recording; snapshot is cheaper when you only need text and refs.",
            json!({"app": app}), &["app"], false),
        tool("computer_open_app", "Open (or bring to the front) an app by name or bundle id. Returns its name and bundle id for the other tools.",
            json!({"name": {"type": "string", "description": "App name, e.g. \"TextEdit\"."}, "bundle_id": {"type": "string"}}), &[], false),
        tool("computer_menu", "Choose a menu bar item by its titles, e.g. [\"File\", \"Save…\"] or [\"Format\", \"Font\", \"Bold\"].",
            json!({"app": app, "path": {"type": "array", "items": {"type": "string"}}}), &["app", "path"], false),
    ]
}

/// One of [`NAMES`], else None.
pub(crate) fn call(server: &Server, name: &str, args: &Value, chat: Option<&str>) -> Option<anyhow::Result<Value>> {
    if !NAMES.contains(&name) {
        return None;
    }
    let run = || -> anyhow::Result<Value> {
        let chat: i64 = chat.and_then(|c| c.parse().ok()).context("computer tools are only for agents in Kite's chats")?;
        let computer = COMPUTER.get().context("computer use is not available here")?;
        computer.ready()?;
        if name == "computer_apps" {
            server.check(name, args.clone(), Some(&chat.to_string()))?;
            let lines: Vec<String> = computer
                .apps()?
                .iter()
                .map(|a| format!("{} ({}){}{}", a.name, a.bundle_id, if a.active { " [front]" } else { "" }, if a.denied { " [denied]" } else { "" }))
                .collect();
            return Ok(crate::tools::text(lines.join("\n")));
        }
        if name != "computer_open_app" {
            s(args, "app")?;
        }
        // What the user sees on the card is what runs: app and bundle id from kite-app, never from the agent.
        let target = computer.target(name, args)?;
        // Only the arguments the tool takes: nothing else reaches the card (an agent's own `preview` least of all).
        let mut checked = json!({});
        for key in ["ref", "text", "keys", "dx", "dy", "x", "y", "double", "path", "maxNodes"] {
            if let Some(v) = args.get(key) {
                checked[key] = v.clone();
            }
        }
        checked["pid"] = json!(target.pid);
        checked["app"] = json!(target.app);
        checked["bundle_id"] = json!(target.bundle_id);
        checked["label"] = json!(target.label);
        if let Some(jpeg) = &target.preview {
            checked["preview"] = json!(base64::engine::general_purpose::STANDARD.encode(jpeg));
        }
        server.check(name, checked.clone(), Some(&chat.to_string()))?;
        checked.as_object_mut().unwrap().remove("preview");
        Ok(match computer.run(chat, name, &checked)? {
            Output::Text(t) => crate::tools::text(t),
            Output::Png(png) => json!([{"type": "image", "data": base64::engine::general_purpose::STANDARD.encode(png), "mimeType": "image/png"}]),
        })
    };
    Some(run())
}

// ---------------------------------------------------------------- the tree as text

/// An element of an app's accessibility tree. `handle` is the caller's (its index in kite-app's list).
#[derive(Debug, Clone, Default)]
pub struct Node {
    pub role: String,
    /// Title, else description, else help.
    pub label: String,
    /// A text field's value, a checkbox's 0/1, ...
    pub value: String,
    pub enabled: bool,
    pub focused: bool,
    pub children: Vec<Node>,
    pub handle: usize,
}

/// Roles that only hold other elements: shown when they have a label, else their children move up.
const CONTAINERS: &[&str] = &["AXGroup", "AXSplitGroup", "AXLayoutArea", "AXLayoutItem", "AXUnknown", ""];

/// The tree as text, depth-first: `c<n>: <role> "<label>" = "<value>"`, two spaces per level, at most `max` elements.
/// Returns the text and the handles of the refs, in order (ref `c1` is `handles[0]`).
pub fn format_tree(root: &Node, max: usize) -> (String, Vec<usize>) {
    fn walk(n: &Node, depth: usize, max: usize, out: &mut Vec<String>, handles: &mut Vec<usize>) {
        if handles.len() >= max {
            return;
        }
        let skip = CONTAINERS.contains(&n.role.as_str()) && n.label.is_empty() && n.value.is_empty();
        let mut depth = depth;
        if !skip {
            handles.push(n.handle);
            let mut line = format!("{}c{}: {}", "  ".repeat(depth), handles.len(), n.role);
            if !n.label.is_empty() {
                line += &format!(" {:?}", cut(&n.label, 80));
            }
            if !n.value.is_empty() {
                line += &format!(" = {:?}", cut(&n.value, 200));
            }
            if !n.enabled {
                line += " (disabled)";
            }
            if n.focused {
                line += " (focused)";
            }
            out.push(line);
            depth += 1;
        }
        for c in &n.children {
            walk(c, depth, max, out, handles);
        }
    }
    let (mut out, mut handles) = (Vec::new(), Vec::new());
    walk(root, 0, max.max(1), &mut out, &mut handles);
    if handles.len() >= max {
        out.push(format!("… cut at {max} elements; pass a larger maxNodes for more"));
    }
    (out.join("\n"), handles)
}

/// At most `n` characters, with … when cut. Newlines become spaces.
pub fn cut(s: &str, n: usize) -> String {
    let s = s.replace(['\n', '\r'], " ");
    if s.chars().count() <= n {
        return s;
    }
    s.chars().take(n).collect::<String>() + "…"
}

/// `c12` -> 11 (an index into the handles). None for anything else.
pub fn ref_index(r: &str) -> Option<usize> {
    r.trim().strip_prefix('c')?.parse::<usize>().ok()?.checked_sub(1)
}

// ---------------------------------------------------------------- keys

/// A key press: a macOS virtual key code and CGEventFlags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub code: u16,
    pub flags: u64,
}

pub const FLAG_SHIFT: u64 = 1 << 17;
pub const FLAG_CONTROL: u64 = 1 << 18;
pub const FLAG_OPTION: u64 = 1 << 19;
pub const FLAG_COMMAND: u64 = 1 << 20;

/// Virtual key codes (ANSI layout).
fn code(name: &str) -> Option<u16> {
    let c = match name {
        "a" => 0, "s" => 1, "d" => 2, "f" => 3, "h" => 4, "g" => 5, "z" => 6, "x" => 7, "c" => 8, "v" => 9,
        "b" => 11, "q" => 12, "w" => 13, "e" => 14, "r" => 15, "y" => 16, "t" => 17, "1" => 18, "2" => 19,
        "3" => 20, "4" => 21, "6" => 22, "5" => 23, "=" => 24, "9" => 25, "7" => 26, "-" => 27, "8" => 28,
        "0" => 29, "]" => 30, "o" => 31, "u" => 32, "[" => 33, "i" => 34, "p" => 35, "l" => 37, "j" => 38,
        "'" => 39, "k" => 40, ";" => 41, "\\" => 42, "," => 43, "/" => 44, "n" => 45, "m" => 46, "." => 47,
        "`" => 50,
        "enter" | "return" => 36, "tab" => 48, "space" => 49, "backspace" | "delete" => 51, "escape" | "esc" => 53,
        "forwarddelete" => 117, "home" => 115, "end" => 119, "pageup" => 116, "pagedown" => 121,
        "left" => 123, "right" => 124, "down" => 125, "up" => 126,
        "f1" => 122, "f2" => 120, "f3" => 99, "f4" => 118, "f5" => 96, "f6" => 97, "f7" => 98, "f8" => 100,
        "f9" => 101, "f10" => 109, "f11" => 103, "f12" => 111,
        _ => return None,
    };
    Some(c)
}

/// "cmd+shift+z" -> one Key; "cmd+a backspace" -> two. Modifiers: cmd/command/meta, shift, ctrl/control,
/// alt/opt/option. Names are case-insensitive; "arrowdown" and "down" are the same.
pub fn parse_keys(keys: &str) -> anyhow::Result<Vec<Key>> {
    let mut out = Vec::new();
    for combo in keys.split_whitespace() {
        let mut flags = 0;
        let mut key = None;
        for part in combo.split('+') {
            let p = part.to_lowercase();
            let p = p.strip_prefix("arrow").unwrap_or(&p);
            match p {
                "cmd" | "command" | "meta" | "super" => flags |= FLAG_COMMAND,
                "shift" => flags |= FLAG_SHIFT,
                "ctrl" | "control" => flags |= FLAG_CONTROL,
                "alt" | "opt" | "option" => flags |= FLAG_OPTION,
                // "cmd++" splits into an empty part: the key is "+", which is shift+=.
                "" => {
                    flags |= FLAG_SHIFT;
                    key = Some(24);
                }
                _ if key.is_some() => bail!("{combo:?} has two keys"),
                _ => key = Some(code(p).with_context(|| format!("unknown key {part:?} in {combo:?}"))?),
            }
        }
        out.push(Key { code: key.with_context(|| format!("{combo:?} has no key, only modifiers"))?, flags });
    }
    if out.is_empty() {
        bail!("no keys");
    }
    Ok(out)
}

// ---------------------------------------------------------------- coordinates

/// A rectangle in screen points (origin top-left of the main display, y down), as CoreGraphics has windows.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A point of a window (from its top-left corner) on the screen. None when it is outside the window.
pub fn to_screen(window: Rect, x: f64, y: f64) -> Option<(f64, f64)> {
    if !(x.is_finite() && y.is_finite()) || x < 0.0 || y < 0.0 || x >= window.w || y >= window.h {
        return None;
    }
    Some((window.x + x, window.y + y))
}

/// `r` grown by `pad` on each side and kept inside `bounds`, in `bounds`' own coordinates (for cropping a window
/// picture around an element). None when they don't overlap.
pub fn crop(bounds: Rect, r: Rect, pad: f64) -> Option<Rect> {
    let x0 = (r.x - pad - bounds.x).max(0.0);
    let y0 = (r.y - pad - bounds.y).max(0.0);
    let x1 = (r.x + r.w + pad - bounds.x).min(bounds.w);
    let y1 = (r.y + r.h + pad - bounds.y).min(bounds.h);
    (x1 > x0 && y1 > y0).then_some(Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(role: &str, label: &str, value: &str, handle: usize, children: Vec<Node>) -> Node {
        Node { role: role.into(), label: label.into(), value: value.into(), enabled: true, focused: false, children, handle }
    }

    #[test]
    fn tree_as_text_with_refs() {
        let mut field = n("AXTextField", "To", "maya@studio.co", 4, vec![]);
        field.focused = true;
        let mut off = n("AXButton", "Archive", "", 6, vec![]);
        off.enabled = false;
        let root = n("AXWindow", "New Message", "", 0, vec![
            // A plain group folds away: its children move up a level.
            n("AXGroup", "", "", 1, vec![n("AXButton", "Send", "", 2, vec![]), n("AXStaticText", "", "Line one\nline two", 3, vec![])]),
            field,
            n("AXGroup", "Toolbar", "", 5, vec![off]),
        ]);
        let (text, handles) = format_tree(&root, 300);
        assert_eq!(
            text,
            "c1: AXWindow \"New Message\"\n  c2: AXButton \"Send\"\n  c3: AXStaticText = \"Line one line two\"\n  c4: AXTextField \"To\" = \"maya@studio.co\" (focused)\n  c5: AXGroup \"Toolbar\"\n    c6: AXButton \"Archive\" (disabled)"
        );
        assert_eq!(handles, vec![0, 2, 3, 4, 5, 6]);
        assert_eq!(ref_index("c4").map(|i| handles[i]), Some(4));
        assert_eq!((ref_index("c0"), ref_index("e4"), ref_index("cx")), (None, None, None));

        let (cut_text, cut_handles) = format_tree(&root, 2);
        assert_eq!(cut_handles, vec![0, 2]);
        assert!(cut_text.ends_with("… cut at 2 elements; pass a larger maxNodes for more"), "{cut_text}");
        assert_eq!(cut("abcdef", 3), "abc…");
    }

    #[test]
    fn key_combos() {
        let k = |code, flags| Key { code, flags };
        assert_eq!(parse_keys("cmd+s").unwrap(), vec![k(1, FLAG_COMMAND)]);
        assert_eq!(parse_keys("Cmd+Shift+Z").unwrap(), vec![k(6, FLAG_COMMAND | FLAG_SHIFT)]);
        assert_eq!(parse_keys("enter").unwrap(), vec![k(36, 0)]);
        assert_eq!(parse_keys("ctrl+alt+ArrowDown").unwrap(), vec![k(125, FLAG_CONTROL | FLAG_OPTION)]);
        assert_eq!(parse_keys("cmd+a backspace").unwrap(), vec![k(0, FLAG_COMMAND), k(51, 0)]);
        assert_eq!(parse_keys("cmd++").unwrap(), vec![k(24, FLAG_COMMAND | FLAG_SHIFT)]);
        assert_eq!(parse_keys("F5 esc").unwrap(), vec![k(96, 0), k(53, 0)]);
        for bad in ["", "cmd", "cmd+shift", "hyper+q", "a+b", "cmd+ü"] {
            assert!(parse_keys(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn window_points_to_the_screen() {
        let w = Rect { x: 100.0, y: 50.0, w: 800.0, h: 600.0 };
        assert_eq!(to_screen(w, 0.0, 0.0), Some((100.0, 50.0)));
        assert_eq!(to_screen(w, 10.5, 20.0), Some((110.5, 70.0)));
        assert_eq!(to_screen(w, 799.0, 599.0), Some((899.0, 649.0)));
        for (x, y) in [(800.0, 10.0), (10.0, 600.0), (-1.0, 5.0), (5.0, -0.1), (f64::NAN, 1.0)] {
            assert_eq!(to_screen(w, x, y), None, "{x} {y}");
        }
        // A second display left of the main one has negative x.
        let left = Rect { x: -1440.0, y: 0.0, w: 1440.0, h: 900.0 };
        assert_eq!(to_screen(left, 40.0, 30.0), Some((-1400.0, 30.0)));
    }

    #[test]
    fn crop_around_an_element() {
        let win = Rect { x: 100.0, y: 50.0, w: 800.0, h: 600.0 };
        assert_eq!(crop(win, Rect { x: 200.0, y: 100.0, w: 50.0, h: 20.0 }, 10.0), Some(Rect { x: 90.0, y: 40.0, w: 70.0, h: 40.0 }));
        // Kept inside the window.
        assert_eq!(crop(win, Rect { x: 95.0, y: 45.0, w: 20.0, h: 20.0 }, 10.0), Some(Rect { x: 0.0, y: 0.0, w: 25.0, h: 25.0 }));
        assert_eq!(crop(win, Rect { x: 1000.0, y: 100.0, w: 10.0, h: 10.0 }, 10.0), None);
    }
}
