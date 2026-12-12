//! "Payload" tools: `request` (HTTP from a tab, with the user's session), `network` (log a tab's
//! fetch/XHR calls) and `web_read` (a public URL fetched without cookies).
use crate::{Server, TabId};
use anyhow::{bail, Context};
use kite_automation::net::Request;
use kite_automation::Page;
use serde_json::{json, Value};
use std::time::Duration;

pub const NAMES: &[&str] = &["request", "network", "web_read"];

const MAX_READ: usize = 50_000;

pub fn list() -> Vec<Value> {
    let tab = json!({"type": "integer", "description": "Tab to run in. Default: a tab already on the url's site, else a new background tab on it."});
    vec![
        json!({
            "name": "request",
            "description": "Call a site's HTTP endpoint directly with the user's signed-in session: runs a same-origin fetch() inside a tab in this chat's profile, so cookies and the session apply. Use it for APIs you found with `network` (JSON lists, search, pagination, exports) instead of clicking through many pages. GET/HEAD are allowed; other methods ask the user. Returns status, final url, headers and body (cut at 100 KB, `truncated` says so; 15 second timeout).",
            "inputSchema": {"type": "object", "properties": {
                "url": {"type": "string", "description": "Absolute URL of the endpoint."},
                "method": {"type": "string", "description": "GET (default), POST, PUT, PATCH, DELETE, HEAD."},
                "headers": {"type": "object", "description": "Extra non-secret request headers.", "additionalProperties": {"type": "string"}},
                "body": {"description": "A string is sent as is; an object or array is sent as JSON."},
                "as": {"type": "string", "enum": ["text", "json", "base64"], "description": "How to return the body. Default: json for JSON responses, else text."},
                "tab": tab,
            }, "required": ["url"], "additionalProperties": false},
            "annotations": {"readOnlyHint": false},
        }),
        json!({
            "name": "network",
            "description": "Log the tab's fetch/XHR calls (method, url, status, request headers and body, response preview) to discover the site's API, then replay it with `request`. The first call starts capturing; do your action (click, scroll, search), then call `network` again to get what the page sent. `reload: true` reloads the page to catch its load-time calls. Auth, cookie and common token headers are redacted. Do not capture private verification or checkout flows. Returns and clears the log.",
            "inputSchema": {"type": "object", "properties": {
                "seconds": {"type": "number", "description": "Seconds to keep listening before returning. Default 2, max 60."},
                "reload": {"type": "boolean", "description": "Reload the page first and capture its load-time calls."},
                "tab": {"type": "integer", "description": "Tab id from `tabs`. Default: the tab you last opened or used."},
            }, "additionalProperties": false},
            "annotations": {"readOnlyHint": true},
        }),
        json!({
            "name": "web_read",
            "description": "Fetch a public URL without the user's cookies or a tab: returns title, readable text and JSON-LD data (cut at 50 KB). Faster than `open` for public pages, docs and articles. Use `open` for pages that need sign-in or JavaScript.",
            "inputSchema": {"type": "object", "properties": {
                "url": {"type": "string", "description": "Absolute http(s) URL."},
            }, "required": ["url"], "additionalProperties": false},
            "annotations": {"readOnlyHint": true},
        }),
    ]
}

fn text(t: impl Into<String>) -> Value {
    json!([{"type": "text", "text": t.into()}])
}

/// `https://a.com/x?y` -> `https://a.com`.
pub(crate) fn origin(url: &str) -> String {
    let Ok(uri) = url.parse::<ureq::http::Uri>() else { return String::new() };
    let Some(scheme @ ("http" | "https")) = uri.scheme_str() else { return String::new() };
    let Some(authority) = uri.authority() else { return String::new() };
    if authority.as_str().contains(['@', '%', '\\']) || authority.host().is_empty() {
        return String::new();
    }
    let host = authority.host().to_ascii_lowercase();
    match (scheme, authority.port_u16()) {
        ("http", Some(80)) | ("https", Some(443)) | (_, None) => format!("{scheme}://{host}"),
        (_, Some(port)) => format!("{scheme}://{host}:{port}"),
    }
}

