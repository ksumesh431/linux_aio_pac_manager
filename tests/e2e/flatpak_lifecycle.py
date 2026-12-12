#!/usr/bin/env python3
"""Feature-enabled native Flatpak journey.

Prepare an isolated root whose `flatpak` user installation already contains the
signed fixture remotes and runtimes, then run:

    AIO_E2E_XDG_ROOT=/tmp/aio-s10/uie2e \
    AIO_FLATPAK_REMOTE=fixture \
    AIO_FLATPAK_REF=app/org.example.Clock/x86_64/master \
    python3 tests/e2e/flatpak_lifecycle.py

The manager source row is seeded after the desktop shell has migrated its
database so this script exercises the real catalog, review, launch and removal
UI without a test-only route.
"""

import base64
import json
import secrets
import os
import shutil
import socket
import sqlite3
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
REMOTE = os.environ.get("AIO_FLATPAK_REMOTE", "fixture")
REFERENCE = os.environ.get("AIO_FLATPAK_REF", "app/org.example.Clock/x86_64/master")
RUNTIME = os.environ.get("AIO_FLATPAK_RUNTIME", "runtime/org.example.Platform/x86_64/master")
MENU_ENTRY = os.environ.get("AIO_FLATPAK_MENU_ENTRY", "org.example.GtkClock.desktop")
REPO_URL = os.environ.get("AIO_FLATPAK_REPO_URL", "file:///tmp/aio-s10/fixture/repo/")
GPG_KEY = os.environ.get("AIO_FLATPAK_GPG_KEY", "/tmp/aio-s10/fixture/public.asc")

MANAGER_DATA = os.path.join(XDG_ROOT or "", "data", "com.kp.aiopacmanager")
DATABASE = os.path.join(MANAGER_DATA, "aio-pac-manager.sqlite")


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


def execute(port, session, script, args=None):
    return request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {"script": script, "args": args or []},
        timeout=10,
    )["value"]


def body_text(port, session):
    return execute(port, session, "return document.body ? document.body.innerText : '';") or ""


def wait_for_text(port, session, expected, end):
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


def reload(port, session):
    execute(port, session, "location.reload();")
    time.sleep(0.5)


def wait_for_reloaded_text(port, session, expected, end):
    last = ""
    while time.time() < end:
        reload(port, session)
        try:
            last = body_text(port, session)
            if expected in last:
                return
        except (RuntimeError, urllib.error.HTTPError):
            pass
        time.sleep(0.5)
    raise RuntimeError(f"body never contained {expected!r} after reload: {last}")


def click_button(port, session, label, exact=True):
    script = """
    const label = arguments[0];
    const exact = arguments[1];
    const button = [...document.querySelectorAll('button')].find((candidate) => {
      const text = candidate.textContent.trim();
      return exact ? text === label : text.includes(label);
    });
    if (!button) throw new Error('button not found: ' + label);
    button.click();
    return true;
    """
    execute(port, session, script, [label, exact])


def save_screenshot(port, session, name):
    if os.environ.get("AIO_E2E_SKIP_SCREENSHOTS") == "1":
        return
    shot = request(port, "GET", f"/session/{session}/screenshot", timeout=120)["value"]
    path = os.path.join(ARTIFACTS, name)
    with open(path, "wb") as handle:
        handle.write(base64.b64decode(shot))
    print(f"screenshot: {path}")


def seed_source():
    key = base64.b64encode(open(GPG_KEY, "rb").read()).decode()
    config = json.dumps({"schema": 1, "base_url": REPO_URL, "remote": REMOTE, "options": {}})
    verification = json.dumps(
        {"scheme": "gpg", "key_id": "fixture", "public_key": key, "fingerprint": "fixture"}
    )
    with sqlite3.connect(DATABASE) as connection:
        connection.execute("DELETE FROM sources WHERE kind = 'flatpak'")
        connection.execute(
            """
            INSERT INTO sources
              (public_key, kind, profile, label, endpoint_key, config_json, revision,
               enabled, trust, verification_json, managed, locally_edited, created_at, updated_at)
            VALUES (?, 'flatpak', 'user-remote', 'Fixture Flatpak', ?, ?, 1, 1, 'gpg', ?, 1, 0,
                    datetime('now'), datetime('now'))
            """,
            (secrets.token_hex(16), f"ui-endpoint-{secrets.token_hex(8)}", config, verification),
        )


def flatpak_env():
    return dict(
        os.environ,
        XDG_DATA_HOME=os.path.join(XDG_ROOT, "data"),
        XDG_CONFIG_HOME=os.path.join(XDG_ROOT, "config"),
        XDG_CACHE_HOME=os.path.join(XDG_ROOT, "cache"),
    )


