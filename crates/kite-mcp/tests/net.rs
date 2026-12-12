//! `request`, `network` and `web_read` against a local tiny_http site and chrome-headless-shell.
mod common;
use common::{ChromeBrowser, Notes, Recorder};
use kite_mcp::{Browser, Server};
use serde_json::{json, Value};
use std::sync::Arc;

const PAGE: &str = r#"<!doctype html><title>Shop</title>
<script>fetch('/api/me')</script>
<button onclick="fetch('/api/echo', {method: 'POST', body: JSON.stringify({hello: 'world'}),
  headers: {'Content-Type': 'application/json', 'Authorization': 'Bearer secret', 'X-CSRF': 'tok'}})">Save</button>"#;

const ARTICLE: &str = r#"<html><head><title>Kite &amp; Wind</title>
<script type="application/ld+json">{"@type": "Article", "headline": "Kites"}</script></head>
<body><h1>Kites</h1><p>Cookie: COOKIE</p></body></html>"#;

/// The fixture site: `/` on 127.0.0.1 sets a session cookie, `/api/*` echo the method, body and cookie.
fn site() -> u16 {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let port = server.server_addr().to_ip().unwrap().port();
    std::thread::spawn(move || {
        for mut req in server.incoming_requests() {
            let cookie = req.headers().iter().find(|h| h.field.equiv("Cookie")).map(|h| h.value.to_string()).unwrap_or("none".into());
            let host = req.headers().iter().find(|h| h.field.equiv("Host")).map(|h| h.value.to_string()).unwrap_or_default();
            let mut body = String::new();
            req.as_reader().read_to_string(&mut body).unwrap();
            let header = |k: &str, v: &str| tiny_http::Header::from_bytes(k, v).unwrap();
            let res = match req.url() {
                "/" if host.starts_with("127.0.0.1") => tiny_http::Response::from_string(PAGE)
                    .with_header(header("Content-Type", "text/html"))
                    .with_header(header("Set-Cookie", "sid=abc123; Path=/")),
                "/" => tiny_http::Response::from_string(PAGE).with_header(header("Content-Type", "text/html")),
                "/large" => tiny_http::Response::from_string(format!("{}🌿tail", "a".repeat(99_999))),
                "/exact" => tiny_http::Response::from_string("a".repeat(100_000)),
                "/article" => tiny_http::Response::from_string(ARTICLE.replace("COOKIE", &cookie)).with_header(header("Content-Type", "text/html")),
                _ => {
                    let echo = json!({"method": req.method().as_str(), "path": req.url(), "cookie": cookie,
                                      "body": serde_json::from_str::<Value>(&body).unwrap_or(json!(body))});
                    tiny_http::Response::from_string(echo.to_string()).with_header(header("Content-Type", "application/json"))
                }
            };
            let _ = req.respond(res);
        }
    });
    port
}

