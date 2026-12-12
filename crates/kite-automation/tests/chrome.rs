//! Integration tests against chrome-headless-shell and local HTML fixtures.
//! Skipped (with a message) when the binary is missing; see `Chrome::binary`.
use kite_automation::ws::{Chrome, WsCdp};
use kite_automation::{Cdp, Page, Wait};

fn fixture(name: &str) -> String {
    format!("file://{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// Launch Chrome and open `page` in a new tab. None = skip.
fn setup(page: &str) -> Option<(Chrome, WsCdp)> {
    let Some(bin) = Chrome::binary() else {
        eprintln!("SKIP: chrome-headless-shell not found (set KITE_CHROME)");
        return None;
    };
    let chrome = Chrome::launch(&bin).unwrap();
    let (_, ws) = chrome.new_tab(&fixture(page)).unwrap();
    let cdp = WsCdp::connect(&ws).unwrap();
    // The load wait alone can pass on the tab's first about:blank: wait for the fixture's URL too.
    let page = Page::new(&cdp);
    for _ in 0..100 {
        if page.eval("location.protocol").unwrap() == "file:" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    page.wait(&Wait { load: true, ..Default::default() }).unwrap();
    Some((chrome, cdp))
}

/// Find the ref of the first snapshot line with this role and name.
fn find(snap: &str, role: &str, name: &str) -> String {
    let line = snap
        .lines()
        .find(|l| l.trim_start().starts_with(&format!("{role} \"{name}")))
        .unwrap_or_else(|| panic!("no {role} {name:?} in snapshot:\n{snap}"));
    let start = line.find("[ref=").unwrap() + 5;
    line[start..line[start..].find(']').unwrap() + start].to_string()
}

#[test]
fn form_fill_select_submit() {
    let Some((_chrome, cdp)) = setup("form.html") else { return };
    let page = Page::new(&cdp);
    let snap = page.snapshot().unwrap();
    println!("{snap}");
    assert!(snap.contains("heading \"Sign up\" [level=1]"));
    assert!(snap.contains("value=\"old@example.com\""));

    let email = find(&snap, "textbox", "Email");
    let out = page.fill(&email, "new@example.com").unwrap();
    assert!(out.contains("value now \"new@example.com\""), "{out}");

    let notes = find(&snap, "textbox", "Notes");
    page.type_text(&notes, "hello ").unwrap();
    let out = page.type_text(&notes, "world").unwrap();
    assert!(out.contains("value now \"hello world\""), "{out}");

    page.click(&find(&snap, "checkbox", "Agree to terms")).unwrap();
    page.select(&find(&snap, "combobox", "Country"), "Japan").unwrap();
    assert!(page.select(&find(&snap, "combobox", "Country"), "Mars").is_err());

    let out = page.click(&find(&snap, "button", "Create account")).unwrap();
    println!("{out}");
    assert!(out.contains("new text: Submitted: new@example.com / hello world / agree=true / jp"), "{out}");
    assert_eq!(page.label(Some(&find(&snap, "button", "Create account"))).unwrap(), "Create account");

    // The snapshot after actions reflects the new state, refs unchanged.
    let snap2 = page.snapshot().unwrap();
    assert!(snap2.contains("[checked]"), "{snap2}");
    assert_eq!(find(&snap2, "textbox", "Email"), email);
}

#[test]
fn press_gone_dialog_scroll() {
    let Some((_chrome, cdp)) = setup("form.html") else { return };
    let page = Page::new(&cdp);
    let snap = page.snapshot().unwrap();

    let search = find(&snap, "textbox", "Search");
    page.fill(&search, "kite").unwrap();
    let out = page.press("Enter", Some(&search)).unwrap();
    assert!(out.contains("searched kite"), "{out}");
    page.press("Meta+A", Some(&search)).unwrap();
    page.press("Backspace", None).unwrap();
    assert_eq!(page.eval("document.getElementById('search').value").unwrap(), "");

    let out = page.click(&find(&snap, "button", "Dismiss banner")).unwrap();
    assert!(out.contains("is gone"), "{out}");

    let out = page.click(&find(&snap, "button", "Open dialog")).unwrap();
    assert!(out.contains("a dialog opened"), "{out}");
    let snap = page.snapshot().unwrap();
    let out = page.click(&find(&snap, "button", "Close")).unwrap();
    assert!(out.contains("a dialog closed"), "{out}");

    let out = page.scroll(None, 1000.0).unwrap();
    assert!(!out.contains("scrollY=0 "), "{out}");
    page.hover(&search).unwrap();

    let png = page.screenshot().unwrap();
    assert_eq!(&png[..4], b"\x89PNG");
    assert!(page.text().unwrap().contains("Bottom of page"));
    assert_eq!(page.eval("new Promise(r => setTimeout(() => r(1 + 1), 10))").unwrap(), 2);
    assert!(page.eval("throw new Error('boom')").unwrap_err().to_string().contains("boom"));
}

#[test]
fn shadow_dom_button_trusted_click() {
    let Some((_chrome, cdp)) = setup("shadow.html") else { return };
    let page = Page::new(&cdp);
    let snap = page.snapshot().unwrap();
    let out = page.click(&find(&snap, "button", "Shadow buy")).unwrap();
    assert!(out.contains("shadow clicked, trusted=true"), "{out}");
}

#[test]
fn navigation_back_forward_wait() {
    let Some((_chrome, cdp)) = setup("nav.html") else { return };
    let page = Page::new(&cdp);
    let snap = page.snapshot().unwrap();
    let out = page.click(&find(&snap, "link", "Go to form")).unwrap();
    assert!(out.contains("form.html") && out.contains("title: \"Form page\""), "{out}");

    let out = page.back().unwrap();
    assert!(out.contains("title: \"Nav page\""), "{out}");
    let out = page.forward().unwrap();
    assert!(out.contains("title: \"Form page\""), "{out}");

    let out = page.navigate(&fixture("shadow.html")).unwrap();
    assert!(out.contains("title: \"Shadow page\""), "{out}");
    page.wait(&Wait { text: Some("Shadow".into()), ms: Some(2000), ..Default::default() }).unwrap();
    assert!(page.wait(&Wait { text: Some("never there".into()), ms: Some(300), ..Default::default() }).is_err());
    assert!(page.navigate("http://127.0.0.1:1/").is_err());
}

#[test]
fn highlight_and_capture_target() {
    let Some((_chrome, cdp)) = setup("form.html") else { return };
    let page = Page::new(&cdp);
    let button = find(&page.snapshot().unwrap(), "button", "Create account");
    page.highlight(&button).unwrap();
    assert_eq!(page.eval("!!document.getElementById('__kite_target')").unwrap(), serde_json::json!(true));
    let jpeg = page.capture_around(&button, 80.0).unwrap();
    assert_eq!(&jpeg[..2], &[0xff, 0xd8], "a JPEG");
    page.unhighlight().unwrap();
    assert_eq!(page.eval("!!document.getElementById('__kite_target')").unwrap(), serde_json::json!(false));
    // The outline never takes the click.
    assert!(page.click(&button).unwrap().contains("Submitted"));
}

#[test]
fn upload_through_a_button_and_submit_detection() {
    let Some((_chrome, cdp)) = setup("upload.html") else { return };
    let page = Page::new(&cdp);
    let snap = page.snapshot().unwrap();
    let dir = std::env::temp_dir().join(format!("kite-upload-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
    std::fs::write(&a, "a").unwrap();
    std::fs::write(&b, "b").unwrap();
    let paths = [a.display().to_string(), b.display().to_string()];
    // The hidden input is found from the button that opens it.
    let choose = find(&snap, "button", "Choose file");
    let out = page.upload(&choose, &paths).unwrap();
    assert!(out.contains("Picked: a.txt, b.txt"), "{out}");
    // A page heading has no file input around it.
    assert!(page.upload("e999999", &paths).is_err());
    // A default button in a form submits; a type=button does not; Enter in a form's text field does.
    assert!(page.submits(Some(&find(&snap, "button", "Save")), false));
    assert!(!page.submits(Some(&choose), false));
    assert!(page.submits(Some(&find(&snap, "textbox", "Name")), true));
    assert!(!page.submits(Some(&find(&snap, "textbox", "Name")), false));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn readable_text_and_selection() {
    let Some((_chrome, cdp)) = setup("article.html") else { return };
    let page = Page::new(&cdp);
    page.wait(&Wait { text: Some("Kites over Lisbon".into()), ..Default::default() }).unwrap();
    let r = page.readable().unwrap();
    assert_eq!(r.title, "Kites over Lisbon");
    assert!(r.url.ends_with("article.html"), "{}", r.url);
    assert!(r.text.starts_with("Kites over Lisbon\nEvery spring"), "{}", r.text);
    assert!(!r.text.contains("Archive") && !r.text.contains("Buy now") && !r.text.contains("Privacy"), "{}", r.text);
    assert_eq!(r.selection, "");
    page.eval("getSelection().selectAllChildren(document.getElementById('tip'))").unwrap();
    assert_eq!(page.readable().unwrap().selection, "A good kite needs a light frame — bamboo works best.");
}

#[test]
fn selection_popup_calls_its_binding() {
    let Some((_chrome, cdp)) = setup("article.html") else { return };
    let page = Page::new(&cdp);
    page.wait(&Wait { text: Some("Kites over Lisbon".into()), ..Default::default() }).unwrap();
    page.install_selection_popup().unwrap();
    // Page scripts don't see the binding.
    assert_eq!(page.eval("typeof kiteSelection").unwrap(), "undefined");
    page.eval("getSelection().selectAllChildren(document.getElementById('tip')); document.dispatchEvent(new MouseEvent('mouseup'))").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    let rect = page
        .eval("(() => { const r = document.documentElement.lastElementChild.getBoundingClientRect(); return [r.left, r.top, r.width, r.height] })()")
        .unwrap();
    let (x, y, w) = (rect[0].as_f64().unwrap(), rect[1].as_f64().unwrap(), rect[2].as_f64().unwrap());
    assert!(w > 50.0, "no popup: {rect}");
    // A real click on its first button, Summarize.
    for kind in ["mousePressed", "mouseReleased"] {
        cdp.send(
            "Input.dispatchMouseEvent",
            serde_json::json!({"type": kind, "x": x + 20.0, "y": y + 12.0, "button": "left", "clickCount": 1}),
        )
        .unwrap();
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    page.eval("1").unwrap();
    let called: Vec<_> = cdp.take_events().into_iter().filter(|e| e["method"] == "Runtime.bindingCalled").collect();
    assert_eq!(called.len(), 1, "{called:?}");
    let payload: serde_json::Value = serde_json::from_str(called[0]["params"]["payload"].as_str().unwrap()).unwrap();
    assert_eq!(payload, serde_json::json!({"kind": "summarize", "text": "A good kite needs a light frame — bamboo works best."}));
    // Again after the next load (Kite installs it on every load end).
    page.navigate(&fixture("article.html")).unwrap();
    page.install_selection_popup().unwrap();
}

#[test]
fn agent_cursor_moves_to_the_target_without_touching_the_page() {
    let Some((_chrome, cdp)) = setup("form.html") else { return };
    let page = Page::new(&cdp);
    let snap = page.snapshot().unwrap();
    let size = "[document.documentElement.scrollWidth, document.documentElement.scrollHeight, document.body.innerText.length]";
    let before = page.eval(size).unwrap();
    assert_eq!(page.cursor_position().unwrap(), None);

    // A click: the cursor ends on the button's middle, and the click still lands.
    let button = find(&snap, "button", "Dismiss banner");
    let middle = page.eval("(b => [b.x + b.width / 2, b.y + b.height / 2])(document.getElementById('dismiss').getBoundingClientRect())").unwrap();
    assert!(page.click(&button).unwrap().contains("is gone"));
    let (x, y) = page.cursor_position().unwrap().expect("a cursor");
    assert!((x - middle[0].as_f64().unwrap()).abs() < 1.0 && (y - middle[1].as_f64().unwrap()).abs() < 1.0, "{x},{y} vs {middle}");

    // Typing moves the same cursor on (one element, in a closed shadow root) and keeps the focus in the field.
    page.type_text(&find(&snap, "textbox", "Notes"), "hi").unwrap();
    let moved = page.cursor_position().unwrap().unwrap();
    assert_ne!(moved, (x, y));
    let facts = page.eval("(c => [document.querySelectorAll('kite-cursor').length, c.shadowRoot === null, getComputedStyle(c).pointerEvents, getComputedStyle(c).position, document.activeElement.id])(document.querySelector('kite-cursor'))").unwrap();
    assert_eq!(facts, serde_json::json!([1, true, "none", "fixed", "notes"]));
    page.hover(&find(&snap, "combobox", "Country")).unwrap();
    page.select(&find(&snap, "combobox", "Country"), "Japan").unwrap();

    // No layout shift: the document is as large as before, and the snapshot does not list the cursor.
    let mut after = page.eval(size).unwrap();
    after[2] = before[2].clone(); // (the banner's text went with it)
    assert_eq!(after, before);
    assert!(!page.snapshot().unwrap().contains("kite-cursor"));

    page.remove_cursor().unwrap();
    assert_eq!(page.cursor_position().unwrap(), None);
    assert_eq!(page.eval("document.querySelectorAll('kite-cursor').length").unwrap(), 0);
}

#[test]
fn screencast_frames_arrive_and_thumbnail_is_small() {
    use kite_automation::screencast;
    use std::sync::{Arc, Mutex};
    let Some((_chrome, cdp)) = setup("form.html") else { return };
    let frames: Arc<Mutex<Vec<(Vec<u8>, i64)>>> = Default::default();
    let seen = frames.clone();
    cdp.subscribe(screencast::FRAME, Box::new(move |params| seen.lock().unwrap().extend(screencast::frame(params))));
    cdp.send("Page.startScreencast", screencast::params()).unwrap();
    let page = Page::new(&cdp);
    // Events are read while a call waits: change the page until a frame came.
    for i in 0..50 {
        if !frames.lock().unwrap().is_empty() {
            break;
        }
        page.eval(&format!("document.title = 'tick {i}'; document.body.append('tick {i} ')")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let (jpeg, session) = frames.lock().unwrap().first().cloned().expect("a screencast frame");
    assert_eq!(&jpeg[..2], &[0xff, 0xd8], "a JPEG");
    cdp.send("Page.screencastFrameAck", serde_json::json!({"sessionId": session})).unwrap();
    cdp.send("Page.stopScreencast", serde_json::json!({})).unwrap();

    let small = page.thumbnail(320.0).unwrap();
    assert_eq!(&small[..2], &[0xff, 0xd8], "a JPEG");
    // A JPEG's size is in its SOF0 marker: ff c0, length, precision, height, width.
    let sof = small.windows(2).position(|w| w == [0xff, 0xc0]).unwrap();
    assert_eq!(u16::from_be_bytes([small[sof + 7], small[sof + 8]]), 320);
}

/// Serve one HTML file over http on 127.0.0.1 (a login needs a real origin; file:// has none). Returns the origin.
fn serve(name: &str) -> String {
    use std::io::{Read, Write};
    let html = std::fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", html.len());
            let _ = s.write_all(&html);
        }
    });
    origin
}

#[test]
fn card_fields_take_inputs_selects_and_provider_iframes() {
    let Some(bin) = Chrome::binary() else {
        eprintln!("SKIP: chrome-headless-shell not found (set KITE_CHROME)");
        return;
    };
    let origin = serve("card.html");
    let chrome = Chrome::launch(&bin).unwrap();
    let (_, ws) = chrome.new_tab(&format!("{origin}/card")).unwrap();
    let cdp = WsCdp::connect(&ws).unwrap();
    let page = Page::new(&cdp);
    page.wait(&Wait { text: Some("Checkout".into()), ..Default::default() }).unwrap();
    let snap = page.snapshot().unwrap();
    println!("{snap}");
    let r = |role: &str, name: &str| find(&snap, role, name);
    let v = |s: &str| vec![s.to_string()];
    assert!(page.fill_card_field("https://evil.example", &r("textbox", "CVC"), &v("123")).is_err());
    page.fill_card_field(&origin, &r("textbox", "CVC"), &v("123")).unwrap();
    page.fill_card_field(&origin, &r("combobox", "Month"), &["12".into(), "December".into()]).unwrap();
    page.fill_card_field(&origin, &r("combobox", "Year"), &["2026".into(), "26".into()]).unwrap();
    page.fill_card_field(&origin, &r("Iframe", "Card number"), &v("4242424242424242")).unwrap();
    assert_eq!(page.eval("document.getElementById('cvc').value").unwrap(), "123");
    assert_eq!(page.eval("document.getElementById('mm').value").unwrap(), "12");
    assert_eq!(page.eval("document.getElementById('yy').value").unwrap(), "2026");
    assert_eq!(page.eval("document.getElementById('num').contentDocument.getElementById('n').value").unwrap(), "4242424242424242");
}

#[test]
fn new_password_goes_only_into_password_fields_of_the_origin() {
    let Some(bin) = Chrome::binary() else {
        eprintln!("SKIP: chrome-headless-shell not found (set KITE_CHROME)");
        return;
    };
    let origin = serve("login.html");
    let chrome = Chrome::launch(&bin).unwrap();
    let (_, ws) = chrome.new_tab(&format!("{origin}/login")).unwrap();
    let cdp = WsCdp::connect(&ws).unwrap();
    let page = Page::new(&cdp);
    page.wait(&Wait { text: Some("Log in".into()), ..Default::default() }).unwrap();
    let snap = page.snapshot().unwrap();
    let (user, pw) = (find(&snap, "textbox", "Email"), find(&snap, "textbox", "Password"));
    assert!(page.fill_new_password(&origin, &[&user], "N3w-pass").is_err(), "not a password field");
    assert!(page.fill_new_password("https://evil.example", &[&pw], "N3w-pass").is_err());
    assert_eq!(page.eval("document.getElementById('pw').value").unwrap(), "");
    page.eval("document.getElementById('pw').value = 'old'").unwrap();
    page.fill_new_password(&origin, &[&pw], "N3w-pass").unwrap();
    assert_eq!(page.eval("document.getElementById('pw').value").unwrap(), "N3w-pass");
}

#[test]
fn login_fill_watch_and_redaction() {
    let Some(bin) = Chrome::binary() else {
        eprintln!("SKIP: chrome-headless-shell not found (set KITE_CHROME)");
        return;
    };
    let origin = serve("login.html");
    let chrome = Chrome::launch(&bin).unwrap();
    let (_, ws) = chrome.new_tab(&format!("{origin}/login")).unwrap();
    let cdp = WsCdp::connect(&ws).unwrap();
    let page = Page::new(&cdp);
    page.wait(&Wait { text: Some("Log in".into()), ..Default::default() }).unwrap();
    page.install_login_watch().unwrap();
    assert_eq!(page.eval("typeof kiteLogin").unwrap(), "undefined", "page scripts don't see the binding");
    page.eval("1").unwrap();
    let payloads = |cdp: &WsCdp| -> Vec<serde_json::Value> {
        cdp.take_events()
            .into_iter()
            .filter(|e| e["method"] == "Runtime.bindingCalled" && e["params"]["name"] == "kiteLogin")
            .map(|e| serde_json::from_str(e["params"]["payload"].as_str().unwrap()).unwrap())
            .collect()
    };
    assert_eq!(payloads(&cdp), vec![serde_json::json!({"kind": "form", "present": true})]);

    // Another origin is refused and nothing is typed.
    assert!(page.fill_login("https://evil.example", None, "ann@example.com", "hunter2-secret").is_err());
    assert_eq!(page.eval("document.getElementById('pw').value").unwrap(), "");

    page.fill_login(&origin, None, "ann@example.com", "hunter2-secret").unwrap();
    assert_eq!(page.eval("document.getElementById('user').value").unwrap(), "ann@example.com");
    assert_eq!(page.eval("document.getElementById('pw').value").unwrap(), "hunter2-secret");
    // Filling again replaces, never appends.
    page.fill_login(&origin, None, "ann@example.com", "hunter2-secret").unwrap();
    assert_eq!(page.eval("document.getElementById('pw').value").unwrap(), "hunter2-secret");

    let snap = page.snapshot().unwrap();
    println!("{snap}");
    assert!(snap.contains("textbox \"Password\" password: •••• "), "{snap}");
    assert!(snap.contains("textbox \"PIN\" password: •••• [ref="), "shadow DOM password too: {snap}");
    assert!(!snap.contains("hunter2") && !snap.contains("shadow-pin") && !snap.contains("•••••"), "{snap}");
    assert!(snap.contains("value=\"ann@example.com\""));

    // Typing into a password field reports no value; neither does the focused field's label.
    let pw = find(&snap, "textbox", "Password");
    let out = page.type_text(&pw, "!").unwrap();
    assert!(!out.contains("hunter2"), "{out}");
    page.eval("document.getElementById('pw').setAttribute('aria-label', '')").unwrap();
    assert!(!page.label(None).unwrap().contains("hunter2"));

    // A real click on the submit button reports the login for saving.
    payloads(&cdp);
    page.click(&find(&snap, "button", "Log in")).unwrap();
    page.eval("1").unwrap();
    let got = payloads(&cdp);
    assert!(got.contains(&serde_json::json!({"kind": "submit", "origin": origin, "username": "ann@example.com", "password": "hunter2-secret!"})), "{got:?}");
}

#[test]
fn capture_skips_pages_with_a_password_field_in_use() {
    let Some((_chrome, cdp)) = setup("bank.html") else { return };
    let page = Page::new(&cdp);
    page.wait(&Wait { text: Some("Welcome back".into()), ..Default::default() }).unwrap();
    let r = page.capture().unwrap().expect("an empty, unfocused password field: captured");
    assert_eq!(r.title, "Sign in to Example Bank");
    assert!(r.text.contains("Sign in to see your accounts."), "{}", r.text);
    // Filled (typed, or by a password manager): nothing is read.
    page.eval("document.getElementById('pw').value = 'hunter2'").unwrap();
    assert!(page.capture().unwrap().is_none());
    // Empty but focused: still nothing.
    page.eval("const pw = document.getElementById('pw'); pw.value = ''; pw.focus()").unwrap();
    assert!(page.capture().unwrap().is_none());
    // Focus elsewhere, field empty: captured again, and never with a field's value.
    page.eval("document.getElementById('note').focus(); document.getElementById('user').value = 'ana'").unwrap();
    let r = page.capture().unwrap().expect("captured");
    assert!(!r.text.contains("hunter2") && !r.text.contains("ana"), "{}", r.text);
}

#[test]
fn only_press_a_live_exposed_target_even_after_hover() {
    let Some((_chrome, cdp)) = setup("safe-actions.html") else { return };
    let page = Page::new(&cdp);
    let snap = page.snapshot().unwrap();
    let button = |name| find(&snap, "button", name);
    for name in ["Disabled", "Unavailable"] {
        assert!(page.click(&button(name)).is_err());
    }
    let stale = button("Was here");
    page.eval("document.querySelector('#stale').remove()").unwrap();
    assert!(page.click(&stale).is_err());
    page.wait(&Wait { gone: Some(stale), ms: Some(500), ..Default::default() }).unwrap();
    // Hover opens a layer between the cursor move and the press.
    assert!(page.click(&button("Menu")).is_err());
    assert_eq!(page.eval("document.querySelector('#cover').hidden").unwrap(), false);
    // A page's own hit-test implementation must not choose where Kite clicks.
    page.eval("document.elementFromPoint = () => document.querySelector('#target'); true").unwrap();
    assert!(page.click(&button("Choose")).is_err());
    assert_eq!(page.eval("presses").unwrap(), serde_json::json!([]));
    // Only the middle is covered; a visible point on the same button works.
    page.eval("document.querySelector('#cover').style.inset = '0 auto auto 75px'; document.querySelector('#cover').style.cssText += 'width:50px;height:90px'").unwrap();
    let result = page.click(&button("Choose")).unwrap();
    assert!(result.contains("chosen, trusted=true"), "{result}");
    assert_eq!(page.eval("presses").unwrap(), serde_json::json!(["target"]));
}

#[test]
fn private_fields_and_wait_errors_do_not_echo_values() {
    let Some((_chrome, cdp)) = setup("safe-actions.html") else { return };
    let page = Page::new(&cdp);
    let snap = page.snapshot().unwrap();
    assert!(!snap.contains("private-test-"));
    let field = find(&snap, "textbox", "Verification");
    let note = page.type_text(&field, "x").unwrap();
    assert!(!note.contains("private-test-"));
    assert!(!page.label(None).unwrap().contains("private-test-"));
    let err = page.wait(&Wait { text: Some("private-test-value".into()), ms: Some(0), ..Default::default() }).unwrap_err();
    assert!(!err.to_string().contains("private-test-"));
    for text in [None, Some("never".into())] {
        assert!(page.wait(&Wait { text, ms: Some(u64::MAX), ..Default::default() }).is_err());
    }
    page.eval("document.querySelector('input').style.visibility = 'hidden'").unwrap();
    page.wait(&Wait { load: true, gone: Some(field), text: Some("Choose".into()), text_gone: Some("absent".into()), ms: Some(500) }).unwrap();
}

#[test]
fn closed_shadow_private_fields_are_masked_but_ordinary_values_remain() {
    let Some((_chrome, cdp)) = setup("shadow.html") else { return };
    let snap = Page::new(&cdp).snapshot().unwrap();
    assert!(snap.contains("Verification") && snap.contains("Revealed"));
    assert!(!snap.contains("private-fixture") && !snap.contains("private-revealed"));
    assert!(snap.contains("nonsensitive-value"));
}
