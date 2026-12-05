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

/// Response bodies returned by `request` are cut at this many bytes (base64) or characters.
pub const MAX_BODY: usize = 100_000;

/// One HTTP request made with `fetch(..., {credentials: "include"})` in the page.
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
  const headers = Object.assign({}, r.headers || {});
  const init = {method: r.method || 'GET', headers, credentials: 'include'};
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
  const bytes = new Uint8Array(await res.arrayBuffer());
  out.truncated = false;
  if (as === 'base64') {
    let s = '';
    for (const b of bytes.subarray(0, MAX)) s += String.fromCharCode(b);
    out.body = btoa(s);
    out.truncated = bytes.length > MAX;
    return out;
  }
  const text = new TextDecoder().decode(bytes);
  if (as === 'json' && text.length <= MAX) {
    try { out.body = JSON.parse(text); return out; } catch (e) {}
  }
  out.body = text.slice(0, MAX);
  out.truncated = text.length > MAX;
  return out;
}"#;

/// Installs the fetch/XHR hook once per document. Entries land in `window.__kite_net` when a
/// request finishes. Authorization and Cookie header values are never recorded.
const HOOK_JS: &str = r#"(() => {
  if (window.__kite_net) return;
  const log = window.__kite_net = [];
  const CAP = 2000;
  const clip = s => s == null ? null : (s = String(s), s.length > CAP ? s.slice(0, CAP) + '...' : s);
  const secret = k => /^(authorization|cookie|proxy-authorization)$/i.test(k);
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
      res.clone().text().then(t => { e.response = clip(t); add(e) }, () => add(e));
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
        self.js(&format!("({REQUEST_JS})({arg}, {MAX_BODY})"))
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
