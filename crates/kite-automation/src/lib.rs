//! kite-automation: browser automation over CDP. See INTERFACES.md.
//!
//! Refs are `e<backendDOMNodeId>`: the ref itself carries the node id, so a ref
//! from any snapshot stays valid until its DOM node is removed, and `Page` holds no state.
use anyhow::{bail, Context};
use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::{Duration, Instant};

mod click_preview;
pub mod cursor;
mod keys;
pub mod login;
pub mod net;
pub mod readable;
pub mod screencast;
pub mod snapshot;
#[cfg(feature = "ws")]
pub mod ws;

/// Scroll the nearest scrollable box under the middle of the window (else the page) by `dy` pixels.
const SCROLL_JS: &str = "(dy => {
  let el = document.elementFromPoint(innerWidth / 2, innerHeight / 2);
  while (el && el !== document.body && el !== document.documentElement) {
    if (/auto|scroll/.test(getComputedStyle(el).overflowY) && el.scrollHeight > el.clientHeight) break;
    el = el.parentElement;
  }
  if (!el || el === document.body || el === document.documentElement) el = document.scrollingElement || document.documentElement;
  el.scrollBy({ top: dy, behavior: 'instant' });
})";

/// Called with an event's `params`.
pub type Listener = Box<dyn Fn(&Value) + Send + Sync>;
/// Held while Runtime is on to make an isolated world with a binding (the selection popup, the login watch): one
/// install's `Runtime.disable` must not land before another's world is made.
pub(crate) static RUNTIME_ON: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub trait Cdp: Send + Sync {
    fn send(&self, method: &str, params: Value) -> anyhow::Result<Value>;

    /// Call `listener` for every `event` ("Page.screencastFrame") from now on; a later one for the same event
    /// replaces it. Optional: a Cdp without events ignores it. The listener must not call `send`.
    fn subscribe(&self, _event: &str, _listener: Listener) {}
}

/// What `wait` waits for. With no condition set, it just sleeps `ms`.
#[derive(Debug, Default, Deserialize)]
pub struct Wait {
    /// Text that must appear in the page.
    pub text: Option<String>,
    /// Text that must disappear from the page.
    pub text_gone: Option<String>,
    /// Ref of an element that must disappear (removed or hidden).
    #[serde(rename = "ref")]
    pub gone: Option<String>,
    /// Wait for the document to finish loading.
    #[serde(default)]
    pub load: bool,
    /// Timeout in milliseconds (default 10000), or the sleep length when nothing else is set.
    pub ms: Option<u64>,
}

pub struct Page<'a> {
    cdp: &'a dyn Cdp,
}

/// Page facts compared before and after an action.
#[derive(Deserialize)]
struct State {
    url: String,
    title: String,
    dialogs: u64,
    text: String,
}

const STATE_JS: &str = r#"JSON.stringify({url: location.href, title: document.title,
  dialogs: document.querySelectorAll('dialog[open],[role=dialog],[role=alertdialog]').length,
  text: document.body ? document.body.innerText.slice(0, 200000) : ''})"#;

const MAX_TEXT: usize = 50_000;
// Some sites reveal a password by changing the input type to text. Keep
// masking when the autocomplete hint still identifies the private field.
const PRIVATE_FIELDS: &str = r#"input[type=password], [autocomplete~="one-time-code" i], [autocomplete~="current-password" i], [autocomplete~="new-password" i], [autocomplete~="cc-csc" i], [autocomplete~="cc-number" i]"#;

/// Keep ordinary URLs useful, but do not disclose a callback code, reset
/// token or session parameter in snapshots, action feedback or tab lists.
pub fn display_url(url: &str) -> &str {
    let Some(at) = url.find(['?', '#']) else { return url };
    let sensitive = url[at + 1..].split(['&', '#', ';', '?']).any(|part| {
        let Some((name, value)) = part.split_once('=') else { return false };
        let key = name.to_ascii_lowercase();
        !value.is_empty() && (matches!(key.as_str(), "code" | "otp" | "key" | "auth" | "sid" | "ticket" | "sig" | "pin")
            || ["token", "password", "passwd", "secret", "session", "signature", "credential", "api_key", "api-key", "apikey"].iter().any(|k| key.contains(k)))
    });
    if sensitive { &url[..at] } else { url }
}

