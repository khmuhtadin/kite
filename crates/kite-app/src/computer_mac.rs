//! macOS for computer use: the Accessibility API (AXUIElement), CoreGraphics events and window pictures, and
//! NSWorkspace's running apps. Plain FFI; CoreFoundation objects are held in `Cf`, which releases them.
//! Any thread (AX is IPC); callers wrap work in an autorelease pool.
use kite_mcp::computer::{Key, Node, Rect};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::NSString;
use std::ffi::c_void;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

type CFTypeRef = *const c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGSize {
    w: f64,
    h: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: CFTypeRef) -> bool;
    static kAXTrustedCheckOptionPrompt: CFTypeRef;
    fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
    fn AXUIElementCopyAttributeValue(el: CFTypeRef, attr: CFTypeRef, value: *mut CFTypeRef) -> i32;
    fn AXUIElementSetAttributeValue(el: CFTypeRef, attr: CFTypeRef, value: CFTypeRef) -> i32;
    fn AXUIElementIsAttributeSettable(el: CFTypeRef, attr: CFTypeRef, settable: *mut u8) -> i32;
    fn AXUIElementPerformAction(el: CFTypeRef, action: CFTypeRef) -> i32;
    fn AXUIElementSetMessagingTimeout(el: CFTypeRef, seconds: f32) -> i32;
    fn AXUIElementCopyElementAtPosition(app: CFTypeRef, x: f32, y: f32, el: *mut CFTypeRef) -> i32;
    fn AXValueGetValue(value: CFTypeRef, kind: u32, out: *mut c_void) -> u8;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: CFTypeRef);
    fn CFRetain(cf: CFTypeRef) -> CFTypeRef;
    fn CFGetTypeID(cf: CFTypeRef) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFArrayGetCount(a: CFTypeRef) -> isize;
    fn CFArrayGetTypeID() -> usize;
    fn CFArrayGetValueAtIndex(a: CFTypeRef, i: isize) -> CFTypeRef;
    fn CFBooleanGetValue(b: CFTypeRef) -> u8;
    fn CFNumberGetValue(n: CFTypeRef, kind: isize, out: *mut c_void) -> u8;
    fn CFDictionaryGetValue(d: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    fn CFStringCreateWithBytes(alloc: CFTypeRef, bytes: *const u8, len: isize, encoding: u32, external: u8) -> CFTypeRef;
    static kCFBooleanTrue: CFTypeRef;
    fn CFDataCreateMutable(alloc: CFTypeRef, capacity: isize) -> CFTypeRef;
    fn CFDataGetLength(data: CFTypeRef) -> isize;
    fn CFDataGetBytePtr(data: CFTypeRef) -> *const u8;
    fn CFURLGetTypeID() -> usize;
    fn CFURLCreateWithString(alloc: CFTypeRef, s: CFTypeRef, base: CFTypeRef) -> CFTypeRef;
    fn CFURLCopyFileSystemPath(url: CFTypeRef, style: isize) -> CFTypeRef;
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CGImageDestinationCreateWithData(data: CFTypeRef, kind: CFTypeRef, count: usize, options: CFTypeRef) -> CFTypeRef;
    fn CGImageDestinationAddImage(dest: CFTypeRef, image: CFTypeRef, props: CFTypeRef);
    fn CGImageDestinationFinalize(dest: CFTypeRef) -> bool;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> CFTypeRef;
    // Deprecated in the SDK headers, still exported (from SkyLight) and working.
    fn CGWindowListCreateImage(bounds: CGRect, option: u32, window: u32, image_option: u32) -> CFTypeRef;
    fn CGImageCreateWithImageInRect(image: CFTypeRef, rect: CGRect) -> CFTypeRef;
    fn CGRectMakeWithDictionaryRepresentation(dict: CFTypeRef, rect: *mut CGRect) -> bool;
    fn CGEventCreateKeyboardEvent(source: CFTypeRef, key: u16, down: bool) -> CFTypeRef;
    fn CGEventKeyboardSetUnicodeString(event: CFTypeRef, len: usize, chars: *const u16);
    fn CGEventSetFlags(event: CFTypeRef, flags: u64);
    fn CGEventPostToPid(pid: i32, event: CFTypeRef);
    fn CGEventPost(tap: u32, event: CFTypeRef);
    fn CGEventCreateMouseEvent(source: CFTypeRef, kind: u32, at: CGPoint, button: u32) -> CFTypeRef;
    fn CGEventSetIntegerValueField(event: CFTypeRef, field: u32, value: i64);
    fn CGEventCreateScrollWheelEvent2(source: CFTypeRef, units: u32, count: u32, w1: i32, w2: i32, w3: i32) -> CFTypeRef;
    fn CGEventSetLocation(event: CFTypeRef, at: CGPoint);
    static kCGWindowOwnerPID: CFTypeRef;
    static kCGWindowOwnerName: CFTypeRef;
    static kCGWindowNumber: CFTypeRef;
    static kCGWindowBounds: CFTypeRef;
    static kCGWindowLayer: CFTypeRef;
    static kCGWindowAlpha: CFTypeRef;
}

