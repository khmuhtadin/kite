#!/usr/bin/env python3
"""Native Kite smoke: isolated profile, loopback pages, synthetic extension, no agents.

Build a separate Kite.app, then run: python3 scripts/qa-smoke.py /path/to/Kite.app
Use the full workspace tests for simulated concurrent agent sessions. This script
exercises the native CEF host; it does not validate a live provider or pixel motion.
"""
import argparse
import hashlib
import http.server
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time


class Fixture(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        error = self.path == "/unavailable"
        label = "unavailable" if error else "ready"
        if self.path == "/account":
            label = "account-alpha" if "kite_qa_session=alpha" in self.headers.get("Cookie", "") else "account-empty"
        html = ("<!doctype html><meta charset=utf-8><title>Kite QA %s</title>"
                "<main><h1>Kite QA — browser fixture</h1><a href='/next'>Next</a></main>"
                ) % label
        body = html.encode()
        self.send_response(503 if error else 200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        if self.path == "/sign-in-alpha":
            self.send_header("Set-Cookie", "kite_qa_session=alpha; Path=/; HttpOnly; SameSite=Lax")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def smoke(app, root, iterations):
    data, home, tmp, bin_dir = (root / name for name in ("profile", "home", "tmp", "bin"))
    for directory in (data, home, tmp, bin_dir):
        directory.mkdir()
    (data / "ai.json").write_text('{"enabled":false}', encoding="utf-8")
    # Agent discovery can run on startup even with AI off. Mask installed tools
    # before the app's Homebrew fallback so this fixture can't probe real accounts.
    for name in ("claude", "codex", "agy", "gemini", "opencode", "copilot", "kimi", "qwen", "goose", "no-login-shell"):
        stub = bin_dir / name
        stub.write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
        stub.chmod(0o700)
    ext = data / "Extensions" / "fixture"
    ext.mkdir(parents=True)
    alphabet = "abcdefghijklmnop"
    ext_id = hashlib.sha256(os.fsencode(ext)).hexdigest()[:32].translate(
        str.maketrans("0123456789abcdef", alphabet))
    (ext / "manifest.json").write_text(json.dumps({
        "manifest_version": 3, "name": "Kite QA fixture", "version": "1",
        "action": {"default_popup": "popup.html"}, "options_page": "options.html",
    }), encoding="utf-8")
    (ext / "popup.html").write_text("<!doctype html><title>Kite QA popup</title><p>Fixture</p>", encoding="utf-8")
    (ext / "options.html").write_text("<!doctype html><title>Kite QA options</title><p>Fixture</p>", encoding="utf-8")
    (data / "extensions.json").write_text(json.dumps({"default": {ext_id: True}}), encoding="utf-8")

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    origin = f"http://127.0.0.1:{server.server_port}"
    cmd, log = root / "commands", root / "kite.log"
    env = {
        "HOME": str(home), "TMPDIR": str(tmp), "PATH": f"{bin_dir}:/usr/bin:/bin",
        "SHELL": str(bin_dir / "no-login-shell"), "LANG": "en_US.UTF-8",
        "KITE_DATA_DIR": str(data), "KITE_CMD": str(cmd),
        "KITE_DEBUG": "1", "KITE_UPDATE_FEED": f"{origin}/unavailable",
    }
    with log.open("wb") as out:
        child = subprocess.Popen([str(app)], cwd=root, env=env, stdout=out, stderr=subprocess.STDOUT)

    def until(read, label, seconds=15):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            if child.poll() is not None:
                raise RuntimeError(f"Kite exited ({child.returncode}) during {label}")
            value = read()
            if value:
                return value
            time.sleep(0.15)
        raise RuntimeError(f"Timed out: {label}")

    def command(*lines):
        until(lambda: not cmd.exists(), "prior command consumed")
        staging = root / "commands.next"
        staging.write_text("\n".join(lines) + "\n", encoding="utf-8")
        staging.replace(cmd)

    def output(verb):
        file = root / f"{verb}.json"
        file.unlink(missing_ok=True)
        command(f"{verb} {file}")
        def parse():
            try:
                return (True, json.loads(file.read_text(encoding="utf-8")))
            except (OSError, ValueError):
                return None
        return until(parse, f"{verb} debug response")[1]

    def wait_value(read, label, seconds=20):
        return until(read, label, seconds)

    def has_tab(url, title=None):
        return any(
            tab.get("url") == url and (title is None or tab.get("title") == title)
            for tab in output("dump")
        )

    try:
        wait_value(lambda: bool(output("dump")), "initial Home", 35)
        command(f"new {origin}/home")
        wait_value(lambda: has_tab(f"{origin}/home", "Kite QA ready"), "CEF loopback page")
        for i in range(iterations):
            url = f"{origin}/page-{i}"
            command(f"new {url}")
            wait_value(lambda: has_tab(url), "tab created")
            command("reload", "close")
            wait_value(lambda: not has_tab(url), "tab closed")
        command(f"new {origin}/unavailable")
        wait_value(lambda: has_tab(f"{origin}/unavailable"), "HTTP error page remains responsive")
        command("close", "settings general")
        if output("state").get("kite.ai_enabled") is not False:
            raise RuntimeError("Test profile did not keep AI disabled")
        def ext_ready():
            return any(row.get("id") == ext_id and row.get("loaded")
                       for row in (output("state").get("kite.extensions") or []))
        wait_value(ext_ready, "synthetic extension registered")
        request = json.dumps({"id": ext_id, "profile": "default"}, separators=(",", ":"))
        command(f"invoke extension_open {request}")
        wait_value(lambda: (output("state").get("kite.peek") or {}).get("url", "").startswith(
            f"chrome-extension://{ext_id}/"), "extension popup navigation")
        command("invoke close_peek")
        wait_value(lambda: not output("state").get("kite.peek"), "extension popup closed")
        command(f"invoke extension_options {request}")
        wait_value(lambda: has_tab(f"chrome-extension://{ext_id}/options.html", "Kite QA options"),
                   "extension options page loaded")
        command(f"new {origin}/sign-in-alpha")
        wait_value(lambda: has_tab(f"{origin}/sign-in-alpha", "Kite QA ready"), "synthetic sign-in")
        command(f"new {origin}/account")
        wait_value(lambda: has_tab(f"{origin}/account", "Kite QA account-alpha"), "default profile cookie")
        command('invoke new_profile {"name":"QA second profile","color":"blue"}')

        def second_profile():
            profiles = output("state").get("kite.profiles") or []
            return next((p.get("id") for p in profiles if p.get("name") == "QA second profile"), None)

        profile = wait_value(second_profile, "second profile created")
        args = json.dumps({"profile": profile, "url": f"{origin}/account"}, separators=(",", ":"))
        command(f"invoke new_tab_in_profile {args}")
        wait_value(lambda: has_tab(f"{origin}/account", "Kite QA account-empty"), "second profile cookie isolation")
        command("quit")
        if child.wait(timeout=20) != 0:
            raise RuntimeError(f"Kite quit with {child.returncode}")
        print(f"PASS: native Home, loopback page, {iterations} tab cycles, HTTP error, "
              "Settings command, extension popup/options, separate profile cookies, clean quit")
    except Exception:
        if log.exists():
            print(log.read_text(encoding="utf-8", errors="replace")[-5000:], file=sys.stderr)
        raise
    finally:
        if child.poll() is None:
            child.terminate()
            try:
                child.wait(timeout=5)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()
        server.shutdown()
        server.server_close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path, help="Path to the dedicated smoke-test Kite.app")
    parser.add_argument("--iterations", type=int, choices=range(1, 51), default=12)
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("native Kite smoke requires macOS")
    app = (args.app / "Contents/MacOS/Kite").resolve(strict=True)
    if not app.is_file() or not os.access(app, os.X_OK):
        parser.error("Kite executable missing")
    with tempfile.TemporaryDirectory(prefix="kite-native-qa-") as directory:
        smoke(app, Path(directory).resolve(), args.iterations)


if __name__ == "__main__":
    main()