pub fn parse_ref(r: &str) -> anyhow::Result<i64> {
    r.strip_prefix('e').and_then(|n| n.parse().ok()).with_context(|| format!("bad ref {r:?}, expected like e12"))
}

impl<'a> Page<'a> {
    pub fn new(cdp: &'a dyn Cdp) -> Page<'a> {
        Page { cdp }
    }

    /// Accessibility tree as compact text: `role "name" [ref=e12]`.
    pub fn snapshot(&self) -> anyhow::Result<String> {
        // Chrome builds the AX tree asynchronously after load: fetch until two reads agree.
        self.cdp.send("Accessibility.enable", json!({}))?;
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut tree = self.cdp.send("Accessibility.getFullAXTree", json!({}))?;
        loop {
            std::thread::sleep(Duration::from_millis(50));
            let again = self.cdp.send("Accessibility.getFullAXTree", json!({}))?;
            let len = |t: &Value| t["nodes"].as_array().map_or(0, Vec::len);
            let stable = len(&again) == len(&tree) && len(&tree) > 1;
            tree = again;
            if stable || Instant::now() > deadline {
                break;
            }
        }
        let nodes = tree["nodes"].as_array().context("no AX nodes")?;
        let url = self.js("location.href")?;
        let passwords = self.private_inputs(nodes);
        Ok(format!("url: {}\n{}", display_url(url.as_str().unwrap_or("")), snapshot::render(nodes, &passwords)))
    }

    /// A document selector cannot reach a closed shadow root. Ask Chrome
    /// about the exact AX backend IDs instead. No page JS or DOM mutation.
    fn private_inputs(&self, nodes: &[Value]) -> HashSet<i64> {
        let mut masked = HashSet::new();
        let mut checked = HashSet::new();
        for node in nodes {
            if !snapshot::field_candidate(node) {
                continue;
            }
            // An AX node without a backend ID is withheld by the renderer.
            let Some(id) = node["backendDOMNodeId"].as_i64() else { continue };
            if !checked.insert(id) {
                continue;
            }
            // Bound per-snapshot CDP work on huge forms. Unknown/stale fields
            // are withheld, not assumed safe. Never echo DOM attributes.
            if checked.len() > 64 || self.private_field(id) != Some(false) {
                masked.insert(id);
            }
        }
        masked
    }

    fn private_field(&self, id: i64) -> Option<bool> {
        let result = self.cdp.send("DOM.describeNode", json!({"backendNodeId": id, "depth": 0})).ok()?;
        let node = &result["node"];
        if node["backendNodeId"].as_i64()? != id || node["nodeType"] != 1 {
            return None;
        }
        let attrs = node["attributes"].as_array()?;
        let (pairs, rest) = attrs.as_chunks::<2>();
        if !rest.is_empty() {
            return None;
        }
        for pair in pairs {
            let (name, value) = (pair[0].as_str()?, pair[1].as_str()?);
            if name.eq_ignore_ascii_case("type") && value.eq_ignore_ascii_case("password") {
                return Some(true);
            }
            if name.eq_ignore_ascii_case("autocomplete") && value.split_ascii_whitespace().any(|token| {
                matches!(token.to_ascii_lowercase().as_str(), "one-time-code" | "current-password" | "new-password" | "cc-csc" | "cc-number")
            }) {
                return Some(true);
            }
        }
        Some(false)
    }

    /// Accessible name of a ref ("Place order"), or of the focused element when `r` is None.
    /// Used to describe actions for permission checks.
    pub fn label(&self, r: Option<&str>) -> anyhow::Result<String> {
        let Some(r) = r else {
            let v = self.js("(e => e ? (e.getAttribute('aria-label') || e.innerText || '') : '')(document.activeElement)")?;
            return Ok(snapshot::clip(v.as_str().unwrap_or("").trim(), 100));
        };
        let t = self.cdp.send("Accessibility.getPartialAXTree", json!({"backendNodeId": parse_ref(r)?, "fetchRelatives": false}))?;
        let name = t["nodes"].as_array().into_iter().flatten().find_map(|n| n["name"]["value"].as_str().filter(|s| !s.is_empty()));
        Ok(snapshot::clip(name.unwrap_or("").trim(), 100))
    }

    /// Trusted click on an exposed point of this ref, never on a covering element.
    pub fn click(&self, r: &str) -> anyhow::Result<String> {
        let id = parse_ref(r)?;
        let before = self.state()?;
        self.point_at(id, true)?;
        self.changes(&format!("clicked {r}"), &before, Some(id))
    }

    /// Focus the element and insert text at the cursor.
    pub fn type_text(&self, r: &str, text: &str) -> anyhow::Result<String> {
        let id = parse_ref(r)?;
        let before = self.state()?;
        self.cursor_at(id);
        self.cdp.send("DOM.focus", json!({"backendNodeId": id}))?;
        self.cdp.send("Input.insertText", json!({"text": text}))?;
        self.changes(&format!("typed into {r}{}", self.value_note(id)), &before, Some(id))
    }

    /// Replace the element's content with `text`.
    pub fn fill(&self, r: &str, text: &str) -> anyhow::Result<String> {
        let id = parse_ref(r)?;
        let before = self.state()?;
        self.cursor_at(id);
        self.cdp.send("DOM.focus", json!({"backendNodeId": id}))?;
        self.call_on(id, "function(){ if (this.select) this.select(); else document.execCommand('selectAll'); }", json!(null))?;
        if text.is_empty() {
            self.key("Backspace")?;
        } else {
            self.cdp.send("Input.insertText", json!({"text": text}))?;
        }
        self.changes(&format!("filled {r}{}", self.value_note(id)), &before, Some(id))
    }

    /// Pick a <select> option by value or visible label.
    pub fn select(&self, r: &str, option: &str) -> anyhow::Result<String> {
        let id = parse_ref(r)?;
        let before = self.state()?;
        self.cursor_at(id);
        let err = self.call_on(
            id,
            r#"function(want){
                const opts = Array.from(this.options || []);
                const o = opts.find(o => o.value === want) || opts.find(o => o.label.trim() === want);
                if (!o) return 'no option ' + JSON.stringify(want) + '; options: ' + opts.map(o => o.label.trim()).join(', ');
                this.value = o.value;
                this.dispatchEvent(new Event('input', {bubbles: true}));
                this.dispatchEvent(new Event('change', {bubbles: true}));
                return '';
            }"#,
            json!(option),
        )?;
        if let Some(err) = err.as_str().filter(|s| !s.is_empty()) {
            bail!("{err}");
        }
        self.changes(&format!("selected {option:?} in {r}"), &before, Some(id))
    }