/// A CoreFoundation object we own (released on drop).
pub struct Cf(CFTypeRef);

unsafe impl Send for Cf {}
unsafe impl Sync for Cf {}

impl Drop for Cf {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) }
        }
    }
}

impl Clone for Cf {
    fn clone(&self) -> Cf {
        Cf(unsafe { CFRetain(self.0) })
    }
}

impl Cf {
    fn owned(p: CFTypeRef) -> Option<Cf> {
        (!p.is_null()).then_some(Cf(p))
    }
}

fn cfstr(s: &str) -> Cf {
    Cf(unsafe { CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as isize, 0x0800_0100, 0) })
}

/// A CFString's text (toll-free bridged to NSString); "" for anything else.
fn text_of(p: CFTypeRef) -> String {
    if p.is_null() || unsafe { CFGetTypeID(p) } != unsafe { CFStringGetTypeID() } {
        return String::new();
    }
    unsafe { &*(p as *const NSString) }.to_string()
}

fn number_of(p: CFTypeRef) -> Option<f64> {
    if p.is_null() || unsafe { CFGetTypeID(p) } != unsafe { CFNumberGetTypeID() } {
        return None;
    }
    let mut v = 0f64;
    (unsafe { CFNumberGetValue(p, 13, &mut v as *mut f64 as *mut c_void) } != 0).then_some(v)
}

// ---------------------------------------------------------------- permissions

pub fn accessibility() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// macOS shows its "Kite would like to control this computer" prompt (once; later it only opens Settings).
pub fn ask_accessibility() {
    let dict: Retained<AnyObject> = unsafe {
        let key = kAXTrustedCheckOptionPrompt as *const AnyObject;
        let yes = kCFBooleanTrue as *const AnyObject;
        msg_send![class!(NSDictionary), dictionaryWithObject: yes, forKey: key]
    };
    unsafe { AXIsProcessTrustedWithOptions(Retained::as_ptr(&dict) as CFTypeRef) };
}

pub fn screen_recording() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

pub fn ask_screen_recording() {
    unsafe { CGRequestScreenCaptureAccess() };
}

// ---------------------------------------------------------------- apps

#[derive(Debug, Clone)]
pub struct RunningApp {
    pub name: String,
    pub bundle_id: String,
    pub pid: i32,
    pub active: bool,
}

fn ns_string(obj: &AnyObject, sel: &str) -> String {
    let s: Option<Retained<NSString>> = match sel {
        "localizedName" => unsafe { msg_send![obj, localizedName] },
        _ => unsafe { msg_send![obj, bundleIdentifier] },
    };
    s.map(|s| s.to_string()).unwrap_or_default()
}

/// Regular apps (with a Dock icon), front one first.
pub fn running_apps() -> Vec<RunningApp> {
    let ws: Retained<AnyObject> = unsafe { msg_send![class!(NSWorkspace), sharedWorkspace] };
    let list: Retained<AnyObject> = unsafe { msg_send![&*ws, runningApplications] };
    let count: usize = unsafe { msg_send![&*list, count] };
    let mut out = Vec::new();
    for i in 0..count {
        let app: Retained<AnyObject> = unsafe { msg_send![&*list, objectAtIndex: i] };
        let policy: isize = unsafe { msg_send![&*app, activationPolicy] };
        let terminated: bool = unsafe { msg_send![&*app, isTerminated] };
        if policy != 0 || terminated {
            continue;
        }
        out.push(RunningApp {
            name: ns_string(&app, "localizedName"),
            bundle_id: ns_string(&app, "bundleIdentifier"),
            pid: unsafe { msg_send![&*app, processIdentifier] },
            active: unsafe { msg_send![&*app, isActive] },
        });
    }
    out.sort_by_key(|a| !a.active);
    out
}

