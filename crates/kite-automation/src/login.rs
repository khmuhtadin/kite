//! Saved logins on a page: the login watch (`LOGIN_JS` in an isolated world, calling `LOGIN_BINDING`) and filling a
//! login with trusted typing (`Input.insertText` into the focused field), so the page gets the text as if typed.
//! Main frame only. Values never go into errors.
use crate::{parse_ref, Page};
use anyhow::{bail, Context};
use serde_json::{json, Value};

/// The isolated world the login watch runs in, and the binding it calls with `{kind, ..}` JSON.
pub const LOGIN_WORLD: &str = "kite-login";
pub const LOGIN_BINDING: &str = "kiteLogin";
const LOGIN_JS: &str = include_str!("login.js");

/// Focus (and select) the login's username or password field, in an isolated world. `this` is the document, or
/// an element whose form holds the login. Returns {origin, found, password} (password: the focused one is).
const FOCUS_FN: &str = r#"function(which){
    const visible = e => e.isConnected && e.getClientRects().length > 0 && getComputedStyle(e).visibility !== 'hidden';
    const root = this.nodeType === 9 ? this : ((this.closest && this.closest('form')) || this.ownerDocument);
    const p = Array.from(root.querySelectorAll('input[type=password]')).filter(visible)[0];
    if (!p) return {origin: location.origin, found: false};
    let u = null;
    for (const e of (p.form || document).querySelectorAll('input')) {
        if (!['text', 'email', 'tel', ''].includes(e.type) || !visible(e)) continue;
        if (e.compareDocumentPosition(p) & Node.DOCUMENT_POSITION_FOLLOWING) u = e;
    }
    const el = which === 'password' ? p : u;
    if (!el) return {origin: location.origin, found: true, none: true};
    el.focus();
    if (el.select) el.select();
    const a = document.activeElement;
    return {origin: location.origin, found: true, focused: a === el, password: !!a && a.type === 'password'};
}"#;

/// Focus (and select) one field for a new password, in an isolated world: refused unless it is a password input.
const FOCUS_NEW_FN: &str = r#"function(){
    if (this.type !== 'password') return {origin: location.origin, password: false};
    this.focus();
    if (this.select) this.select();
    return {origin: location.origin, password: true, focused: document.activeElement === this};
}"#;

/// What a card field is: its tag, its document's origin and, for a <select>, its options as [value, label].
const FIELD_FN: &str = r#"function(){
    const options = this.tagName === 'SELECT' ? Array.from(this.options).map(o => [o.value, o.label.trim()]) : [];
    return {tag: this.tagName, origin: location.origin, options};
}"#;

/// Pick option `want` of a <select>, as `select` does.
const PICK_FN: &str = r#"function(want){
    this.value = want;
    this.dispatchEvent(new Event('input', {bubbles: true}));
    this.dispatchEvent(new Event('change', {bubbles: true}));
}"#;