    /// Press a key or combo ("Enter", "Tab", "Meta+A"), optionally focusing a ref first.
    pub fn press(&self, key: &str, r: Option<&str>) -> anyhow::Result<String> {
        let before = self.state()?;
        let id = r.map(parse_ref).transpose()?;
        if let Some(id) = id {
            self.cdp.send("DOM.focus", json!({"backendNodeId": id}))?;
        }
        self.key(key)?;
        self.changes(&format!("pressed {key}"), &before, id)
    }

    /// Put files on a file input: the ref itself, the input its label targets, or the nearest file input
    /// around it (a "Choose file" button next to a hidden input). `paths` must be absolute.
    pub fn upload(&self, r: &str, paths: &[String]) -> anyhow::Result<String> {
        let id = parse_ref(r)?;
        let before = self.state()?;
        let obj = self.cdp.send("DOM.resolveNode", json!({"backendNodeId": id}))?;
        let object_id = obj["object"]["objectId"].as_str().context("node has no object")?;
        let input = self.cdp.send(
            "Runtime.callFunctionOn",
            json!({"objectId": object_id, "functionDeclaration": r#"function(){
                const file = e => e && e.tagName === 'INPUT' && e.type === 'file';
                if (file(this)) return this;
                if (file(this.control)) return this.control;
                const label = this.closest && this.closest('label');
                if (label && file(label.control)) return label.control;
                // A few levels up, never past the form: an unrelated input elsewhere on the page is not it.
                for (let e = this, n = 0; e && e.querySelector && n < 4; e = e.parentElement, n++) {
                    const f = e.querySelector('input[type=file]');
                    if (f) return f;
                    if (e.tagName === 'FORM') break;
                }
                return null;
            }"#}),
        )?;
        let input_id = input["result"]["objectId"].as_str().with_context(|| format!("no file input at {r}"))?;
        self.cdp.send("DOM.setFileInputFiles", json!({"files": paths, "objectId": input_id}))?;
        self.changes(&format!("uploaded {} file(s) at {r}", paths.len()), &before, None)
    }

    /// Whether clicking `r` (or pressing Enter in it) submits a form: a submit button of a form, or a text
    /// field of a form for Enter. With no ref, the focused element. Used for permission checks.
    pub fn submits(&self, r: Option<&str>, enter: bool) -> bool {
        let f = r#"function(enter){
            const e = this.nodeType === 9 ? this.activeElement : this;
            if (!e) return false;
            if (enter && e.form && e.tagName === 'INPUT' && !['button','checkbox','radio','file','reset'].includes(e.type)) return true;
            const b = e.closest ? e.closest('button,input') : null;
            return !!b && !!b.form && (b.type === 'submit' || b.type === 'image');
        }"#;
        let v = match r.map(parse_ref) {
            Some(Ok(id)) => self.call_on(id, f, json!(enter)),
            Some(Err(_)) => return false,
            None => self.js(&format!("({f}).call(document, {enter})")),
        };
        v.map(|v| v == json!(true)).unwrap_or(false)
    }