impl Server {
    pub(crate) fn call_net(&self, name: &str, mut args: Value, chat: Option<&str>) -> anyhow::Result<Value> {
        match name {
            "web_read" => {
                self.check(name, args.clone(), chat)?;
                Ok(text(web_read(args["url"].as_str().context("missing string argument `url`")?)?))
            }
            "network" => {
                let target = self.tab(&args, chat)?;
                let tab = target.id;
                let _lease = self.lease(tab)?;
                // Always the tab's: rules (and the saved-password guard) match the page that is listened to.
                args["url"] = json!(target.url);
                self.check(name, args.clone(), chat)?;
                self.recheck(&target, chat)?;
                self.set_current(chat, tab);
                let cdp = self.browser.cdp(tab)?;
                // Mark under the same tab lease used by verify_in_tab, before
                // any install attempt. CDP may fail after installing a hook.
                self.recorded.lock().unwrap().insert(tab);
                let log = Page::new(cdp.as_ref())
                    .network(args["seconds"].as_f64().unwrap_or(2.0), args["reload"] == true)
                    .map_err(|e| anyhow::anyhow!("{}", self.browser.scrub(tab, format!("{e:#}"))))?;
                let out = format!("{} calls captured in tab {tab} (still capturing on this page)\n{}", log.len(), serde_json::to_string_pretty(&log)?);
                Ok(text(self.browser.scrub(tab, out)))
            }
            "request" => {
                let tab_arg = args.get("tab").map(|v| v.as_u64().context("tab must be a nonnegative integer")).transpose()?;
                let profile = self.browser.chat_profile(chat);
                args.as_object_mut().unwrap().remove("tab");
                let mut r: Request = serde_json::from_value(args.clone())?;
                let method = r.method.as_deref().unwrap_or("GET").to_uppercase();
                args["method"] = json!(method);
                r.method = Some(method);
                self.check(name, args, chat)?;
                anyhow::ensure!(profile == self.browser.chat_profile(chat), "profile changed during approval; check the account");
                let tab = self.request_tab(tab_arg, &r.url, chat)?;
                let _lease = self.lease(tab)?;
                let cdp = self.browser.cdp(tab)?;
                let out = Page::new(cdp.as_ref())
                    .request(&r)
                    .map_err(|e| anyhow::anyhow!("{}", self.browser.scrub(tab, format!("{e:#}"))))?;
                Ok(text(self.browser.scrub(tab, format!("tab {tab}\n{}", serde_json::to_string_pretty(&out)?))))
            }
            _ => bail!("unknown tool {name}"),
        }
    }

    /// The given tab, else the current or any tab on the url's site in the chat's profile, else a new one
    /// on that site in that profile.
    fn request_tab(&self, tab: Option<TabId>, url: &str, chat: Option<&str>) -> anyhow::Result<TabId> {
        let site = origin(url);
        anyhow::ensure!(!site.is_empty(), "request needs an absolute http(s) URL without embedded credentials");
        if let Some(id) = tab {
            let t = self.tab(&json!({"tab": id}), chat)?;
            anyhow::ensure!(origin(&t.url) == site, "request needs a tab on the same origin");
            return Ok(t.id);
        }
        let tabs = self.browser.tabs();
        let current = self.current_tab(chat);
        let profile = self.browser.chat_profile(chat);
        let on_site = |t: &&crate::TabInfo| origin(&t.url) == site && t.profile == profile;
        if let Some(t) = tabs.iter().filter(on_site).find(|t| Some(t.id) == current).or(tabs.iter().find(on_site)) {
            return Ok(t.id);
        }
        let t = self.browser.open("about:blank", &profile)?;
        if let Err(e) = self.browser.cdp(t).and_then(|cdp| Page::new(cdp.as_ref()).navigate(&format!("{site}/"))) {
            let _ = self.browser.close(t);
            return Err(e);
        }
        crate::agents::opened(chat, t);
        Ok(t)
    }
}

/// What an automation's page_change trigger watches. Without `selector` and `login`: `web_read`'s text (no
/// cookies, no tab). Else the page is fetched from a tab on its site (opened for this and closed after), with the
/// user's session when `login`, and the text of `selector` (default: the body) is taken from it.
pub fn watch_text(browser: &dyn crate::Browser, url: &str, selector: Option<&str>, login: bool) -> anyhow::Result<String> {
    if selector.is_none() && !login {
        return web_read(url);
    }
    let site = origin(url);
    if !site.starts_with("http") {
        bail!("needs an absolute http(s) url, got {url:?}");
    }
    let found = browser.tabs().into_iter().find(|t| t.profile == "default" && origin(&t.url) == site).map(|t| t.id);
    let tab = match found {
        Some(t) => t,
        None => {
            let t = browser.open("about:blank", "default")?; // triggers watch in the default profile
            if let Err(e) = browser.cdp(t).and_then(|cdp| Page::new(cdp.as_ref()).navigate(&format!("{site}/"))) {
                let _ = browser.close(t);
                return Err(e);
            }
            t
        }
    };
    let js = format!(
        r#"(async () => {{
            const r = await fetch({url}, {{credentials: {cred}}});
            const doc = new DOMParser().parseFromString(await r.text(), 'text/html');
            doc.querySelectorAll('script,style,noscript,template').forEach(e => e.remove());
            const el = {sel} ? doc.querySelector({sel}) : doc.body;
            if (!el) throw new Error('nothing matches ' + {sel});
            return el.textContent.replace(/\s+/g, ' ').trim();
        }})()"#,
        url = json!(url),
        cred = json!(if login { "include" } else { "omit" }),
        sel = json!(selector),
    );
    let out = browser.cdp(tab).and_then(|cdp| Page::new(cdp.as_ref()).eval(&js));
    if found.is_none() {
        let _ = browser.close(tab);
    }
    Ok(out?.as_str().unwrap_or("").to_string())
}