def flatpak(*args):
    return subprocess.run(["flatpak", "--user", *args], env=flatpak_env(), capture_output=True, text=True)


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def main() -> int:
    if not XDG_ROOT:
        print("AIO_E2E_XDG_ROOT is required", file=sys.stderr)
        return 1
    if not os.path.isfile(APP):
        print(f"desktop binary not found: {APP}", file=sys.stderr)
        return 1
    driver = shutil.which(DRIVER) if os.sep not in DRIVER else DRIVER
    native = shutil.which(NATIVE) if NATIVE and os.sep not in NATIVE else NATIVE
    if not driver or not native:
        print("tauri-driver or WebKitWebDriver is missing", file=sys.stderr)
        return 1
    os.makedirs(ARTIFACTS, exist_ok=True)
    os.makedirs(os.path.dirname(DATABASE), exist_ok=True)
    flatpak("uninstall", "-y", REFERENCE)
    port = free_port()
    env = dict(
        os.environ,
        XDG_DATA_HOME=os.path.join(XDG_ROOT, "data"),
        XDG_CACHE_HOME=os.path.join(XDG_ROOT, "cache"),
        WEBKIT_DISABLE_COMPOSITING_MODE="1",
    )
    env.update(
        {
            "PKG_CONFIG_PATH": "/tmp/aio-s10/pc",
            "LIBRARY_PATH": "/tmp/aio-s10/root/usr/lib/x86_64-linux-gnu",
            "LD_LIBRARY_PATH": "/tmp/aio-s10/root/usr/lib/x86_64-linux-gnu",
        }
    )
    args = [driver, "--port", str(port), "--native-driver", native]
    process = subprocess.Popen(args, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    session = None
    try:
        deadline = time.time() + TIMEOUT
        wait_for(port, deadline)
        caps = {"capabilities": {"alwaysMatch": {"browserName": "wry", "tauri:options": {"application": APP}}}}
        session = request(port, "POST", "/session", caps)["value"]["sessionId"]
        wait_for_text(port, session, "Applications", deadline)

        seed_source()
        execute(port, session, "location.href = '/';")
        time.sleep(1.0)
        wait_for_reloaded_text(port, session, "Flatpak applications", deadline)
        wait_for_text(port, session, "Clock", deadline)
        save_screenshot(port, session, "flatpak-catalog.png")

        execute(
            port,
            session,
            """
            const reference = arguments[0];
            const row = [...document.querySelectorAll('li')].find((candidate) =>
              candidate.innerText.includes(reference)
            );
            if (!row) throw new Error('flatpak offer missing: ' + reference);
            const button = row.querySelector('button');
            if (!button) throw new Error('flatpak install button missing');
            button.click();
            return true;
            """,
            [REFERENCE],
        )
        time.sleep(2.0)
        wait_for_reloaded_text(port, session, "Review the plan", deadline)
        wait_for_text(port, session, REFERENCE, deadline)
        save_screenshot(port, session, "flatpak-review.png")

        click_button(port, session, "Install", exact=True)
        time.sleep(2.0)
        wait_for_reloaded_text(port, session, "is ready in the library.", deadline)
        save_screenshot(port, session, "flatpak-installed.png")
        require(
            flatpak("list", "--app", "--columns=ref").stdout.strip() == REFERENCE.removeprefix("app/"),
            "the exact user app ref was not installed",
        )
        require(
            flatpak("list", "--runtime", "--columns=ref").stdout.find(RUNTIME.removeprefix("runtime/")) >= 0,
            "the shared runtime is missing",
        )
        menu_entry = os.path.join(XDG_ROOT, "data", "flatpak", "exports", "share", "applications", MENU_ENTRY)
        require(os.path.islink(menu_entry), "the native Flatpak menu entry is missing")
        require(
            len([name for name in os.listdir(os.path.dirname(menu_entry)) if name.endswith(".desktop")]) == 1,
            "more than one menu entry was exported",
        )

        click_button(port, session, "Open", exact=True)
        time.sleep(9.5)

        execute(port, session, "location.href = '/installed';")
        time.sleep(0.8)
        wait_for_text(port, session, "Installed", deadline)
        wait_for_text(port, session, "Clock", deadline)
        save_screenshot(port, session, "flatpak-library.png")

        click_button(port, session, "Remove…", exact=True)
        time.sleep(2.0)
        wait_for_reloaded_text(port, session, "Review the plan", deadline)
        save_screenshot(port, session, "flatpak-removal-review.png")
        click_button(port, session, "Remove", exact=True)
        time.sleep(2.0)
        wait_for_reloaded_text(port, session, "The manager-owned copy and its launcher were removed", deadline)
        save_screenshot(port, session, "flatpak-removed.png")

        require(
            flatpak("list", "--app", "--columns=ref").stdout.strip() == "",
            "the app ref survived removal",
        )
        require(
            flatpak("list", "--runtime", "--columns=ref").stdout.find(RUNTIME.removeprefix("runtime/")) >= 0,
            "the shared runtime was removed",
        )
        require(not os.path.lexists(menu_entry), "the native Flatpak menu entry survived removal")
        print("FLATPAK_UI_PASS")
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
    sys.exit(main())
