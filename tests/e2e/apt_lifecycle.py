#!/usr/bin/env python3
"""Native Debian APT source -> exact offer -> launch -> removal journey.

Run with a fresh XDG root, tauri-driver and WebKitWebDriver:

    AIO_S12_KEY=/tmp/aio-s12/public.asc \
    AIO_S12_BASE=https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/debian-fixture/repo/ \
    python3 tests/e2e/apt_lifecycle.py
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
ARTIFACTS = os.path.join(ROOT, "target", "e2e", "s12")
TIMEOUT = float(os.environ.get("AIO_E2E_TIMEOUT", "60"))
BASE = os.environ.get(
    "AIO_S12_BASE", "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/debian-fixture/repo/"
)
KEY = os.environ.get("AIO_S12_KEY", "/tmp/aio-s12/public.asc")


def free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def request(port, method, path, body=None, timeout=30):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(
        f"http://127.0.0.1:{port}{path}", data=data, method=method, headers={"Content-Type": "application/json"}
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
                port, "POST", f"/session/{session}/element", {"using": "css selector", "value": css}, timeout=5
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
    return (
        request(
            port,
            "POST",
            f"/session/{session}/execute/sync",
            {"script": "return document.body ? document.body.innerText : '';", "args": []},
            timeout=10,
        )["value"]
        or ""
    )


def wait_for_text(port, session, expected, timeout=60):
    end = time.time() + timeout
    last = ""
    while time.time() < end:
        try:
            last = body_text(port, session)
            if expected in last:
                return
        except (RuntimeError, urllib.error.HTTPError):
            pass
        time.sleep(0.3)
    raise RuntimeError(f"body never contained {expected!r}: {last}")


def wait_for_reloaded_text(port, session, expected, timeout=60):
    time.sleep(1.0)
    end = time.time() + timeout
    last = ""
    while time.time() < end:
        try:
            request(port, "POST", f"/session/{session}/execute/sync", {"script": "location.reload();", "args": []})
            time.sleep(0.4)
            last = body_text(port, session)
            if expected in last:
                return
        except (RuntimeError, urllib.error.HTTPError):
            pass
    raise RuntimeError(f"body never contained {expected!r} after reload: {last}")


def click_text(port, session, text, timeout=10):
    end = time.time() + timeout
    while time.time() < end:
        try:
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
            return
        except urllib.error.HTTPError:
            time.sleep(0.3)
    raise RuntimeError(f"control not found: {text}")


def click_css(port, session, selector, timeout=20):
    end = time.time() + timeout
    while time.time() < end:
        try:
            request(
                port,
                "POST",
                f"/session/{session}/execute/sync",
                {
                    "script": """
                    const target = document.querySelector(arguments[0]);
                    if (!target) throw new Error('missing control: ' + arguments[0]);
                    target.click();
                    """,
                    "args": [selector],
                },
                timeout=10,
            )
            return
        except urllib.error.HTTPError:
            time.sleep(0.3)
    raise RuntimeError(f"control not found: {selector}")


def click_exact(port, session, text, timeout=20):
    end = time.time() + timeout
    while time.time() < end:
        try:
            request(
                port,
                "POST",
                f"/session/{session}/execute/sync",
                {
                    "script": """
                    const target = Array.from(document.querySelectorAll('button, a')).find(
                        (element) => element.textContent.trim() === arguments[0]
                    );
                    if (!target) throw new Error('missing control: ' + arguments[0]);
                    target.click();
                    """,
                    "args": [text],
                },
                timeout=10,
            )
            return
        except urllib.error.HTTPError:
            time.sleep(0.3)
    raise RuntimeError(f"control not found: {text}")


def set_value(port, session, selector, value):
    request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {
            "script": """
            const element = document.querySelector(arguments[0]);
            if (!element) throw new Error('missing field: ' + arguments[0]);
            element.value = arguments[1];
            element.dispatchEvent(new Event('input', { bubbles: true }));
            element.dispatchEvent(new Event('change', { bubbles: true }));
            """,
            "args": [selector, value],
        },
        timeout=10,
    )


def set_select(port, session, name, value):
    request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {
            "script": """
            const select = document.querySelector('select[name="' + arguments[0] + '"]');
            if (!select) throw new Error('missing select: ' + arguments[0]);
            select.value = arguments[1];
            select.dispatchEvent(new Event('change', { bubbles: true }));
            """,
            "args": [name, value],
        },
        timeout=10,
    )


def navigate(port, session, path):
    request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {"script": "location.href = arguments[0];", "args": [path]},
        timeout=10,
    )


def screenshot(port, session, name):
    shot = request(port, "GET", f"/session/{session}/screenshot", timeout=30)["value"]
    os.makedirs(ARTIFACTS, exist_ok=True)
    path = os.path.join(ARTIFACTS, name)
    with open(path, "wb") as handle:
        handle.write(base64.b64decode(shot))
    print(f"screenshot: {path}")


def main() -> int:
    if not os.path.isfile(APP):
        print(f"desktop binary not found: {APP}", file=sys.stderr)
        return 1
    if not os.path.isfile(KEY):
        print(f"fixture key not found: {KEY}", file=sys.stderr)
        return 1
    driver = shutil.which(DRIVER) if os.sep not in DRIVER else DRIVER
    native = shutil.which(NATIVE) if NATIVE and os.sep not in NATIVE else NATIVE
    if not driver or not native:
        print("tauri-driver or WebKitWebDriver not found", file=sys.stderr)
        return 1
    root = tempfile.mkdtemp(prefix="aio-s12-")
    port = free_port()
    env = dict(
        os.environ,
        XDG_DATA_HOME=os.path.join(root, "data"),
        XDG_CACHE_HOME=os.path.join(root, "cache"),
        WEBKIT_DISABLE_COMPOSITING_MODE="1",
    )
    process = subprocess.Popen([driver, "--port", str(port), "--native-driver", native], env=env)
    session = None
    try:
        deadline = time.time() + TIMEOUT
        wait_for(port, deadline)
        caps = {"capabilities": {"alwaysMatch": {"browserName": "wry", "tauri:options": {"application": APP}}}}
        session = request(port, "POST", "/session", caps)["value"]["sessionId"]
        wait_for_text(port, session, "Applications")
        click_text(port, session, "Repositories")
        wait_for_text(port, session, "No sources configured")
        set_select(port, session, "kind", "apt")
        time.sleep(0.3)
        public_key = open(KEY).read()
        set_value(port, session, "input[name=label]", "Debian fixture")
        set_value(port, session, "input[name=base_url]", BASE)
        set_value(port, session, "input[name=suite]", "trixie")
        set_value(port, session, "input[name=components]", "main")
        set_value(port, session, "input[name=architectures]", "amd64")
        set_select(port, session, "scheme", "pinned")
        set_value(port, session, "input[name=key_id]", "fixture")
        set_value(port, session, "textarea[name=public_key]", public_key)
        request(
            port,
            "POST",
            f"/session/{session}/execute/sync",
            {"script": "document.querySelector('input[name=enabled]').click();", "args": []},
        )
        click_text(port, session, "Review source")
        wait_for_reloaded_text(port, session, "Review the plan")
        wait_for_text(port, session, "Create a Debian APT source definition")
        screenshot(port, session, "apt-source-review.png")
        click_text(port, session, "Apply source change")
        wait_for_reloaded_text(port, session, "Source updated", timeout=120)
        click_text(port, session, "Open repositories")
        wait_for_text(port, session, "Debian fixture")
        screenshot(port, session, "apt-source-saved.png")
        if os.environ.get("AIO_S12_SOURCE_ONLY") == "1":
            print("APT_SOURCE_UI_PASS")
            return 0

        click_text(port, session, "Refresh catalog")
        wait_for_reloaded_text(port, session, "Review the plan", timeout=120)
        click_text(port, session, "Confirm")
        wait_for_reloaded_text(port, session, "Catalog refreshed", timeout=120)
        navigate(port, session, "/")
        wait_for_text(port, session, "desk-clock", timeout=120)
        screenshot(port, session, "apt-catalog.png")
        click_css(port, session, 'form[action="/install-plans"] button')
        wait_for_reloaded_text(port, session, "Debian details", timeout=120)
        wait_for_text(port, session, "Signed Debian suite")
        screenshot(port, session, "apt-review.png")
        click_exact(port, session, "Install")
        wait_for_reloaded_text(port, session, "is ready in the library", timeout=240)
        screenshot(port, session, "apt-installed.png")
        click_exact(port, session, "Open")
        time.sleep(5)
        screenshot(port, session, "apt-launch.png")
        os.makedirs(ARTIFACTS, exist_ok=True)
        subprocess.run(
            ["spectacle", "-b", "-n", "-o", os.path.join(ARTIFACTS, "apt-launch-desktop.png")],
            check=False,
            capture_output=True,
        )
        # Close the guest window through its own container, then remove.
        subprocess.run(["pkill", "-f", "desk-clock"], check=False)
        time.sleep(1)
        subprocess.run(
            ["sh", "-c", "podman ps -q --filter label=io.aiopac.manager=aio-pac-manager | xargs -r podman stop"],
            check=False,
        )
        navigate(port, session, "/installed")
        wait_for_text(port, session, "desk-clock", timeout=60)
        click_text(port, session, "Remove…")
        wait_for_reloaded_text(port, session, "Review the plan", timeout=60)
        click_exact(port, session, "Remove")
        wait_for_reloaded_text(port, session, "Removed", timeout=120)
        screenshot(port, session, "apt-removed.png")
        print("APT_UI_PASS")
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
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:  # noqa: BLE001
        print(f"APT_UI_FAIL: {error}", file=sys.stderr)
        sys.exit(1)
