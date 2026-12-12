#!/usr/bin/env python3
"""Native desktop smoke test over the standard WebDriver protocol.

Requires `tauri-driver` and a WebKitGTK WebDriver binary. Point the script at them
with `TAURI_DRIVER` / `WEBKIT_WEBDRIVER`; when unset, both are resolved from PATH.
The app binary defaults to `target/debug/desktop` and can be overridden with
`AIO_DESKTOP_BIN`.

Run `npm run test:desktop` after building the assets and the desktop binary.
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
ARTIFACTS = os.path.join(ROOT, "target", "e2e")
TIMEOUT = float(os.environ.get("AIO_E2E_TIMEOUT", "60"))


def free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def request(port: int, method: str, path: str, body=None, timeout=30):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(
        f"http://127.0.0.1:{port}{path}",
        data=data,
        method=method,
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=timeout) as response:
        return json.loads(response.read())


def wait_for(port: int, deadline: float):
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


def element_text(port, session, element):
    return request(port, "GET", f"/session/{session}/element/{element}/text", timeout=10)["value"]


def wait_for_heading(port, session, expected, deadline):
    while time.time() < deadline:
        try:
            heading = find_element(port, session, "h1", deadline)
            text = element_text(port, session, heading)
            if text == expected:
                return text
        except (RuntimeError, urllib.error.HTTPError):
            pass
        time.sleep(0.2)
    raise RuntimeError(f"heading never became {expected!r}")


def save_screenshot(port, session, name):
    shot = request(port, "GET", f"/session/{session}/screenshot", timeout=30)["value"]
    path = os.path.join(ARTIFACTS, name)
    with open(path, "wb") as handle:
        handle.write(base64.b64decode(shot))
    print(f"screenshot: {path}")


def main() -> int:
    if not os.path.isfile(APP):
        print(f"desktop binary not found: {APP}", file=sys.stderr)
        return 1
    driver = shutil.which(DRIVER) if os.sep not in DRIVER else DRIVER
    if not driver:
        print(f"tauri-driver not found: {DRIVER}", file=sys.stderr)
        return 1
    native = shutil.which(NATIVE) if NATIVE and os.sep not in NATIVE else NATIVE
    if not native:
        print("WebKitWebDriver not found; set WEBKIT_WEBDRIVER", file=sys.stderr)
        return 1

    root = tempfile.mkdtemp(prefix="aio-e2e-")
    os.makedirs(ARTIFACTS, exist_ok=True)
    port = free_port()
    env = dict(
        os.environ,
        XDG_DATA_HOME=os.path.join(root, "data"),
        XDG_CACHE_HOME=os.path.join(root, "cache"),
        WEBKIT_DISABLE_COMPOSITING_MODE="1",
    )
    args = [driver, "--port", str(port), "--native-driver", native]
    process = subprocess.Popen(args, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    session = None
    try:
        deadline = time.time() + TIMEOUT
        wait_for(port, deadline)
        caps = {
            "capabilities": {
                "alwaysMatch": {
                    "browserName": "wry",
                    "tauri:options": {"application": APP},
                }
            }
        }
        session = request(port, "POST", "/session", caps)["value"]["sessionId"]

        heading = find_element(port, session, "h1", deadline)
        text = element_text(port, session, heading)
        if text != "Applications":
            raise AssertionError(f"unexpected heading: {text!r}")

        body = find_element(port, session, "body", deadline)
        body_text = element_text(port, session, body)
        if "Preview mode." in body_text:
            raise AssertionError("desktop shell rendered the browser preview banner")
        if "Add a package" not in body_text:
            raise AssertionError("the desktop shell did not expose the intake entry point")

        save_screenshot(port, session, "desktop-shell.png")

        request(
            port,
            "POST",
            f"/session/{session}/execute/sync",
            {"script": "document.querySelector('a[href=\"/installed\"]').click();", "args": []},
        )
        installed_heading = wait_for_heading(port, session, "Installed", deadline)
        installed_body = element_text(port, session, find_element(port, session, "body", deadline))
        if "Nothing installed yet" not in installed_body:
            raise AssertionError("the empty Installed page did not render")
        save_screenshot(port, session, "desktop-installed.png")

        request(
            port,
            "POST",
            f"/session/{session}/execute/sync",
            {"script": "document.querySelector('a[href=\"/repositories\"]').click();", "args": []},
        )
        repositories_heading = wait_for_heading(port, session, "Repositories", deadline)
        repositories_body = element_text(port, session, find_element(port, session, "body", deadline))
        if "No sources configured" not in repositories_body:
            raise AssertionError("the empty Repositories page did not render")
        save_screenshot(port, session, "desktop-repositories.png")

        request(
            port,
            "POST",
            f"/session/{session}/execute/sync",
            {"script": "document.querySelector('a[href=\"/activity\"]').click();", "args": []},
        )
        activity_heading = wait_for_heading(port, session, "Activity", deadline)
        activity_body = element_text(port, session, find_element(port, session, "body", deadline))
        if "No activity yet" not in activity_body:
            raise AssertionError("the empty Activity page did not render")
        save_screenshot(port, session, "desktop-activity.png")

        print(f"heading: {text}")
        print(f"installed heading: {installed_heading}")
        print(f"repositories heading: {repositories_heading}")
        print(f"activity heading: {activity_heading}")
        print("DESKTOP_SMOKE_PASS")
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
    except Exception as error:  # noqa: BLE001 - report the actual smoke failure
        print(f"DESKTOP_SMOKE_FAIL: {error}", file=sys.stderr)
        sys.exit(1)
