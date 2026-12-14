#!/usr/bin/env python3
"""Native Popular-directory journey for S18.

The signed fixture is test material, not a production publisher. This script
proves the desktop list shape, one-click add, local-edit precedence and
last-good retention; it does not satisfy S18's production publish gate.
"""

import base64
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
APP = os.environ.get("AIO_DESKTOP_BIN", os.path.join(ROOT, "target", "debug", "desktop"))
DRIVER = os.environ.get("TAURI_DRIVER", "tauri-driver")
NATIVE = os.environ.get("WEBKIT_WEBDRIVER")
ARTIFACTS = os.path.join(ROOT, "target", "e2e", "s18")
TIMEOUT = float(os.environ.get("AIO_E2E_TIMEOUT", "60"))

FIXTURE = "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/58139cfb8d65566a62d9fe3238fd7aba00ec44ef"
PUBLIC_KEY = open(os.path.join(ROOT, "tests", "fixtures", "directory", "public-key.txt")).read().strip()
FIXTURE_MODE = os.environ.get("AIO_S18_FIXTURE", FIXTURE)


def free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def request(port, method, path, body=None, timeout=30):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(
        f"http://127.0.0.1:{port}{path}",
        data=data,
        method=method,
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=timeout) as response:
        return json.loads(response.read())


def wait_for(port, deadline):
    while time.time() < deadline:
        try:
            request(port, "GET", "/status", timeout=2)
            return
        except (urllib.error.URLError, OSError):
            time.sleep(0.1)
    raise RuntimeError("tauri-driver did not start")


def find_element(port, session, css, deadline):
    while time.time() < deadline:
        try:
            value = request(
                port,
                "POST",
                f"/session/{session}/element",
                {"using": "css selector", "value": css},
                timeout=5,
            )["value"]
            return next(iter(value.values()))
        except urllib.error.HTTPError:
            time.sleep(0.2)
    raise RuntimeError(f"element not found: {css}")


def send_keys(port, session, element, text):
    request(
        port,
        "POST",
        f"/session/{session}/element/{element}/value",
        {"text": text, "value": list(text)},
        timeout=10,
    )


def body_text(port, session):
    return request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {"script": "return document.body ? document.body.innerText : '';", "args": []},
        timeout=10,
    )["value"] or ""


def wait_for_text(port, session, expected):
    end = time.time() + 30
    last = ""
    while time.time() < end:
        try:
            last = body_text(port, session)
            if expected in last:
                return
        except (RuntimeError, urllib.error.HTTPError):
            pass
        time.sleep(0.2)
    raise RuntimeError(f"body never contained {expected!r}: {last}")


def wait_for_reloaded_text(port, session, expected):
    time.sleep(1.0)
    end = time.time() + 30
    last = ""
    while time.time() < end:
        try:
            request(
                port, "POST", f"/session/{session}/execute/sync", {"script": "location.reload();", "args": []}
            )
            time.sleep(0.4)
            last = body_text(port, session)
            if expected in last:
                return
        except (RuntimeError, urllib.error.HTTPError):
            pass
        time.sleep(0.5)
    raise RuntimeError(f"body never contained {expected!r} after reload: {last}")


def wait_for_no_text(port, session, unexpected):
    end = time.time() + 30
    last = ""
    while time.time() < end:
        try:
            last = body_text(port, session)
            if unexpected not in last:
                return
        except (RuntimeError, urllib.error.HTTPError):
            pass
        time.sleep(0.2)
    raise RuntimeError(f"body still contained {unexpected!r}: {last}")


def click_text(port, session, text):
    request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {
            "script": """
            const target = Array.from(document.querySelectorAll('button, a, summary')).find(
                (element) => element.textContent.trim().startsWith(arguments[0])
            );
            if (!target) throw new Error('missing control: ' + arguments[0]);
            target.click();
            """,
            "args": [text],
        },
        timeout=10,
    )


def click_popular(port, session, card_text, control_text):
    request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {
            "script": """
            const section = Array.from(document.querySelectorAll('section')).find(
                (element) => element.textContent.includes('Popular repositories')
            );
            if (!section) throw new Error('missing popular section');
            const card = Array.from(section.querySelectorAll('li')).find(
                (element) => element.textContent.includes(arguments[0])
            );
            if (!card) throw new Error('missing popular card: ' + arguments[0]);
            const target = Array.from(card.querySelectorAll('button, a')).find(
                (element) => element.textContent.trim().startsWith(arguments[1])
            );
            if (!target) throw new Error('missing control: ' + arguments[1]);
            target.click();
            """,
            "args": [card_text, control_text],
        },
        timeout=10,
    )


def edit_source_label(port, session, card_text, label):
    request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {
            "script": """
            const card = Array.from(document.querySelectorAll('li')).find(
                (element) => element.textContent.includes(arguments[0]) && element.querySelector('input[name=label]')
            );
            if (!card) throw new Error('missing source card: ' + arguments[0]);
            const details = card.querySelector('details');
            if (details) details.open = true;
            const input = card.querySelector('input[name=label]');
            input.value = arguments[1];
            input.dispatchEvent(new Event('input', { bubbles: true }));
            input.dispatchEvent(new Event('change', { bubbles: true }));
            """,
            "args": [card_text, label],
        },
        timeout=10,
    )