/// An installed app by bundle id or name: (path, bundle id, name).
pub fn installed(bundle_id: Option<&str>, name: Option<&str>) -> Option<(String, String, String)> {
    let path = match (bundle_id, name) {
        (Some(id), _) => {
            let ws: Retained<AnyObject> = unsafe { msg_send![class!(NSWorkspace), sharedWorkspace] };
            let id = NSString::from_str(id);
            let url: Option<Retained<AnyObject>> = unsafe { msg_send![&*ws, URLForApplicationWithBundleIdentifier: &*id] };
            let path: Option<Retained<NSString>> = url.and_then(|u| unsafe { msg_send![&*u, path] });
            path?.to_string()
        }
        (None, Some(name)) => {
            let file = format!("{}.app", name.trim().trim_end_matches(".app"));
            if file.contains('/') {
                return None;
            }
            let home = std::env::var("HOME").unwrap_or_default();
            ["/Applications", "/System/Applications", "/System/Applications/Utilities", "/Applications/Utilities", &format!("{home}/Applications")]
                .iter()
                .map(|d| format!("{d}/{file}"))
                .find(|p| std::path::Path::new(p).exists())?
        }
        (None, None) => return None,
    };
    let ns_path = NSString::from_str(&path);
    let bundle: Option<Retained<AnyObject>> = unsafe { msg_send![class!(NSBundle), bundleWithPath: &*ns_path] };
    let id = ns_string(&bundle?.clone(), "bundleIdentifier");
    let name = std::path::Path::new(&path).file_stem()?.to_string_lossy().to_string();
    (!id.is_empty()).then_some((path, id, name))
}

// ---------------------------------------------------------------- elements

/// An accessibility element.
#[derive(Clone)]
pub struct El(Cf);

impl El {
    pub fn app(pid: i32) -> El {
        let el = Cf(unsafe { AXUIElementCreateApplication(pid) });
        unsafe { AXUIElementSetMessagingTimeout(el.0, 2.0) };
        El(el)
    }

    fn attr(&self, name: &str) -> Option<Cf> {
        let mut v: CFTypeRef = std::ptr::null();
        let err = unsafe { AXUIElementCopyAttributeValue(self.0 .0, cfstr(name).0, &mut v) };
        if err == 0 { Cf::owned(v) } else { None }
    }

    pub fn string(&self, name: &str) -> String {
        self.attr(name).map(|v| text_of(v.0)).unwrap_or_default()
    }

    fn bool(&self, name: &str) -> Option<bool> {
        let v = self.attr(name)?;
        (unsafe { CFGetTypeID(v.0) } == unsafe { CFBooleanGetTypeID() }).then(|| unsafe { CFBooleanGetValue(v.0) } != 0)
    }

    pub fn el(&self, name: &str) -> Option<El> {
        self.attr(name).map(El)
    }

    pub fn children(&self) -> Vec<El> {
        self.els("AXChildren")
    }

    /// An attribute that holds elements (AXChildren, AXSelectedChildren, AXSelectedRows).
    pub fn els(&self, name: &str) -> Vec<El> {
        let Some(list) = self.attr(name) else { return Vec::new() };
        if unsafe { CFGetTypeID(list.0) } != unsafe { CFArrayGetTypeID() } {
            return Vec::new();
        }
        let n = unsafe { CFArrayGetCount(list.0) };
        (0..n).map(|i| El(Cf(unsafe { CFRetain(CFArrayGetValueAtIndex(list.0, i)) }))).collect()
    }

    /// A file URL attribute (AXURL, AXDocument; a URL or its text) as a path; "" when it is none.
    pub fn path(&self, name: &str) -> String {
        let Some(v) = self.attr(name) else { return String::new() };
        let url = if unsafe { CFGetTypeID(v.0) } == unsafe { CFURLGetTypeID() } {
            Some(v)
        } else if text_of(v.0).starts_with("file://") {
            Cf::owned(unsafe { CFURLCreateWithString(std::ptr::null(), v.0, std::ptr::null()) })
        } else {
            None
        };
        // kCFURLPOSIXPathStyle
        url.and_then(|u| Cf::owned(unsafe { CFURLCopyFileSystemPath(u.0, 0) })).map(|p| text_of(p.0)).unwrap_or_default()
    }

