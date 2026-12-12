"""Offline CDP checks for the exact closure shipped in the browser.

Install Playwright in a test environment; set CHROME to a Chromium executable
or use Playwright's bundled Chromium. All requests are fulfilled locally.
"""
import os
import time
from pathlib import Path

from playwright.sync_api import Error, sync_playwright

JS = (Path(__file__).resolve().parents[2] / "crates/kite-app/src/secure_field.js").read_text()
ORIGIN = "https://field.test:9443"
URL = ORIGIN + "/login"
PAGE = """<form method=post>
<input type=email autocomplete=username value="test@example.test">
<input id=a type=password autocomplete=current-password>
<input id=b type=password autocomplete=current-password>
<input id=otp type=tel autocomplete=one-time-code>
<input id=api_key type=text>
<input id=plain type=text>
</form>
<iframe srcdoc="<input id=child type=password>"></iframe>
<script>
window.submits = 0; window.inputs = 0;
document.addEventListener('submit', e => { e.preventDefault(); submits++; });
document.addEventListener('input', () => inputs++);
</script>"""
DUMMY = "synthetic-fixture"
CALL = "function(k,u,o,v,t) { return this(k,u,o,v,t); }"


def check(page, session):
    def load():
        page.goto(URL)
        page.focus("#a")

    def bind():
        frame = session.send("Page.getFrameTree")["frameTree"]["frame"]
        assert frame["securityOrigin"] == ORIGIN and frame["loaderId"]
        context = session.send("Page.createIsolatedWorld", {"frameId": frame["id"]})
        obj = session.send("Runtime.evaluate", {
            "expression": JS, "contextId": context["executionContextId"],
            "returnByValue": False, "userGesture": False, "silent": True,
        })["result"]
        return obj.get("objectId")

    def use(handle, kind="password", value=None, url=URL, origin=ORIGIN, valid=True):
        assert handle
        reply = session.send("Runtime.callFunctionOn", {
            "objectId": handle, "functionDeclaration": CALL,
            "arguments": [{"value": x} for x in (kind, url, origin, value, int(time.time()*1000)+5000 if valid else 0)],
            "silent": True, "returnByValue": True, "userGesture": False,
        })
        assert "exceptionDetails" not in reply and DUMMY not in str(reply)
        return reply["result"]["value"]

    for selector, kind in [("#a", "password"), ("#otp", "otp"), ("#api_key", "api")]:
        load()
        page.focus(selector)
        handle = bind()
        assert use(handle, kind)
        assert not use(handle, kind, DUMMY, origin="https://field.test")
        assert not use(handle, kind, DUMMY, url=URL + "#other")
        assert not use(handle, "password" if kind != "password" else "otp", DUMMY)
        value = "012345" if kind == "otp" else DUMMY
        assert use(handle, kind, value)
        assert page.input_value(selector) == value
        page.evaluate("document.activeElement.value = ''")
        assert not use(handle, kind, value)
        assert page.evaluate("[window.submits, window.inputs]") == [0, 1]

    for change in [
        "b.focus()", "b.focus(); a.focus()", "a.readOnly = true", "a.disabled = true", "a.hidden = true",
        "a.type = 'text'", "a.name = 'other'", "a.style.opacity = '0'",
        "a.value = 'preexisting'", "a.form.action = 'https://different.test/'",
        "a.form.querySelector('input[type=email]').value = 'changed@example.test'",
        "location.hash = 'other'",
        "const copy = a.cloneNode(true); a.replaceWith(copy); copy.focus()",
        "const cover = document.createElement('div'); cover.style = 'position:fixed;inset:0'; document.body.append(cover)",
        "document.querySelector('iframe').contentDocument.querySelector('input').focus()",
    ]:
        load()
        handle = bind()
        assert use(handle)
        page.evaluate(change)
        assert not use(handle, value=DUMMY), change
        assert page.evaluate("[window.submits, window.inputs]") == [0, 0]
    load()
    assert not use(bind(), value=DUMMY, valid=False)
    assert page.input_value("#a") == ""
    page.focus("#plain")
    handle = bind()
    assert not any(use(handle, kind, DUMMY) for kind in ["password", "otp", "api"])
    load()
    old = bind()
    page.reload()
    page.focus("#a")
    try:
        assert not use(old, value=DUMMY)
    except Error:  # CDP discarded the old document's remote object
        pass
    assert page.input_value("#a") == ""
    print("PASS: 3 field types, one use, origin/path, 15 swaps, stale command, plain text, reload, no submit")


with sync_playwright() as pw:
    browser = pw.chromium.launch(executable_path=os.environ.get("CHROME"), headless=True)
    try:
        context = browser.new_context(service_workers="block")
        context.route("**/*", lambda route: route.fulfill(status=200, body=PAGE, content_type="text/html"))
        tab = context.new_page()
        check(tab, context.new_cdp_session(tab))
    finally:
        browser.close()
