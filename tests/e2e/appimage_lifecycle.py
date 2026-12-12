#!/usr/bin/env python3
"""Native AppImage lifecycle check for an already installed lab copy.

Prepare the root with `cargo run --example s05_lab_install` (see that file),
then run:

    AIO_E2E_XDG_ROOT=/tmp/aio-s05/lab2 npm run test:desktop:appimage

Requires `tauri-driver` and a WebKitGTK WebDriver like the normal smoke test.
"""

import base64
import json
import os
import shutil
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
APP = os.environ.get("AIO_DESKTOP_BIN", os.path.join(ROOT, "target", "debug", "desktop"))
DRIVER = os.environ.get("TAURI_DRIVER", "tauri-driver")
NATIVE = os.environ.get("WEBKIT_WEBDRIVER")
ARTIFACTS = os.path.join(ROOT, "target", "e2e")
TIMEOUT = float(os.environ.get("AIO_E2E_TIMEOUT", "90"))
XDG_ROOT = os.environ.get("AIO_E2E_XDG_ROOT")

MANAGER_DATA = os.path.join(XDG_ROOT or "", "data", "com.kp.aiopacmanager")
APPLICATIONS = os.path.join(XDG_ROOT or "", "data", "applications")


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


def body_text(port, session, deadline) -> str:
    del deadline
    value = request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {"script": "return document.body ? document.body.innerText : '';", "args": []},
        timeout=10,
    )["value"]
    return value or ""


def wait_for_text(port, session, expected, _deadline=None):
    end = time.time() + 30
    last = ""
    while time.time() < end:
        try:
            last = body_text(port, session, end)
            if expected in last:
                return
        except (RuntimeError, urllib.error.HTTPError):
            pass
        time.sleep(0.2)
    raise RuntimeError(f"body never contained {expected!r}: {last}")


def reload(port, session):
    request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {"script": "location.reload();", "args": []},
        timeout=10,
    )


def wait_for_reloaded_text(port, session, expected, _deadline=None):
    time.sleep(1.5)
    end = time.time() + 30
    last = ""
    while time.time() < end:
        try:
            reload(port, session)
            time.sleep(0.4)
            last = body_text(port, session, end)
            if expected in last:
                return
        except (RuntimeError, urllib.error.HTTPError):
            pass
        time.sleep(0.6)
    raise RuntimeError(f"body never contained {expected!r} after reload: {last}")


def execute(port, session, script, args=None):
    return request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {"script": script, "args": args or []},
        timeout=10,
    )["value"]


def drag_to_remove(port, session, installation_key):
    find_element(port, session, f'[data-installation-key="{installation_key}"]', time.time() + 10)
    execute(
        port,
        session,
        """
        const row = document.querySelector(`[data-installation-key="${arguments[0]}"]`);
        if (!row) throw new Error('row missing');
        const rect = row.getBoundingClientRect();
        const x = rect.left + 40;
        const y = rect.top + 20;
        row.dispatchEvent(new PointerEvent('pointerdown', {
            bubbles: true, cancelable: true, clientX: x, clientY: y,
            button: 0, buttons: 1, pointerId: 1, pointerType: 'mouse', isPrimary: true,
        }));
        row.dispatchEvent(new PointerEvent('pointermove', {
            bubbles: true, cancelable: true, clientX: x + 20, clientY: y + 20,
            button: 0, buttons: 1, pointerId: 1, pointerType: 'mouse', isPrimary: true,
        }));
        """,
        [installation_key],
    )
    time.sleep(0.5)
    point = execute(
        port,
        session,
        """
        const target = document.querySelector('[data-removal-target]');
        if (!target) throw new Error('removal target missing');
        const rect = target.getBoundingClientRect();
        return [rect.left + rect.width / 2, rect.top + rect.height / 2];
        """,
    )
    execute(
        port,
        session,
        """
        const row = document.querySelector(`[data-installation-key="${arguments[0]}"]`);
        row.dispatchEvent(new PointerEvent('pointerup', {
            bubbles: true, cancelable: true, clientX: arguments[1], clientY: arguments[2],
            button: 0, buttons: 0, pointerId: 1, pointerType: 'mouse', isPrimary: true,
        }));
        """,
        [installation_key, point[0], point[1]],
    )


def click_text(port, session, text):
    script = """
    const text = arguments[0];
    const target = Array.from(document.querySelectorAll('button, a')).find(
        (element) => element.textContent.trim().startsWith(text)
    );
    if (!target) throw new Error('missing control: ' + text);
    target.click();
    """
    request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {"script": script, "args": [text]},
        timeout=10,
    )


def save_screenshot(port, session, name):
    shot = request(port, "GET", f"/session/{session}/screenshot", timeout=30)["value"]
    os.makedirs(ARTIFACTS, exist_ok=True)
    path = os.path.join(ARTIFACTS, name)
    with open(path, "wb") as handle:
        handle.write(base64.b64decode(shot))
    print(f"screenshot: {path}")


def installed_keys() -> list[str]:
    apps = os.path.join(MANAGER_DATA, "apps")
    return sorted(
        key
        for key in os.listdir(apps)
        if os.path.isfile(os.path.join(apps, key, "manifest.json"))
    )