    /// AXValue as text: a string, a number, or a checkbox's 0/1.
    pub fn value(&self) -> String {
        let Some(v) = self.attr("AXValue") else { return String::new() };
        if let Some(n) = number_of(v.0) {
            return if n.fract() == 0.0 { format!("{n:.0}") } else { format!("{n}") };
        }
        text_of(v.0)
    }

    pub fn role(&self) -> String {
        self.string("AXRole")
    }

    /// Title, else description, else placeholder, else help.
    pub fn label(&self) -> String {
        ["AXTitle", "AXDescription", "AXPlaceholderValue", "AXHelp"].iter().map(|a| self.string(a)).find(|s| !s.trim().is_empty()).unwrap_or_default()
    }

    /// What the approval card names: the label, else the role description ("text area"), else the role.
    pub fn name(&self) -> String {
        let label = self.label();
        if !label.is_empty() {
            return label;
        }
        let desc = self.string("AXRoleDescription");
        if desc.is_empty() { self.role() } else { desc }
    }

    /// On the screen, in points (top-left origin).
    pub fn frame(&self) -> Option<Rect> {
        let pos = self.attr("AXPosition")?;
        let size = self.attr("AXSize")?;
        let (mut p, mut s) = (CGPoint::default(), CGSize::default());
        let ok = unsafe { AXValueGetValue(pos.0, 1, &mut p as *mut CGPoint as *mut c_void) != 0 && AXValueGetValue(size.0, 2, &mut s as *mut CGSize as *mut c_void) != 0 };
        ok.then_some(Rect { x: p.x, y: p.y, w: s.w, h: s.h })
    }

    pub fn settable(&self, name: &str) -> bool {
        let mut b = 0u8;
        unsafe { AXUIElementIsAttributeSettable(self.0 .0, cfstr(name).0, &mut b) == 0 && b != 0 }
    }

    pub fn set_string(&self, name: &str, value: &str) -> anyhow::Result<()> {
        let err = unsafe { AXUIElementSetAttributeValue(self.0 .0, cfstr(name).0, cfstr(value).0) };
        anyhow::ensure!(err == 0, "could not set {name} (AX error {err})");
        Ok(())
    }

    pub fn set_true(&self, name: &str) -> anyhow::Result<()> {
        let err = unsafe { AXUIElementSetAttributeValue(self.0 .0, cfstr(name).0, kCFBooleanTrue) };
        anyhow::ensure!(err == 0, "could not set {name} (AX error {err})");
        Ok(())
    }

    pub fn perform(&self, action: &str) -> anyhow::Result<()> {
        let err = unsafe { AXUIElementPerformAction(self.0 .0, cfstr(action).0) };
        anyhow::ensure!(err == 0, "{action} failed (AX error {err})");
        Ok(())
    }

    /// The app's element at a screen point.
    pub fn at(&self, x: f64, y: f64) -> Option<El> {
        let mut v: CFTypeRef = std::ptr::null();
        let err = unsafe { AXUIElementCopyElementAtPosition(self.0 .0, x as f32, y as f32, &mut v) };
        if err == 0 { Cf::owned(v).map(El) } else { None }
    }

    /// The app's front window: focused, else main, else the first.
    pub fn front_window(&self) -> Option<El> {
        self.el("AXFocusedWindow").or_else(|| self.el("AXMainWindow")).or_else(|| self.children().into_iter().find(|c| c.role() == "AXWindow"))
    }

    pub fn focused(&self) -> bool {
        self.bool("AXFocused") == Some(true)
    }
}

