//! "Payload" access: HTTP straight from a page (its cookies and session apply), and a log of the
//! page's own fetch/XHR calls so an agent can find a site's API and replay it.
//!
//! The Cdp trait has no events (kite-app's CEF Cdp only returns replies), so capture hooks
//! `fetch` and `XMLHttpRequest` inside the page instead of using Network.* events.
use crate::Page;
use anyhow::Context;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

/// Response bodies returned by `request` are cut at this many bytes, before decoding or base64 encoding.
pub const MAX_BODY: usize = 100_000;

/// One HTTP request made with `a same-origin fetch` in the page.
#[derive(Debug, Default, Deserialize)]
pub struct Request {
    pub url: String,
    /// Default GET.
    pub method: Option<String>,
    pub headers: Option<serde_json::Map<String, Value>>,
    /// A string is sent as is; anything else as JSON (with Content-Type: application/json).
    pub body: Option<Value>,
    /// "text", "json" or "base64". Default: json for JSON responses, else text.
    #[serde(rename = "as")]
    pub read_as: Option<String>,
}

const REQUEST_JS: &str = r#"async (r, MAX) => {
  const url = new URL(r.url);
  if (url.origin !== location.origin || !/^https?:$/.test(url.protocol) || url.username || url.password)
    throw new Error('request needs a tab on the same origin');
  const headers = Object.assign({}, r.headers || {});
  const init = {method: r.method || 'GET', headers, credentials: 'same-origin', mode: 'same-origin',
    signal: AbortSignal.timeout(15000)};
  if (r.body !== null && r.body !== undefined) {
    if (typeof r.body === 'string') {
      init.body = r.body;
    } else {
      init.body = JSON.stringify(r.body);
      if (!Object.keys(headers).some(k => k.toLowerCase() === 'content-type')) headers['Content-Type'] = 'application/json';
    }
  }
  const res = await fetch(r.url, init);
  const out = {status: res.status, url: res.url, redirected: res.redirected, headers: {}};
  res.headers.forEach((v, k) => out.headers[k] = v.length > 300 ? v.slice(0, 300) + '...' : v);
  const type = res.headers.get('content-type') || '';
  const as = r.as || (type.includes('json') ? 'json' : 'text');
  // Bound the read, not just the returned slice. Do not buffer a large
  // download (or wait for the end of a stream) to show a short preview.
  const bytes = new Uint8Array(MAX + 1);
  let size = 0;
  if (res.body) {
    const reader = res.body.getReader();
    try {
      while (size <= MAX) {
        const {done, value} = await reader.read();
        if (done) break;
        const take = Math.min(value.length, bytes.length - size);
        bytes.set(value.subarray(0, take), size);
        size += take;
      }
    } finally {
      if (size > MAX) reader.cancel().catch(() => {});
      reader.releaseLock();
    }
  }
  out.truncated = size > MAX;
  const data = bytes.subarray(0, Math.min(size, MAX));
  if (as === 'base64') {
    let s = '';
    for (const b of data) s += String.fromCharCode(b);
    out.body = btoa(s);
    return out;
  }
  // Don't emit a partial UTF-8 character at a truncated boundary.
  const text = new TextDecoder().decode(data, {stream: out.truncated});
  if (as === 'json' && !out.truncated) {
    try { out.body = JSON.parse(text); return out; } catch (e) {}
  }
  out.body = text;
  return out;
}"#;

