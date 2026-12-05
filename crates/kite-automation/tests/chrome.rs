//! Integration tests against chrome-headless-shell and local HTML fixtures.
//! Skipped (with a message) when the binary is missing; see `Chrome::binary`.
use kite_automation::ws::{Chrome, WsCdp};
use kite_automation::{Page, Wait};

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
    Page::new(&cdp).wait(&Wait { load: true, ..Default::default() }).unwrap();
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