/// The tree under `root` (at most `limit` elements visited, 40 levels), and the elements by `Node::handle`.
pub fn tree(root: &El, limit: usize) -> (Node, Vec<El>) {
    fn walk(el: El, depth: usize, limit: usize, all: &mut Vec<El>) -> Node {
        let handle = all.len();
        all.push(el.clone());
        let mut node = Node { role: el.role(), label: el.label(), value: el.value(), enabled: el.bool("AXEnabled") != Some(false), focused: el.focused(), children: Vec::new(), handle };
        if depth < 40 {
            for c in el.children() {
                if all.len() >= limit {
                    break;
                }
                node.children.push(walk(c, depth + 1, limit, all));
            }
        }
        node
    }
    let mut all = Vec::new();
    let node = walk(root.clone(), 0, limit, &mut all);
    (node, all)
}

/// A menu bar item by titles (["File", "Save…"]); "..." matches "…", case is ignored.
pub fn menu_item(app: &El, path: &[String]) -> anyhow::Result<El> {
    let norm = |s: &str| s.trim().replace("...", "…").to_lowercase();
    let mut at = app.el("AXMenuBar").ok_or_else(|| anyhow::anyhow!("the app has no menu bar"))?;
    for (i, title) in path.iter().enumerate() {
        // A menu bar item or menu item holds its AXMenu as its one child.
        let holder = if i == 0 { at.clone() } else { at.children().into_iter().find(|c| c.role() == "AXMenu").unwrap_or(at.clone()) };
        let items = holder.children();
        at = items
            .iter()
            .find(|c| norm(&c.string("AXTitle")) == norm(title))
            .cloned()
            .ok_or_else(|| {
                let names: Vec<String> = items.iter().map(|c| c.string("AXTitle")).filter(|t| !t.is_empty()).collect();
                anyhow::anyhow!("no menu item {title:?}; there are: {}", names.join(", "))
            })?;
    }
    Ok(at)
}

// ---------------------------------------------------------------- windows

pub struct Window {
    pub id: u32,
    pub frame: Rect,
}

fn windows_on_screen() -> Option<Cf> {
    // kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, front to back.
    Cf::owned(unsafe { CGWindowListCopyWindowInfo(1 | 16, 0) })
}

fn dict_rect(d: CFTypeRef) -> Rect {
    let mut r = CGRect::default();
    unsafe { CGRectMakeWithDictionaryRepresentation(CFDictionaryGetValue(d, kCGWindowBounds), &mut r) };
    Rect { x: r.origin.x, y: r.origin.y, w: r.size.w, h: r.size.h }
}

/// The app's window on the screen with this frame (AX's front window), else its frontmost normal one.
pub fn window(pid: i32, frame: Option<Rect>) -> Option<Window> {
    let list = windows_on_screen()?;
    let mut first = None;
    for i in 0..unsafe { CFArrayGetCount(list.0) } {
        let d = unsafe { CFArrayGetValueAtIndex(list.0, i) };
        let owner = number_of(unsafe { CFDictionaryGetValue(d, kCGWindowOwnerPID) }).unwrap_or(-1.0) as i32;
        let layer = number_of(unsafe { CFDictionaryGetValue(d, kCGWindowLayer) }).unwrap_or(-1.0);
        if owner != pid || layer != 0.0 {
            continue;
        }
        let w = Window { id: number_of(unsafe { CFDictionaryGetValue(d, kCGWindowNumber) }).unwrap_or(0.0) as u32, frame: dict_rect(d) };
        if frame.is_some_and(|f| (f.x - w.frame.x).abs() < 2.0 && (f.y - w.frame.y).abs() < 2.0 && (f.w - w.frame.w).abs() < 2.0) {
            return Some(w);
        }
        first.get_or_insert(w);
    }
    first
}

/// The process whose window is on top at a screen point (see-through windows and the Window Server's own skipped).
pub fn owner_at(x: f64, y: f64) -> Option<i32> {
    let list = windows_on_screen()?;
    for i in 0..unsafe { CFArrayGetCount(list.0) } {
        let d = unsafe { CFArrayGetValueAtIndex(list.0, i) };
        let r = dict_rect(d);
        if x < r.x || y < r.y || x >= r.x + r.w || y >= r.y + r.h {
            continue;
        }
        if number_of(unsafe { CFDictionaryGetValue(d, kCGWindowAlpha) }).unwrap_or(1.0) == 0.0
            || text_of(unsafe { CFDictionaryGetValue(d, kCGWindowOwnerName) }) == "Window Server"
        {
            continue;
        }
        return number_of(unsafe { CFDictionaryGetValue(d, kCGWindowOwnerPID) }).map(|p| p as i32);
    }
    None
}