/// GET a public page without cookies and make it readable.
fn web_read(url: &str) -> anyhow::Result<String> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        bail!("web_read needs an http(s) url");
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into();
    let mut res = agent.get(url).header("User-Agent", "Mozilla/5.0 (Macintosh) Kite/0.1").call()?;
    let status = res.status().as_u16();
    let final_url = ureq::ResponseExt::get_uri(&res).to_string();
    let ctype = res.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let bytes = res.body_mut().with_config().limit(10_000_000).read_to_vec()?;
    let body = String::from_utf8_lossy(&bytes);
    let mut out = format!("status: {status}\nurl: {final_url}\ncontent-type: {ctype}\n");
    if ctype.contains("html") {
        out.push_str(&format!("title: {}\n", title(&body)));
        let ld = json_ld(&body);
        if !ld.is_empty() {
            out.push_str(&format!("json-ld: {}\n", serde_json::to_string(&ld)?));
        }
        out.push('\n');
        out.push_str(&html_text(&body));
    } else {
        out.push('\n');
        out.push_str(&body);
    }
    if out.len() > MAX_READ {
        let mut cut = MAX_READ;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
        out.push_str("\n... (truncated)");
    }
    Ok(out)
}

fn title(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let Some(start) = lower.find("<title").and_then(|i| lower[i..].find('>').map(|j| i + j + 1)) else { return String::new() };
    let end = lower[start..].find("</title").map_or(html.len(), |j| start + j);
    decode(html[start..end].trim())
}

/// Every `<script type="application/ld+json">` that parses.
fn json_ld(html: &str) -> Vec<Value> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(p) = lower[i..].find("application/ld+json") {
        let Some(start) = lower[i + p..].find('>').map(|j| i + p + j + 1) else { break };
        let end = lower[start..].find("</script").map_or(html.len(), |j| start + j);
        if let Ok(v) = serde_json::from_str(html[start..end].trim()) {
            out.push(v);
        }
        i = end;
    }
    out
}

const BLOCK: &[&str] = &[
    "p", "div", "br", "li", "ul", "ol", "tr", "td", "th", "table", "h1", "h2", "h3", "h4", "h5", "h6", "section",
    "article", "header", "footer", "nav", "main", "aside", "blockquote", "pre", "hr", "dt", "dd", "figure", "form",
];

/// Visible text of an HTML document: tags dropped, script/style skipped, one block per line.
pub fn html_text(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::new();
    let mut i = 0;
    while let Some(off) = html[i..].find('<') {
        out.push_str(&html[i..i + off]);
        let start = i + off;
        if lower[start..].starts_with("<!--") {
            i = lower[start..].find("-->").map_or(html.len(), |j| start + j + 3);
            continue;
        }
        let Some(end) = html[start..].find('>').map(|j| start + j + 1) else {
            i = html.len();
            break;
        };
        let tag = &lower[start + 1..end - 1];
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        i = end;
        if !tag.starts_with('/') && matches!(name.as_str(), "script" | "style" | "noscript" | "svg" | "template" | "head") {
            i = lower[end..].find(&format!("</{name}")).map_or(html.len(), |j| end + j);
        } else if BLOCK.contains(&name.as_str()) {
            out.push('\n');
        } else {
            out.push(' ');
        }
    }
    out.push_str(&html[i..]);
    decode(&out)
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn decode(s: &str) -> String {
    s.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_to_text() {
        let html = r#"<html><head><title>T &amp; Co</title><style>p{}</style></head><body>
            <!-- a > b --><h1>Hello</h1><p>One <b>bold</b> word</p><script>var x = "<p>no</p>";</script>
            <script type="application/ld+json">{"@type": "Product", "name": "Kite"}</script><ul><li>A</li><li>B</li></ul></body></html>"#;
        assert_eq!(title(html), "T & Co");
        assert_eq!(html_text(html), "Hello\nOne bold word\nA\nB");
        assert_eq!(json_ld(html), vec![json!({"@type": "Product", "name": "Kite"})]);
    }

    #[test]
    fn origins() {
        assert_eq!(origin("https://Shop.example.com/a?b"), "https://shop.example.com");
        assert_eq!(origin("http://127.0.0.1:8080"), "http://127.0.0.1:8080");
    }
}