impl Page<'_> {
    /// The login watch in the main frame's isolated world `LOGIN_WORLD` (CDP `Runtime.bindingCalled` with payload
    /// `{kind: "form", present}` or `{kind: "submit", username, password}`). Again after each load.
    pub fn install_login_watch(&self) -> anyhow::Result<()> {
        let _on = crate::RUNTIME_ON.lock().unwrap_or_else(|e| e.into_inner());
        self.cdp.send("Runtime.enable", json!({}))?;
        let installed = (|| {
            self.cdp.send("Runtime.addBinding", json!({"name": LOGIN_BINDING, "executionContextName": LOGIN_WORLD}))?;
            let context = self.login_world()?;
            self.cdp.send("Runtime.evaluate", json!({"expression": LOGIN_JS, "contextId": context}))?;
            Ok(())
        })();
        self.cdp.send("Runtime.disable", json!({}))?;
        installed
    }

    fn login_world(&self) -> anyhow::Result<i64> {
        let tree = self.cdp.send("Page.getFrameTree", json!({}))?;
        let frame = tree["frameTree"]["frame"]["id"].as_str().context("no main frame")?;
        let world = self.cdp.send("Page.createIsolatedWorld", json!({"frameId": frame, "worldName": LOGIN_WORLD}))?;
        world["executionContextId"].as_i64().context("no isolated world")
    }

    /// Run FOCUS_FN for `which` in a fresh isolated world, on the document or `within`'s form.
    fn focus_login_field(&self, within: Option<i64>, which: &str) -> anyhow::Result<Value> {
        let context = self.login_world()?;
        let r = match within {
            Some(id) => {
                let obj = self.cdp.send("DOM.resolveNode", json!({"backendNodeId": id, "executionContextId": context}))?;
                let object_id = obj["object"]["objectId"].as_str().context("node has no object")?;
                self.cdp.send(
                    "Runtime.callFunctionOn",
                    json!({"objectId": object_id, "functionDeclaration": FOCUS_FN, "arguments": [{"value": which}], "returnByValue": true}),
                )?
            }
            None => self.cdp.send(
                "Runtime.evaluate",
                json!({"expression": format!("({FOCUS_FN}).call(document, {})", json!(which)), "contextId": context, "returnByValue": true}),
            )?,
        };
        if r.get("exceptionDetails").is_some() {
            bail!("could not reach the login form");
        }
        Ok(r["result"]["value"].clone())
    }

    /// Type a saved login into the page's login form (the one around `within`, a ref, else the first): the
    /// username field (when there is one) and the password field get focus and trusted text. Refuses when the
    /// frame's origin is not `origin` (checked before each field).
    pub fn fill_login(&self, origin: &str, within: Option<&str>, username: &str, password: &str) -> anyhow::Result<()> {
        let within = within.map(parse_ref).transpose()?;
        let same_origin = |v: &Value| v["origin"].as_str().is_some_and(|o| o.eq_ignore_ascii_case(origin));
        let user = self.focus_login_field(within, "username")?;
        if !same_origin(&user) {
            bail!("the page is no longer on {origin}");
        }
        if user["found"] != true {
            bail!("no password field on this page");
        }
        if user["none"] != true && !username.is_empty() {
            if user["focused"] != true {
                bail!("could not focus the username field");
            }
            self.cdp.send("Input.insertText", json!({"text": username}))?;
        }
        let pass = self.focus_login_field(within, "password")?;
        if !same_origin(&pass) {
            bail!("the page is no longer on {origin}");
        }
        if pass["focused"] != true || pass["password"] != true {
            bail!("could not focus the password field");
        }
        self.cdp.send("Input.insertText", json!({"text": password}))?;
        Ok(())
    }

    /// Type a new password into each field of `refs` (the password and its confirmation), replacing what is there.
    /// Refuses a field that is not a password input or a page no longer on `origin`.
    pub fn fill_new_password(&self, origin: &str, refs: &[&str], password: &str) -> anyhow::Result<()> {
        if refs.is_empty() {
            bail!("pass the refs of the password fields");
        }
        for r in refs {
            let id = parse_ref(r)?;
            let context = self.login_world()?;
            let obj = self.cdp.send("DOM.resolveNode", json!({"backendNodeId": id, "executionContextId": context}))?;
            let object_id = obj["object"]["objectId"].as_str().context("node has no object")?;
            let f = self.cdp.send("Runtime.callFunctionOn", json!({"objectId": object_id, "functionDeclaration": FOCUS_NEW_FN, "returnByValue": true}))?;
            let f = &f["result"]["value"];
            if !f["origin"].as_str().is_some_and(|o| o.eq_ignore_ascii_case(origin)) {
                bail!("the page is no longer on {origin}");
            }
            if f["password"] != true {
                bail!("{r} is not a password field");
            }
            if f["focused"] != true {
                bail!("could not focus {r}");
            }
            self.cdp.send("Input.insertText", json!({"text": password}))?;
        }
        Ok(())
    }

    /// Put a card value into field `r` of a page on `origin`, reporting nothing of it. A <select> gets the first
    /// option whose value or label is one of `values` (any case); an input is focused, selected and typed into; any
    /// other element (a payment provider's iframe around its own input) is clicked and typed into, so the text goes
    /// to the field that took focus inside it.
    pub fn fill_card_field(&self, origin: &str, r: &str, values: &[String]) -> anyhow::Result<()> {
        let id = parse_ref(r)?;
        let f = self.call_on(id, FIELD_FN, json!(null))?;
        if !f["origin"].as_str().is_some_and(|o| o.eq_ignore_ascii_case(origin)) {
            bail!("the page is no longer on {origin}");
        }
        let text = values.first().context("nothing to fill")?;
        match f["tag"].as_str().unwrap_or("") {
            "SELECT" => {
                let options = f["options"].as_array().cloned().unwrap_or_default();
                let pick = options.iter().find_map(|o| {
                    let (value, label) = (o[0].as_str().unwrap_or(""), o[1].as_str().unwrap_or(""));
                    values.iter().any(|v| v.eq_ignore_ascii_case(value) || v.eq_ignore_ascii_case(label)).then(|| value.to_string())
                });
                let pick = pick.with_context(|| format!("no matching option in {r}"))?;
                self.call_on(id, PICK_FN, json!(pick))?;
            }
            "INPUT" | "TEXTAREA" => {
                self.cdp.send("DOM.focus", json!({"backendNodeId": id}))?;
                self.call_on(id, "function(){ if (this.select) this.select(); }", json!(null))?;
                self.cdp.send("Input.insertText", json!({"text": text}))?;
            }
            _ => {
                let (x, y) = self.center(id)?;
                self.mouse("mouseMoved", x, y)?;
                self.mouse("mousePressed", x, y)?;
                self.mouse("mouseReleased", x, y)?;
                self.cdp.send("Input.insertText", json!({"text": text}))?;
            }
        }
        Ok(())
    }
}