/// A window's picture, 1 pixel per point; `part`: a rectangle of it (window coordinates). PNG or JPEG.
pub fn picture(window: u32, part: Option<Rect>, png: bool) -> Option<Vec<u8>> {
    let null = CGRect { origin: CGPoint { x: f64::INFINITY, y: f64::INFINITY }, size: CGSize::default() };
    // kCGWindowListOptionIncludingWindow; kCGWindowImageBoundsIgnoreFraming | kCGWindowImageNominalResolution.
    let mut image = Cf::owned(unsafe { CGWindowListCreateImage(null, 8, window, 1 | 512) })?;
    if let Some(p) = part {
        let rect = CGRect { origin: CGPoint { x: p.x, y: p.y }, size: CGSize { w: p.w, h: p.h } };
        image = Cf::owned(unsafe { CGImageCreateWithImageInRect(image.0, rect) })?;
    }
    let data = Cf::owned(unsafe { CFDataCreateMutable(std::ptr::null(), 0) })?;
    let kind = cfstr(if png { "public.png" } else { "public.jpeg" });
    let dest = Cf::owned(unsafe { CGImageDestinationCreateWithData(data.0, kind.0, 1, std::ptr::null()) })?;
    unsafe { CGImageDestinationAddImage(dest.0, image.0, std::ptr::null()) };
    if !unsafe { CGImageDestinationFinalize(dest.0) } {
        return None;
    }
    let len = unsafe { CFDataGetLength(data.0) } as usize;
    Some(unsafe { std::slice::from_raw_parts(CFDataGetBytePtr(data.0), len) }.to_vec())
}

// ---------------------------------------------------------------- input