def main() -> int:
    if not XDG_ROOT:
        print("set AIO_E2E_XDG_ROOT to a prepared lab root", file=sys.stderr)
        return 1
    if not os.path.isfile(APP):
        print(f"desktop binary not found: {APP}", file=sys.stderr)
        return 1
    driver = shutil.which(DRIVER) if os.sep not in DRIVER else DRIVER
    native = shutil.which(NATIVE) if NATIVE and os.sep not in NATIVE else NATIVE
    if not driver or not native:
        print("tauri-driver or WebKitWebDriver not found", file=sys.stderr)
        return 1

    keys = installed_keys()
    if not keys:
        print("no installed application in the prepared root", file=sys.stderr)
        return 1
    target_key = keys[0]
    other_keys = keys[1:]
    app_dir = os.path.join(MANAGER_DATA, "apps", target_key)
    marker = next(
        (
            os.path.join(root, name)
            for root, _dirs, files in os.walk(app_dir)
            for name in files
            if name == "gtk-launch-ran.txt"
        ),
        os.path.join(app_dir, "gtk-launch-ran.txt"),
    )
    for root, _dirs, files in os.walk(app_dir):
        for name in files:
            if name in ("gtk-launch-ran.txt", "gtk-document.txt"):
                os.remove(os.path.join(root, name))
    unowned = os.path.join(MANAGER_DATA, "apps", "f" * 32)
    os.makedirs(unowned, exist_ok=True)
    with open(os.path.join(unowned, "sentinel.txt"), "wb") as sentinel:
        sentinel.write(b"unowned")

    port = free_port()
    env = dict(
        os.environ,
        XDG_DATA_HOME=os.path.join(XDG_ROOT, "data"),
        XDG_CACHE_HOME=os.path.join(XDG_ROOT, "cache"),
        WEBKIT_DISABLE_COMPOSITING_MODE="1",
    )
    process = subprocess.Popen(
        [driver, "--port", str(port), "--native-driver", native],
        env=env,
    )
    session = None
    try:
        deadline = time.time() + TIMEOUT
        wait_for(port, deadline)
        caps = {"capabilities": {"alwaysMatch": {"browserName": "wry", "tauri:options": {"application": APP}}}}
        session = request(port, "POST", "/session", caps)["value"]["sessionId"]

        wait_for_text(port, session, "Applications", deadline)
        click_text(port, session, "Installed")
        wait_for_text(port, session, "ClockProbe", deadline)
        wait_for_text(port, session, "Open", deadline)
        wait_for_text(port, session, "Show in folder", deadline)
        wait_for_text(port, session, "Remove", deadline)
        save_screenshot(port, session, "appimage-installed.png")

        click_text(port, session, "Open")
        started = time.time() + 20
        while time.time() < started and not os.path.exists(marker):
            time.sleep(0.2)
        if not os.path.exists(marker):
            raise AssertionError("the installed application did not start from the manager")
        time.sleep(9)
        for root, _dirs, files in os.walk(app_dir):
            for name in files:
                if name in ("gtk-launch-ran.txt", "gtk-document.txt"):
                    os.remove(os.path.join(root, name))

        key = target_key
        click_text(port, session, "Check")
        wait_for_reloaded_text(port, session, "Check result")
        wait_for_text(port, session, "exact", time.time() + 5)
        save_screenshot(port, session, "appimage-check-review.png")
        click_text(port, session, "Confirm")
        wait_for_reloaded_text(port, session, "Check complete")
        save_screenshot(port, session, "appimage-check-complete.png")
        click_text(port, session, "Open library")
        wait_for_text(port, session, "Installed", time.time() + 5)

        drag_to_remove(port, session, key)
        wait_for_reloaded_text(port, session, "Review the plan")
        focused = execute(port, session, "return document.activeElement ? document.activeElement.textContent.trim() : '';")
        if focused != "Keep app":
            raise AssertionError(f"the safe action was not focused: {focused!r}")
        execute(port, session, "window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));")
        wait_for_text(port, session, "Installed", time.time() + 10)
        if not os.path.isdir(app_dir):
            raise AssertionError("Escape removed the application")

        drag_to_remove(port, session, key)
        wait_for_reloaded_text(port, session, "Review the plan")
        save_screenshot(port, session, "appimage-removal-review.png")
        click_text(port, session, "Remove")
        wait_for_reloaded_text(port, session, "Removed")
        focused = execute(port, session, "return document.activeElement ? document.activeElement.textContent.trim() : '';")
        if focused != "Open library":
            raise AssertionError(f"post-removal focus is not the library action: {focused!r}")
        save_screenshot(port, session, "appimage-removed.png")

        if os.path.isdir(app_dir):
            raise AssertionError("the managed copy survived removal")
        survivors = installed_keys()
        if survivors != other_keys:
            raise AssertionError(f"unrelated owned copies changed: {survivors!r} != {other_keys!r}")
        if len(os.listdir(APPLICATIONS)) < len(other_keys):
            raise AssertionError("an unrelated owned desktop export disappeared")
        with open(os.path.join(unowned, "sentinel.txt"), "rb") as sentinel:
            if sentinel.read() != b"unowned":
                raise AssertionError("the unowned lookalike changed")
        click_text(port, session, "Activity")
        wait_for_text(port, session, "succeeded", time.time() + 10)
        save_screenshot(port, session, "appimage-activity-history.png")
        print("APPIMAGE_LIFECYCLE_PASS")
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


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:  # noqa: BLE001 - report the actual lifecycle failure
        print(f"APPIMAGE_LIFECYCLE_FAIL: {error}", file=sys.stderr)
        sys.exit(1)