    /// Scroll a ref into view, or the page by `dy` CSS pixels (positive = down).
    pub fn scroll(&self, r: Option<&str>, dy: f64) -> anyhow::Result<String> {
        match r {
            Some(r) => {
                self.cdp.send("DOM.scrollIntoViewIfNeeded", json!({"backendNodeId": parse_ref(r)?}))?;
            }
            // In script, not a wheel event: a page that is not on screen (a background tab) never answers one.
            // What scrolls is the box under the middle of the window, as a wheel there would.
            None => {
                self.js(&format!("{SCROLL_JS}({dy})"))?;
                std::thread::sleep(Duration::from_millis(150));
            }
        }
        let pos = self.js("`scrollY=${Math.round(scrollY)} of ${document.documentElement.scrollHeight - innerHeight}`")?;
        Ok(format!("scrolled; {}", pos.as_str().unwrap_or("")))
    }

    /// Move the mouse over the element.
    pub fn hover(&self, r: &str) -> anyhow::Result<String> {
        let id = parse_ref(r)?;
        let before = self.state()?;
        self.point_at(id, false)?;
        self.changes(&format!("hovering {r}"), &before, Some(id))
    }

    pub fn wait(&self, w: &Wait) -> anyhow::Result<String> {
        // Reject, don't silently shorten, waits from a mistaken client. A giant
        // timeout can otherwise overflow Instant or pin a worker indefinitely.
        anyhow::ensure!(w.ms.is_none_or(|ms| ms <= 60_000), "wait accepts at most 60000 ms");
        if w.text.is_none() && w.text_gone.is_none() && w.gone.is_none() && !w.load {
            std::thread::sleep(Duration::from_millis(w.ms.unwrap_or(1000)));
            return Ok("waited".into());
        }
        let deadline = Instant::now() + Duration::from_millis(w.ms.unwrap_or(10_000));
        let gone = w.gone.as_deref().map(parse_ref).transpose()?;
        // Test in the renderer: only a boolean crosses CDP, not the whole page
        // every 100 ms. A missing execution context is not proof text vanished.
        let condition = format!(
            r#"((want, gone, load) => {{
                if (load && document.readyState !== 'complete') return false;
                if (want === null && gone === null) return true;
                if (!document.body) return false;
                const text = document.body.innerText;
                return (want === null || text.includes(want)) && (gone === null || !text.includes(gone));
            }})({}, {}, {})"#,
            json!(w.text), json!(w.text_gone), w.load
        );
        loop {
            if self.js(&condition).ok() == Some(Value::Bool(true)) && gone.is_none_or(|id| self.gone(id)) {
                return Ok("done".into());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                bail!("timed out waiting for page conditions");
            }
            std::thread::sleep(remaining.min(Duration::from_millis(100)));
        }
    }

    /// Run JavaScript (awaits promises) and return its JSON value.
    pub fn eval(&self, expression: &str) -> anyhow::Result<Value> {
        self.js(expression)
    }

    /// Readable text of the page (title, url, innerText), capped.
    pub fn text(&self) -> anyhow::Result<String> {
        let parts = self.js(&format!("[document.title, location.href, document.body ? document.body.innerText.slice(0, {}) : '']", MAX_TEXT + 1))?;
        let mut t = format!("{}\n{}\n\n{}", parts[0].as_str().unwrap_or(""), display_url(parts[1].as_str().unwrap_or("")), parts[2].as_str().unwrap_or(""));
        if t.len() > MAX_TEXT {
            let mut cut = MAX_TEXT;
            while !t.is_char_boundary(cut) {
                cut -= 1;
            }
            t.truncate(cut);
            t.push_str("\n... (text truncated)");
        }
        Ok(t)
    }

    /// JPEG of the viewport, `width` CSS pixels wide (a timeline step's picture).
    pub fn thumbnail(&self, width: f64) -> anyhow::Result<Vec<u8>> {
        let m = self.cdp.send("Page.getLayoutMetrics", json!({}))?;
        let vp = &m["cssVisualViewport"];
        let (w, h) = (vp["clientWidth"].as_f64().context("no viewport")?, vp["clientHeight"].as_f64().context("no viewport")?);
        let clip = json!({"x": vp["pageX"], "y": vp["pageY"], "width": w, "height": h, "scale": width / w});
        let r = self.cdp.send("Page.captureScreenshot", json!({"format": "jpeg", "quality": 60, "clip": clip}))?;
        Ok(base64::engine::general_purpose::STANDARD.decode(r["data"].as_str().context("no screenshot data")?)?)
    }

    /// PNG of the viewport.
    pub fn screenshot(&self) -> anyhow::Result<Vec<u8>> {
        let r = self.cdp.send("Page.captureScreenshot", json!({"format": "png"}))?;
        Ok(base64::engine::general_purpose::STANDARD.decode(r["data"].as_str().context("no screenshot data")?)?)
    }

    /// Navigate and wait for load. Retries once if the navigation was aborted.
    pub fn navigate(&self, url: &str) -> anyhow::Result<String> {
        let before = self.state()?;
        let mut retried = false;
        loop {
            let token = self.mark()?;
            let r = self.cdp.send("Page.navigate", json!({"url": url}))?;
            if let Some(err) = r["errorText"].as_str() {
                if err.contains("ERR_ABORTED") && !retried {
                    retried = true;
                    continue;
                }
                bail!("navigate {url}: {err}");
            }
            if r["loaderId"].is_string() {
                self.wait_new_document(&token)?;
            }
            return self.changes(&format!("navigated to {url}"), &before, None);
        }
    }

    pub fn back(&self) -> anyhow::Result<String> {
        self.history(-1)
    }

    pub fn forward(&self) -> anyhow::Result<String> {
        self.history(1)
    }

    fn history(&self, step: i64) -> anyhow::Result<String> {
        let h = self.cdp.send("Page.getNavigationHistory", json!({}))?;
        let i = h["currentIndex"].as_i64().unwrap_or(0) + step;
        let entries = h["entries"].as_array().context("no history")?;
        let Some(entry) = usize::try_from(i).ok().and_then(|i| entries.get(i)) else {
            bail!("no history entry to go {}", if step < 0 { "back" } else { "forward" });
        };
        let before = self.state()?;
        let token = self.mark()?;
        self.cdp.send("Page.navigateToHistoryEntry", json!({"entryId": entry["id"]}))?;
        self.wait_new_document(&token)?;
        self.changes(if step < 0 { "went back" } else { "went forward" }, &before, None)
    }

    // ---- helpers ----

    fn js(&self, expression: &str) -> anyhow::Result<Value> {
        let r = self.cdp.send(
            "Runtime.evaluate",
            json!({"expression": expression, "awaitPromise": true, "returnByValue": true, "userGesture": true}),
        )?;
        if let Some(ex) = r.get("exceptionDetails") {
            let msg = ex["exception"]["description"].as_str().or(ex["text"].as_str()).unwrap_or("exception");
            bail!("{msg}");
        }
        Ok(r["result"]["value"].clone())
    }

    fn call_on(&self, id: i64, function: &str, arg: Value) -> anyhow::Result<Value> {
        let obj = self.cdp.send("DOM.resolveNode", json!({"backendNodeId": id}))?;
        let object_id = obj["object"]["objectId"].as_str().context("node has no object")?;
        let result = self.cdp.send(
            "Runtime.callFunctionOn",
            json!({"objectId": object_id, "functionDeclaration": function, "arguments": [{"value": arg}],
                   "returnByValue": true, "awaitPromise": true}),
        );
        let _ = self.cdp.send("Runtime.releaseObject", json!({"objectId": object_id}));
        let r = result?;
        if let Some(ex) = r.get("exceptionDetails") {
            bail!("{}", ex["exception"]["description"].as_str().unwrap_or("exception"));
        }
        Ok(r["result"]["value"].clone())
    }

    /// Resolve in an isolated world, using one object through the entire
    /// action. A detached target or a navigation invalidates the check.
    fn point_at(&self, id: i64, click: bool) -> anyhow::Result<()> {
        self.cdp.send("DOM.scrollIntoViewIfNeeded", json!({"backendNodeId": id}))?;
        let world = self.cursor_world()?;
        let obj = self.cdp.send("DOM.resolveNode", json!({"backendNodeId": id, "executionContextId": world}))?;
        let object_id = obj["object"]["objectId"].as_str().context("target is stale; refresh the snapshot")?;
        let hit = |point: Value| -> anyhow::Result<(f64, f64)> {
            let r = self.cdp.send("Runtime.callFunctionOn", json!({
                "objectId": object_id, "functionDeclaration": include_str!("hit_test.js"),
                "arguments": [{"value": point}], "returnByValue": true
            }))?;
            let value = &r["result"]["value"];
            value[0].as_f64().zip(value[1].as_f64())
                .context("target is covered, disabled or moved; refresh the snapshot")
        };
        let result = (|| {
            let (x, y) = hit(Value::Null)?;
            let _ = self.cursor_to((x, y), click);
            hit(json!([x, y]))?;
            self.mouse("mouseMoved", x, y)?;
            if click {
                // Hover can open a menu. Never retry a press (even on a lost
                // reply) or silently retarget it to the new topmost node.
                hit(json!([x, y]))?;
                self.mouse("mousePressed", x, y)?;
                self.mouse("mouseReleased", x, y)?;
            }
            Ok(())
        })();
        let _ = self.cdp.send("Runtime.releaseObject", json!({"objectId": object_id}));
        result
    }

    fn center(&self, id: i64) -> anyhow::Result<(f64, f64)> {
        self.cdp.send("DOM.scrollIntoViewIfNeeded", json!({"backendNodeId": id}))?;
        let b = self.cdp.send("DOM.getBoxModel", json!({"backendNodeId": id}))?;
        let q: Vec<f64> = b["model"]["border"].as_array().context("no box")?.iter().filter_map(Value::as_f64).collect();
        if q.len() != 8 {
            bail!("element has no box");
        }
        Ok(((q[0] + q[2] + q[4] + q[6]) / 4.0, (q[1] + q[3] + q[5] + q[7]) / 4.0))
    }

    fn mouse(&self, kind: &str, x: f64, y: f64) -> anyhow::Result<()> {
        let pressed = kind != "mouseMoved";
        self.cdp.send(
            "Input.dispatchMouseEvent",
            json!({"type": kind, "x": x, "y": y, "button": if pressed { "left" } else { "none" }, "clickCount": if pressed { 1 } else { 0 }}),
        )?;
        Ok(())
    }

    fn key(&self, combo: &str) -> anyhow::Result<()> {
        let (down, up) = keys::key_events(combo)?;
        self.cdp.send("Input.dispatchKeyEvent", down)?;
        self.cdp.send("Input.dispatchKeyEvent", up)?;
        Ok(())
    }

    fn gone(&self, id: i64) -> bool {
        match self.call_on(id, "function(){ return !this.isConnected || !this.checkVisibility({checkVisibilityCSS:true}) }", json!(null)) {
            Ok(v) => v == true,
            Err(e) => {
                // Lost transport/context is not proof of removal. Chromium
                // drops the backend id altogether for a destroyed element.
                let message = e.to_string();
                message.contains("No node with given id") || message.contains("Could not find node with given id")
            }
        }
    }

    fn value_note(&self, id: i64) -> String {
        let f = "function(privateFields){ return this.matches(privateFields) ? '••••' : 'value' in this ? this.value : this.textContent }";
        match self.call_on(id, f, json!(PRIVATE_FIELDS)) {
            Ok(Value::String(v)) => format!(", value now {:?}", snapshot::clip(&v, 100)),
            _ => String::new(),
        }
    }

    fn state(&self) -> anyhow::Result<State> {
        let s = self.retry_js(STATE_JS)?;
        Ok(serde_json::from_str(s.as_str().context("bad state")?)?)
    }

    /// Evaluate, retrying while a navigation swaps the execution context.
    fn retry_js(&self, expression: &str) -> anyhow::Result<Value> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match self.js(expression) {
                Ok(v) => return Ok(v),
                Err(e) if Instant::now() > deadline => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    /// Tag the current document so we can tell when a new one replaced it.
    fn mark(&self) -> anyhow::Result<String> {
        let token = format!("{:?}", std::time::SystemTime::now());
        self.retry_js(&format!("window.__kite_nav = {token:?}"))?;
        Ok(token)
    }

    fn wait_new_document(&self, token: &str) -> anyhow::Result<()> {
        let check = format!("window.__kite_nav !== {token:?} && document.readyState === 'complete'");
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            if self.js(&check).ok() == Some(json!(true)) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        bail!("page did not finish loading in 30s")
    }

    /// Let the page settle, then describe what changed since `before`.
    fn changes(&self, what: &str, before: &State, target: Option<i64>) -> anyhow::Result<String> {
        std::thread::sleep(Duration::from_millis(150));
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.js("document.readyState").ok() != Some(json!("complete")) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        let after = self.state()?;
        let mut out = vec![what.to_string()];
        if after.url != before.url {
            out.push(format!("url: {} -> {}", display_url(&before.url), display_url(&after.url)));
        }
        if after.title != before.title {
            out.push(format!("title: {:?}", after.title));
        }
        if after.dialogs > before.dialogs {
            out.push("a dialog opened".into());
        } else if after.dialogs < before.dialogs {
            out.push("a dialog closed".into());
        }
        if let Some(id) = target {
            if after.url == before.url && self.gone(id) {
                out.push(format!("e{id} is gone"));
            }
        }
        let old: HashSet<&str> = before.text.lines().map(str::trim).collect();
        let added: Vec<&str> = after.text.lines().map(str::trim).filter(|l| !l.is_empty() && !old.contains(l)).collect();
        if !added.is_empty() {
            let shown: Vec<String> = added.iter().take(8).map(|l| snapshot::clip(l, 120)).collect();
            let more = if added.len() > 8 { format!(" (+{} more lines)", added.len() - 8) } else { String::new() };
            out.push(format!("new text: {}{more}", shown.join(" | ")));
        }
        if out.len() == 1 {
            out.push("no visible change".into());
        }
        Ok(out.join("\n"))
    }
}

#[cfg(test)]
mod wait_tests {
    use super::*;

    struct Broken;

    impl Cdp for Broken {
        fn send(&self, method: &str, _: Value) -> anyhow::Result<Value> {
            if method == "Runtime.evaluate" {
                Ok(json!({"result":{"value":true}}))
            } else {
                bail!("tab connection lost")
            }
        }
    }

    #[test]
    fn stale_private_field_never_falls_back_to_plaintext() {
        let nodes = [json!({"nodeId":"1","backendDOMNodeId":12,"role":{"value":"textbox"},
            "name":{"value":"Field"},"value":{"value":"private-fixture"}})];
        let ids = Page::new(&Broken).private_inputs(&nodes);
        assert!(!snapshot::render(&nodes, &ids).contains("private-fixture"));
    }

    #[test]
    fn lost_connection_does_not_count_as_a_removed_element() {
        let w = Wait { gone: Some("e12".into()), ms: Some(0), ..Default::default() };
        assert!(Page::new(&Broken).wait(&w).is_err());
    }
}