/// Installs the fetch/XHR hook once per document. Entries land in `window.__kite_net` when a
/// request finishes. Authorization and Cookie header values are never recorded.
const HOOK_JS: &str = r#"(() => {
  if (window.__kite_net) return;
  const log = window.__kite_net = [];
  const CAP = 2000;
  const clip = s => s == null ? null : (s = String(s), s.length > CAP ? s.slice(0, CAP) + '...' : s);
  const secret = k => /^(authorization|cookie|proxy-authorization|x-api-key|x-csrf(-token)?|x-xsrf-token|x-auth-token)$/i.test(k);
  const preview = async res => {
    if (!res.body) return '';
    const reader = res.body.getReader();
    const decoder = new TextDecoder();
    const timer = setTimeout(() => reader.cancel().catch(() => {}), 10000);
    let s = '';
    try {
      while (s.length <= CAP) {
        const {done, value} = await reader.read();
        if (done) return clip(s + decoder.decode());
        s += decoder.decode(value.subarray(0, CAP * 4 + 4), {stream: true});
      }
      return clip(s);
    } finally {
      clearTimeout(timer);
      // A clone shares a stream with the page. Don't await cancellation:
      // it can take until the page finishes reading its own branch.
      reader.cancel().catch(() => {});
    }
  };
  const add = e => { log.push(e); if (log.length > 200) log.shift(); };
  const bodyText = b => b == null ? null : typeof b === 'string' ? b
    : b instanceof URLSearchParams ? b.toString()
    : b instanceof FormData ? '[FormData: ' + [...b.keys()].join(', ') + ']'
    : '[' + (b.constructor ? b.constructor.name : 'body') + ']';
  const abs = u => { try { return new URL(String(u), location.href).href } catch (e) { return String(u) } };

  const origFetch = window.fetch;
  window.fetch = async function (input, init) {
    const isReq = input instanceof Request;
    const h = {};
    new Headers((init && init.headers) || (isReq ? input.headers : undefined)).forEach((v, k) => h[k] = secret(k) ? '[redacted]' : v);
    const e = {type: 'fetch', method: ((init && init.method) || (isReq ? input.method : 'GET')).toUpperCase(),
      url: abs(isReq ? input.url : input), request_headers: h, request_body: clip(bodyText(init && init.body))};
    try {
      const res = await origFetch.apply(this, arguments);
      e.status = res.status;
      e.content_type = res.headers.get('content-type');
      preview(res.clone()).then(t => { e.response = t; add(e) }, () => add(e));
      return res;
    } catch (err) {
      e.status = 0; e.error = String(err); add(e);
      throw err;
    }
  };

  const X = XMLHttpRequest.prototype, open = X.open, send = X.send, setHeader = X.setRequestHeader;
  X.open = function (method, url) {
    this.__kite = {type: 'xhr', method: String(method).toUpperCase(), url: abs(url), request_headers: {}};
    return open.apply(this, arguments);
  };
  X.setRequestHeader = function (k, v) {
    if (this.__kite) this.__kite.request_headers[k] = secret(k) ? '[redacted]' : v;
    return setHeader.apply(this, arguments);
  };
  X.send = function (b) {
    const e = this.__kite;
    if (e) {
      e.request_body = clip(bodyText(b));
      this.addEventListener('loadend', () => {
        e.status = this.status;
        e.content_type = this.getResponseHeader('content-type');
        const t = this.responseType;
        e.response = clip(t === '' || t === 'text' ? this.responseText : t === 'json' ? JSON.stringify(this.response) : '[' + t + ']');
        add(e);
      });
    }
    return send.apply(this, arguments);
  };
})()"#;

impl Page<'_> {
    /// Make an HTTP request from inside the page. Returns {status, url, redirected, headers, body, truncated}.
    pub fn request(&self, r: &Request) -> anyhow::Result<Value> {
        let arg = json!({"url": r.url, "method": r.method.as_deref().unwrap_or("GET").to_uppercase(),
                         "headers": r.headers, "body": r.body, "as": r.read_as});
        // A page's patched fetch (including our optional capture hook)
        // must not see caller credentials or copy a large response again.
        let world = self.cursor_world()?;
        let r = self.cdp.send("Runtime.evaluate", json!({
            "expression": format!("({REQUEST_JS})({arg}, {MAX_BODY})"),
            "contextId": world, "returnByValue": true, "awaitPromise": true
        }))?;
        anyhow::ensure!(r.get("exceptionDetails").is_none(), "same-origin request failed or timed out; check the tab and site before retrying");
        Ok(r["result"]["value"].clone())
    }

    /// Start capturing the page's fetch/XHR calls (if not already), optionally reload the page so its
    /// load-time calls are caught too, wait `seconds`, then return and clear what was captured.
    pub fn network(&self, seconds: f64, reload: bool) -> anyhow::Result<Vec<Value>> {
        self.js(HOOK_JS)?;
        if reload {
            self.cdp.send("Page.enable", json!({}))?;
            let script = self.cdp.send("Page.addScriptToEvaluateOnNewDocument", json!({"source": HOOK_JS}))?;
            let token = self.mark()?;
            let reloaded = self.cdp.send("Page.reload", json!({})).and_then(|_| self.wait_new_document(&token));
            self.cdp.send("Page.removeScriptToEvaluateOnNewDocument", json!({"identifier": script["identifier"]}))?;
            reloaded?;
        }
        std::thread::sleep(Duration::from_secs_f64(seconds.clamp(0.0, 60.0)));
        let v = self.js("JSON.stringify(window.__kite_net ? window.__kite_net.splice(0) : [])")?;
        Ok(serde_json::from_str(v.as_str().context("no capture")?)?)
    }
}