fn call(s: &Server, name: &str, args: Value) -> String {
    let r = s.handle(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": args}}), None).unwrap();
    let text = r["result"]["content"][0]["text"].as_str().unwrap().to_string();
    assert!(r["result"]["isError"] != true, "{name}: {text}");
    text
}

/// The JSON after the first line ("tab 3" / "N calls captured ...").
fn body(out: &str) -> Value {
    serde_json::from_str(out.split_once('\n').unwrap().1).unwrap()
}

#[test]
fn request_network_web_read() {
    let Some(browser) = ChromeBrowser::launch() else { return };
    let browser = Arc::new(browser);
    let approver = Arc::new(Recorder::default());
    let s = Server::new(browser.clone(), approver.clone(), Arc::new(Notes::default()), Arc::new(NoControl));
    let base = format!("http://127.0.0.1:{}", site());

    call(&s, "open", json!({"url": format!("{base}/")}));
    let tabs = browser.tabs().len();

    // The cookie the site set is sent, from the tab already on the site.
    let out = body(&call(&s, "request", json!({"url": format!("{base}/api/me")})));
    assert_eq!(out["status"], 200);
    assert_eq!(out["body"]["cookie"], "sid=abc123", "{out}");
    assert_eq!(out["truncated"], false);
    assert_eq!(browser.tabs().len(), tabs, "reused the open tab");

    // POST JSON round-trip; the permission check sees url and method.
    let out = body(&call(&s, "request", json!({"url": format!("{base}/api/echo"), "method": "post", "body": {"a": [1, 2]}})));
    assert_eq!(out["body"]["method"], "POST");
    assert_eq!(out["body"]["body"], json!({"a": [1, 2]}));
    let seen = approver.seen.lock().unwrap().last().unwrap().clone();
    assert_eq!((seen.tool.as_str(), seen.args["method"].as_str()), ("request", Some("POST")));
    assert_eq!(kite_perm::classify(&seen), kite_perm::Category::Request);

    // `as: text` gives the raw body.
    let out = body(&call(&s, "request", json!({"url": format!("{base}/api/raw"), "as": "text"})));
    assert!(out["body"].as_str().unwrap().contains("\"path\":\"/api/raw\""), "{out}");

    // Network: start, let the page fetch, collect.
    let first = call(&s, "network", json!({"seconds": 0}));
    assert!(first.starts_with("0 calls"), "{first}");
    // Reading an empty log does not remove the recorder. Private verification
    // must be refused before either the permission check or the panel.
    let verify = json!({"jsonrpc":"2.0","id":2,"method":"tools/call",
        "params":{"name":"verify_in_tab","arguments":{"tab":browser.tabs()[0].id}}});
    let blocked = s.handle(&verify, Some("2")).unwrap();
    assert_eq!(blocked["result"]["isError"], true);
    assert!(blocked["result"]["content"][0]["text"].as_str().unwrap().contains("fresh tab"), "{blocked}");
    assert!(!approver.seen.lock().unwrap().iter().any(|a| a.tool == "verify_in_tab"));
    call(&s, "eval", json!({"expression": "document.querySelector('button').click()"}));
    let log = body(&call(&s, "network", json!({"seconds": 1})));
    let e = log.as_array().unwrap().iter().find(|e| e["url"] == format!("{base}/api/echo")).unwrap_or_else(|| panic!("{log}"));
    assert_eq!(e["method"], "POST");
    assert_eq!(e["status"], 200);
    assert_eq!(e["type"], "fetch");
    assert_eq!(e["request_body"], r#"{"hello":"world"}"#);
    assert_eq!(e["request_headers"]["authorization"], "[redacted]");
    assert_eq!(e["request_headers"]["x-csrf"], "[redacted]");
    assert!(e["response"].as_str().unwrap().contains("\"hello\":\"world\""), "{e}");

    // Reload catches the page's load-time fetch.
    let log = body(&call(&s, "network", json!({"reload": true, "seconds": 1})));
    assert!(log.as_array().unwrap().iter().any(|e| e["url"] == format!("{base}/api/me") && e["method"] == "GET"), "{log}");

    // Another site with no tab open: a new tab on it, without this site's cookie.
    let other = base.replace("127.0.0.1", "localhost");
    let out = body(&call(&s, "request", json!({"url": format!("{other}/api/me")})));
    assert_eq!(out["body"]["cookie"], "none", "{out}");
    assert_eq!(browser.tabs().len(), tabs + 1);

    // web_read: no cookies, readable text, title, JSON-LD.
    let out = call(&s, "web_read", json!({"url": format!("{base}/article")}));
    assert!(out.contains("title: Kite & Wind"), "{out}");
    assert!(out.contains(r#"json-ld: [{"@type":"Article","headline":"Kites"}]"#), "{out}");
    assert!(out.contains("Kites\nCookie: none"), "{out}");
}

struct NoControl;
impl kite_mcp::KiteControl for NoControl {
    fn run(&self, tool: &str, _args: &serde_json::Value) -> anyhow::Result<String> {
        anyhow::bail!("no kite control in this test: {tool}")
    }
}

#[test]
fn direct_reads_are_bounded_and_stay_on_the_explicit_origin() {
    let Some(browser) = ChromeBrowser::launch() else { return };
    let browser = Arc::new(browser);
    let server = Server::new(browser.clone(), Arc::new(Recorder::default()), Arc::new(Notes::default()), Arc::new(NoControl));
    let base = format!("http://127.0.0.1:{}", site());
    call(&server, "open", json!({"url": format!("{base}/")}));
    let tab = browser.tabs()[0].id;
    // A replacement fetch in the page cannot intercept the authorized read.
    call(&server, "eval", json!({"expression": "window.fetch = () => { throw Error('wrong world') }; true"}));
    let read = |path: &str, mode: &str| body(&call(&server, "request", json!({"url": format!("{base}/{path}"), "tab": tab, "as": mode})));
    let exact = read("exact", "text");
    assert_eq!(exact["body"].as_str().unwrap().len(), 100_000);
    assert_eq!(exact["truncated"], false);
    let large = read("large", "text");
    assert_eq!(large["truncated"], true);
    assert_eq!(large["body"].as_str().unwrap(), "a".repeat(99_999));
    let binary = read("large", "base64");
    assert_eq!(binary["truncated"], true);
    assert_eq!(binary["body"].as_str().unwrap().len(), 133_336);
    let other = base.replace("127.0.0.1", "localhost");
    let args = json!({"url": format!("{other}/api/me"), "tab": tab});
    let r = server.handle(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"request","arguments":args}}), None).unwrap();
    assert_eq!(r["result"]["isError"], true);
    assert_eq!(browser.tabs().len(), 1);
}
