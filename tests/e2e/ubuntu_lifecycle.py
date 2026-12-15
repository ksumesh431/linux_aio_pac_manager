#!/usr/bin/env python3
"""Native Ubuntu APT source -> exact offer -> launch -> removal journey.

    AIO_S13_KEY=/tmp/aio-s13/ubuntu/ubuntu-public.asc \
    AIO_S13_BASE=https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/ubuntu-fixture/repo/ \
    python3 tests/e2e/ubuntu_lifecycle.py

Set AIO_S13_SOURCE_ONLY=1 to stop after the reviewed source is saved.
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
ARTIFACTS = os.path.join(ROOT, "target", "e2e", "s13")
TIMEOUT = float(os.environ.get("AIO_E2E_TIMEOUT", "60"))
BASE = os.environ.get(
    "AIO_S13_BASE", "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/ubuntu-fixture/repo/"
)
KEY = os.environ.get("AIO_S13_KEY", "/tmp/aio-s13/ubuntu/ubuntu-public.asc")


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
    time.sleep(0.8)
    end = time.time() + timeout
    last = ""
    # Give Inertia navigation and the queued operation time to render before
    # reloading; an early reload aborts the POST response and leaves the UI on
    # the review page even when the operation completed server-side.
    poll_until = time.time() + min(30.0, timeout)
    while time.time() < end:
        try:
            last = body_text(port, session)
            if expected in last:
                return
        except (RuntimeError, urllib.error.HTTPError):
            pass
        if time.time() < poll_until:
            time.sleep(0.4)
            continue
        try:
            request(port, "POST", f"/session/{session}/execute/sync", {"script": "location.reload();", "args": []})
        except (RuntimeError, urllib.error.HTTPError):
            pass
        time.sleep(1.0)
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
    root = tempfile.mkdtemp(prefix="aio-s13-")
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
        set_select(port, session, "profile", "ubuntu")
        time.sleep(0.3)
        public_key = open(KEY).read()
        set_value(port, session, "input[name=label]", "Ubuntu fixture")
        set_value(port, session, "input[name=base_url]", BASE)
        set_value(port, session, "input[name=suite]", "noble")
        set_value(port, session, "input[name=components]", "main")
        set_value(port, session, "input[name=architectures]", "amd64")
        set_select(port, session, "scheme", "pinned")
        set_value(port, session, "input[name=key_id]", "ubuntu-fixture")
        set_value(port, session, "textarea[name=public_key]", public_key)
        request(
            port,
            "POST",
            f"/session/{session}/execute/sync",
            {"script": "document.querySelector('input[name=enabled]').click();", "args": []},
        )
        click_text(port, session, "Review source")
        wait_for_reloaded_text(port, session, "Review the plan")
        wait_for_text(port, session, "Create an Ubuntu APT source definition")
        screenshot(port, session, "ubuntu-source-review.png")
        click_text(port, session, "Apply source change")
        wait_for_reloaded_text(port, session, "Source updated", timeout=120)
        click_text(port, session, "Open repositories")
        wait_for_text(port, session, "Ubuntu fixture")
        screenshot(port, session, "ubuntu-source-saved.png")
        if os.environ.get("AIO_S13_SOURCE_ONLY") == "1":
            print("UBUNTU_SOURCE_UI_PASS")
            return 0

        click_text(port, session, "Refresh catalog")
        wait_for_reloaded_text(port, session, "Review the plan", timeout=120)
        click_text(port, session, "Confirm")
        wait_for_reloaded_text(port, session, "Catalog refreshed", timeout=120)
        navigate(port, session, "/")
        wait_for_text(port, session, "desk-clock", timeout=120)
        screenshot(port, session, "ubuntu-catalog.png")
        time.sleep(1.5)
        click_css(port, session, 'form[action="/install-plans"] button')
        wait_for_reloaded_text(port, session, "Package details", timeout=120)
        wait_for_text(port, session, "ubuntu:noble:amd64")
        wait_for_text(port, session, "Signed APT suite")
        screenshot(port, session, "ubuntu-review.png")
        click_exact(port, session, "Install")
        wait_for_reloaded_text(port, session, "is ready in the library", timeout=300)
        screenshot(port, session, "ubuntu-installed.png")
        click_exact(port, session, "Open")
        time.sleep(5)
        screenshot(port, session, "ubuntu-launch.png")
        os.makedirs(ARTIFACTS, exist_ok=True)
        subprocess.run(
            ["spectacle", "-b", "-n", "-o", os.path.join(ARTIFACTS, "ubuntu-launch-desktop.png")],
            check=False,
            capture_output=True,
        )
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
        screenshot(port, session, "ubuntu-removed.png")
        print("UBUNTU_UI_PASS")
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
    sys.exit(main())