def submit_source_card(port, session, card_text, control_text):
    request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {
            "script": """
            const card = Array.from(document.querySelectorAll('li')).find(
                (element) => element.textContent.includes(arguments[0]) && element.querySelector('input[name=label]')
            );
            if (!card) throw new Error('missing source card: ' + arguments[0]);
            const details = card.querySelector('details');
            if (details) details.open = true;
            const target = Array.from(card.querySelectorAll('button')).find(
                (element) => element.textContent.trim().startsWith(arguments[1])
            );
            if (!target) throw new Error('missing control: ' + arguments[1]);
            target.click();
            """,
            "args": [card_text, control_text],
        },
        timeout=10,
    )


def screenshot(port, session, name):
    shot = request(port, "GET", f"/session/{session}/screenshot", timeout=30)["value"]
    os.makedirs(ARTIFACTS, exist_ok=True)
    path = os.path.join(ARTIFACTS, name)
    with open(path, "wb") as handle:
        handle.write(base64.b64decode(shot))
    print(f"screenshot: {path}")


def open_session(root, directory_url, body):
    if not os.path.isfile(APP):
        raise RuntimeError(f"desktop binary not found: {APP}")
    driver = shutil.which(DRIVER) if os.sep not in DRIVER else DRIVER
    native = shutil.which(NATIVE) if NATIVE and os.sep not in NATIVE else NATIVE
    if not driver or not native:
        raise RuntimeError("tauri-driver or WebKitWebDriver not found")
    port = free_port()
    env = dict(
        os.environ,
        XDG_DATA_HOME=os.path.join(root, "data"),
        XDG_CACHE_HOME=os.path.join(root, "cache"),
        WEBKIT_DISABLE_COMPOSITING_MODE="1",
        AIO_DIRECTORY_URL=directory_url,
        AIO_DIRECTORY_KEY_ID="directory-fixture",
        AIO_DIRECTORY_PUBLIC_KEY=PUBLIC_KEY,
    )
    process = subprocess.Popen([driver, "--port", str(port), "--native-driver", native], env=env)
    session = None
    try:
        wait_for(port, time.time() + TIMEOUT)
        caps = {"capabilities": {"alwaysMatch": {"browserName": "wry", "tauri:options": {"application": APP}}}}
        session = request(port, "POST", "/session", caps)["value"]["sessionId"]
        wait_for_text(port, session, "Applications")
        body(port, session)
        return 0
    finally:
        if session:
            try:
                request(port, "DELETE", f"/session/{session}", timeout=10)
            except Exception:
                pass
        process.terminate()
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()


def main() -> int:
    root = tempfile.mkdtemp(prefix="aio-s18-")

    def first_session(port, session):
        click_text(port, session, "Repositories")
        wait_for_text(port, session, "Popular repositories")
        wait_for_text(port, session, "No verified directory is cached yet")
        screenshot(port, session, "directory-empty.png")
        click_text(port, session, "Refresh directory")
        wait_for_reloaded_text(port, session, "Popular directory refreshed")
        screenshot(port, session, "directory-refreshed.png")
        click_text(port, session, "Open repositories")
        wait_for_text(port, session, "sequence 10")
        wait_for_text(port, session, "Clock")
        wait_for_text(port, session, "Retired clock")
        screenshot(port, session, "directory-list.png")

        click_popular(port, session, "Clock", "Add")
        wait_for_reloaded_text(port, session, "Source updated")
        click_text(port, session, "Open repositories")
        wait_for_text(port, session, "popular clock")
        screenshot(port, session, "directory-added.png")

        edit_source_label(port, session, "Clock", "My Clock")
        submit_source_card(port, session, "Clock", "Review change")
        wait_for_reloaded_text(port, session, "Review the plan")
        click_text(port, session, "Apply source change")
        wait_for_reloaded_text(port, session, "Source updated")
        click_text(port, session, "Open repositories")
        wait_for_text(port, session, "My Clock")
        wait_for_text(port, session, "local edits")
        screenshot(port, session, "directory-local-edit.png")

        # A resize and focus pass is part of X01; the page remains usable.
        request(
            port,
            "POST",
            f"/session/{session}/window/rect",
            {"width": 900, "height": 700},
            timeout=10,
        )
        time.sleep(0.5)
        wait_for_text(port, session, "Popular repositories")
        screenshot(port, session, "directory-resized.png")

    def second_session(port, session):
        click_text(port, session, "Repositories")
        wait_for_text(port, session, "Popular repositories")
        click_text(port, session, "Refresh directory")
        wait_for_reloaded_text(port, session, "Popular directory refreshed")
        click_text(port, session, "Open repositories")
        wait_for_text(port, session, "sequence 11")
        wait_for_text(port, session, "Clock 2")
        wait_for_text(port, session, "My Clock")
        wait_for_text(port, session, "local edits")
        wait_for_no_text(port, session, "Update available")
        screenshot(port, session, "directory-sequence-11.png")

    def bad_signature_session(port, session):
        click_text(port, session, "Repositories")
        wait_for_text(port, session, "Popular repositories")
        click_text(port, session, "Refresh directory")
        wait_for_reloaded_text(port, session, "invalid_signature")
        click_text(port, session, "Repositories")
        wait_for_text(port, session, "sequence 11")
        wait_for_text(port, session, "Clock 2")
        wait_for_text(port, session, "My Clock")
        screenshot(port, session, "directory-last-good.png")

    open_session(root, f"{FIXTURE}/clean/sequence-10.json", first_session)
    open_session(root, f"{FIXTURE}/clean/sequence-11.json", second_session)
    open_session(root, f"{FIXTURE}/bad/bad-signature.json", bad_signature_session)
    shutil.rmtree(root, ignore_errors=True)
    print("DIRECTORY_UI_PASS")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:  # noqa: BLE001 - report the actual UI failure
        print(f"DIRECTORY_UI_FAIL: {error}", file=sys.stderr)
        sys.exit(1)
