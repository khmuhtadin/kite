//! Kite's own error page. A main-frame load that fails (network, DNS,
//! certificate) is retried once a second later when the error looks
//! transient; otherwise, once Chromium's error page has loaded, its document is
//! replaced with Kite's, which has a Try again button. The address stays the
//! failed URL.
use crate::tabs::TabId;
use cef::*;
use std::{cell::RefCell, collections::HashMap, time::{Duration, Instant}};

const ABORTED: i32 = -3;
/// Errors worth one silent retry: timeouts, resets, a changed network.
const FLAKY: &[i32] = &[-7, -21, -100, -101, -103, -118, -324];

thread_local! {
    /// (tab, url) -> when it was retried; one retry per 30 s.
    static RETRIED: RefCell<HashMap<(TabId, String), Instant>> = RefCell::new(HashMap::new());
    /// Tab -> the error to show when its error page loads.
    static FAILED: RefCell<HashMap<TabId, (i32, String, String)>> = RefCell::new(HashMap::new());
}

pub fn failed(tab: TabId, frame: &Frame, code: i32, text: &str, url: &str) {
    if code == ABORTED {
        return;
    }
    if FLAKY.contains(&code) && retry_now(tab, url) {
        let (frame, url) = (frame.clone(), url.to_string());
        crate::engine::run_after(Duration::from_secs(1), move || {
            frame.load_url(Some(&CefString::from(url.as_str())));
        });
        return;
    }
    FAILED.with(|f| f.borrow_mut().insert(tab, (code, text.to_string(), url.to_string())));
}

fn retry_now(tab: TabId, url: &str) -> bool {
    RETRIED.with(|r| {
        let mut r = r.borrow_mut();
        r.retain(|_, at| at.elapsed() < Duration::from_secs(30));
        r.insert((tab, url.to_string()), Instant::now()).is_none()
    })
}

/// The tab's error page loaded: put Kite's in. True when it did.
pub fn show(tab: TabId, frame: &Frame) -> bool {
    let Some((code, text, url)) = FAILED.with(|f| f.borrow_mut().remove(&tab)) else { return false };
    let js = format!(
        "document.open();document.write({});document.close();",
        serde_json::to_string(&page(code, &text, &url)).unwrap()
    );
    frame.execute_java_script(Some(&CefString::from(js.as_str())), None, 0);
    true
}

/// What went wrong, in words.
pub fn explain(code: i32) -> &'static str {
    match code {
        -105 | -137 => "Kite can't find this site. Check the address for typos.",
        -106 => "You're offline. Check your connection.",
        -102 => "The site refused to connect.",
        -7 | -118 => "The site took too long to respond.",
        -100 | -101 | -324 => "The connection was closed before the page arrived.",
        -21 => "Your network changed while the page loaded.",
        -201..=-200 | -219..=-202 => "This site's certificate isn't valid, so Kite stopped the connection. Someone may be impersonating it.",
        -501..=-300 => "The site sent a response Kite can't read.",
        _ => "This page couldn't load.",
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn page(code: i32, text: &str, url: &str) -> String {
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><title>Can't open this page</title><style>
body{{margin:0;height:100vh;display:flex;align-items:center;justify-content:center;background:#181715;color:#ecebe8;font:15px -apple-system,system-ui,sans-serif}}
main{{max-width:520px;padding:32px}}h1{{font-size:22px;font-weight:600;margin:0 0 12px}}p{{color:#a8a6a0;line-height:1.5;margin:0 0 8px}}
code{{color:#7d7b75;font-size:12px;word-break:break-all}}button{{margin-top:20px;padding:8px 16px;border:0;border-radius:8px;background:#ecebe8;color:#181715;font:inherit;font-weight:500;cursor:pointer}}
</style></head><body><main><h1>Can't open this page</h1><p>{explain}</p><p><code>{url} · {text} ({code})</code></p>
<button onclick="location.replace({url_js})">Try again</button></main></body></html>"#,
        explain = explain(code),
        url = escape(url),
        text = escape(text),
        url_js = escape(&serde_json::to_string(url).unwrap()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_pages_escape_the_url() {
        let html = page(-105, "ERR_NAME_NOT_RESOLVED", "https://a.b/<script>\"x");
        assert!(html.contains("can't find this site"));
        assert!(!html.contains("<script>\""));
        assert!(explain(-202).contains("certificate"));
    }
}