fn post_key(pid: i32, code: u16, flags: u64, chars: Option<&[u16]>) {
    for down in [true, false] {
        let Some(ev) = Cf::owned(unsafe { CGEventCreateKeyboardEvent(std::ptr::null(), code, down) }) else { continue };
        unsafe {
            CGEventSetFlags(ev.0, flags);
            if let Some(c) = chars {
                CGEventKeyboardSetUnicodeString(ev.0, c.len(), c.as_ptr());
            }
            CGEventPostToPid(pid, ev.0);
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

/// Key combos, to the app's process only.
pub fn keys(pid: i32, keys: &[Key], go_on: &dyn Fn() -> bool) -> anyhow::Result<()> {
    for k in keys {
        anyhow::ensure!(go_on(), "stopped by the user");
        post_key(pid, k.code, k.flags, None);
        std::thread::sleep(Duration::from_millis(30));
    }
    Ok(())
}

/// Text as key events with their characters, to the app's process only; \n is Return.
pub fn type_text(pid: i32, text: &str, go_on: &dyn Fn() -> bool) -> anyhow::Result<()> {
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            anyhow::ensure!(go_on(), "stopped by the user");
            post_key(pid, 36, 0, None);
        }
        let units: Vec<u16> = line.encode_utf16().collect();
        for chunk in units.chunks(16) {
            anyhow::ensure!(go_on(), "stopped by the user");
            post_key(pid, 0, 0, Some(chunk));
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    Ok(())
}

fn post_mouse(kind: u32, x: f64, y: f64, clicks: i64) {
    if let Some(ev) = Cf::owned(unsafe { CGEventCreateMouseEvent(std::ptr::null(), kind, CGPoint { x, y }, 0) }) {
        unsafe {
            if clicks > 0 {
                // kCGMouseEventClickState
                CGEventSetIntegerValueField(ev.0, 1, clicks);
            }
            CGEventPost(0, ev.0);
        }
    }
}

/// A left click (or two) at a screen point.
pub fn click(x: f64, y: f64, double: bool) {
    post_mouse(5, x, y, 0);
    std::thread::sleep(Duration::from_millis(40));
    for n in 1..=if double { 2 } else { 1 } {
        post_mouse(1, x, y, n);
        post_mouse(2, x, y, n);
        std::thread::sleep(Duration::from_millis(60));
    }
}

/// Scroll by lines at a screen point (the pointer moves there): dy > 0 down, dx > 0 right.
pub fn scroll(x: f64, y: f64, dx: f64, dy: f64) {
    post_mouse(5, x, y, 0);
    std::thread::sleep(Duration::from_millis(40));
    // kCGScrollEventUnitLine
    if let Some(ev) = Cf::owned(unsafe { CGEventCreateScrollWheelEvent2(std::ptr::null(), 1, 2, -dy.round() as i32, -dx.round() as i32, 0) }) {
        unsafe {
            CGEventSetLocation(ev.0, CGPoint { x, y });
            CGEventPost(0, ev.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live, by hand: `cargo test -p kite-app computer_smoke -- --ignored --nocapture`. Opens TextEdit (only when it
    /// is not running already), types "hello" in a new document and closes it without saving. Needs Accessibility
    /// for the test binary's responsible app; skipped without it.
    #[test]
    #[ignore]
    fn computer_smoke() {
        objc2::rc::autoreleasepool(|_| {
            let apps = running_apps();
            assert!(apps.iter().any(|a| a.bundle_id == "com.apple.finder"), "{apps:?}");
            let (_, id, name) = installed(None, Some("TextEdit")).expect("TextEdit is installed");
            assert_eq!((id.as_str(), name.as_str()), ("com.apple.TextEdit", "TextEdit"));
            assert_eq!(installed(Some("com.apple.TextEdit"), None).map(|i| i.1), Some(id.clone()));
            // A window picture (kept in memory only), of whichever app has a window on the screen.
            if screen_recording() {
                let shot = apps.iter().find_map(|a| window(a.pid, None)).and_then(|w| picture(w.id, None, true));
                assert!(shot.is_some_and(|p| p.starts_with(b"\x89PNG")));
                let w = apps.iter().find_map(|a| window(a.pid, None)).unwrap();
                let jpeg = picture(w.id, Some(Rect { x: 0.0, y: 0.0, w: 40.0, h: 30.0 }), false).unwrap();
                assert!(jpeg.starts_with(&[0xff, 0xd8]));
            }
            if !accessibility() {
                eprintln!("SKIPPED: no Accessibility permission for this process (screen recording: {})", screen_recording());
                return;
            }
            if apps.iter().any(|a| a.bundle_id == id) {
                eprintln!("SKIPPED: TextEdit is already open; not touching the user's documents");
                return;
            }
            assert!(std::process::Command::new("open").args(["-b", &id]).status().unwrap().success());
            let app = (0..50)
                .find_map(|_| {
                    std::thread::sleep(Duration::from_millis(200));
                    running_apps().into_iter().find(|a| a.bundle_id == id)
                })
                .expect("TextEdit started");
            let el = El::app(app.pid);
            std::thread::sleep(Duration::from_millis(800));
            // It may open with the file picker: a new document either way.
            menu_item(&el, &["File".into(), "New".into()]).unwrap().perform("AXPress").unwrap();
            std::thread::sleep(Duration::from_millis(800));
            let win = el.front_window().expect("a window");
            let (root, all) = tree(&win, 400);
            let (text, handles) = kite_mcp::computer::format_tree(&root, 100);
            eprintln!("{text}");
            let area = handles.iter().map(|h| &all[*h]).find(|e| e.role() == "AXTextArea").expect("a text area");
            let _ = area.set_true("AXFocused");
            type_text(app.pid, "hello", &|| true).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(area.value(), "hello");
            if let Some(w) = window(app.pid, win.frame()) {
                assert!(picture(w.id, None, true).is_some_and(|p| p.starts_with(b"\x89PNG")) || !screen_recording());
            }
            // Close without saving, then quit TextEdit (it was not running before).
            win.el("AXCloseButton").expect("close button").perform("AXPress").unwrap();
            std::thread::sleep(Duration::from_millis(600));
            let sheet = el.front_window().and_then(|w| w.children().into_iter().find(|c| c.role() == "AXSheet"));
            if let Some(sheet) = sheet {
                let dont = sheet.children().into_iter().find(|c| matches!(c.string("AXTitle").as_str(), "Delete" | "Don’t Save" | "Don't Save"));
                dont.expect("a Don't Save button").perform("AXPress").unwrap();
            }
            std::thread::sleep(Duration::from_millis(400));
            let _ = menu_item(&el, &["TextEdit".into(), "Quit TextEdit".into()]).and_then(|m| m.perform("AXPress"));
        });
    }
}
