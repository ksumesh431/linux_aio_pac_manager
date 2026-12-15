#!/usr/bin/env python3
"""Native Flatpak intake journeys: .flatpak bundle, .flatpakref and .flatpakrepo.

Run on an X11 session with a built candidate. The file is chosen through the
real GTK picker; the rest of the flow uses the normal intake/review/install UI.
"""

import os
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import flatpak_lifecycle as fl  # noqa: E402

MODE = os.environ.get("AIO_FLATPAK_MODE", "bundle")
FILE = os.environ.get("AIO_FLATPAK_FILE")
TIMEOUT = float(os.environ.get("AIO_E2E_TIMEOUT", "120"))
APP = os.environ.get("AIO_DESKTOP_BIN", "/usr/bin/aio-pac-manager")
DRIVER = os.environ.get("TAURI_DRIVER", "tauri-driver")
NATIVE = os.environ.get("WEBKIT_WEBDRIVER", "/usr/bin/WebKitWebDriver")


def run(*argv):
    return subprocess.check_output(argv, text=True).strip()


def windows():
    return [line.split(None, 7) for line in run("wmctrl", "-lG").splitlines()]


def wait_for(predicate, seconds=20):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = predicate()
        if value:
            return value
        time.sleep(0.1)
    raise AssertionError(f"timed out waiting for {predicate}")


def choose(port, session, path):
    fl.execute(port, session, "location.href = '/';")
    fl.wait_for_text(port, session, "Open package…", time.time() + 30)
    existing = {row[0] for row in windows()}
    fl.click_button(port, session, "Open package…", exact=True)
    dialog = wait_for(lambda: next((row for row in windows() if row[0] not in existing), None))
    run("wmctrl", "-ia", dialog[0])
    wait_for(lambda: int(run("xdotool", "getactivewindow")) == int(dialog[0], 16))
    time.sleep(0.6)
    run("xdotool", "key", "ctrl+l")
    time.sleep(0.4)
    run("xdotool", "type", "--clearmodifiers", "--delay", "12", str(path))
    time.sleep(0.5)
    run("xdotool", "key", "Return")
    fl.wait_for_text(port, session, "Inspect files", time.time() + 40)


def start_driver(root):
    port = fl.free_port()
    env = dict(
        os.environ,
        XDG_DATA_HOME=os.path.join(root, "data"),
        XDG_CONFIG_HOME=os.path.join(root, "config"),
        XDG_CACHE_HOME=os.path.join(root, "cache"),
        WEBKIT_DISABLE_COMPOSITING_MODE="1",
    )
    process = subprocess.Popen([DRIVER, "--port", str(port), "--native-driver", NATIVE], env=env)
    session = None
    try:
        fl.wait_for(port, time.time() + 30)
        caps = {"capabilities": {"alwaysMatch": {"browserName": "wry", "tauri:options": {"application": APP}}}}
        session = fl.request(port, "POST", "/session", caps)["value"]["sessionId"]
        fl.wait_for_text(port, session, "Applications", time.time() + 60)
        return process, port, session
    except Exception:
        fl.request(port, "DELETE", f"/session/{session}", timeout=10) if session else None
        process.terminate()
        raise


def install_from_catalog(port, session):
    fl.execute(port, session, "location.href = '/';")
    fl.wait_for_text(port, session, "Flatpak applications", time.time() + 60)
    fl.execute(
        port,
        session,
        """
        const row = [...document.querySelectorAll('li')].find((item) => item.querySelector('button'));
        if (!row) throw new Error('no Flatpak offer');
        row.querySelector('button').click();
        return true;
        """,
    )
    fl.wait_for_reloaded_text(port, session, "Review the plan", time.time() + 60)
    fl.click_button(port, session, "Install", exact=True)
    fl.wait_for_reloaded_text(port, session, "is ready in the library", time.time() + 90)


def remove_app(port, session, key):
    manager = os.path.join(fl.XDG_ROOT, "data", "com.kp.aiopacmanager")
    app_dir = os.path.join(manager, "apps", key)
    fl.execute(port, session, "location.href = '/installed';")
    fl.wait_for_text(port, session, "Remove…", time.time() + 40)
    fl.click_button(port, session, "Remove…", exact=True)
    fl.wait_for_reloaded_text(port, session, "Review the plan", time.time() + 40)
    fl.click_button(port, session, "Remove", exact=True)
    fl.wait_for_reloaded_text(port, session, "removed", time.time() + 60)
    assert not os.path.exists(app_dir), "manager-owned app dir survived removal"


def main() -> int:
    if not FILE or not os.path.isfile(FILE):
        print(f"missing Flatpak file: {FILE}", file=sys.stderr)
        return 1
    root = tempfile.mkdtemp(prefix=f"aio-flatpak-{MODE}-")
    os.environ["AIO_E2E_XDG_ROOT"] = root
    fl.XDG_ROOT = root
    fl.MANAGER_DATA = os.path.join(root, "data", "com.kp.aiopacmanager")
    fl.DATABASE = os.path.join(fl.MANAGER_DATA, "aio-pac-manager.sqlite")
    fl.APPLICATIONS = os.path.join(root, "data", "applications")
    os.environ["XDG_DATA_HOME"] = os.path.join(root, "data")
    os.environ["XDG_CONFIG_HOME"] = os.path.join(root, "config")
    os.environ["XDG_CACHE_HOME"] = os.path.join(root, "cache")
    for path in (os.environ["XDG_DATA_HOME"], os.environ["XDG_CONFIG_HOME"], os.environ["XDG_CACHE_HOME"]):
        os.makedirs(path, exist_ok=True)
    if os.environ.get("AIO_FLATPAK_PREINSTALL_RUNTIME") == "1":
        fl.flatpak("remote-add", "--if-not-exists", f"--gpg-import={os.environ['AIO_FLATPAK_GPG_KEY']}", "fixture", os.environ["AIO_FLATPAK_REPO_URL"])
        fl.flatpak("install", "-y", "--noninteractive", "fixture", os.environ["AIO_FLATPAK_RUNTIME"])
    process = port = session = None
    try:
        process, port, session = start_driver(root)
        choose(port, session, FILE)
        if MODE == "bundle":
            fl.click_button(port, session, "Review install…", exact=False)
            fl.wait_for_reloaded_text(port, session, "Review the plan", time.time() + 60)
            fl.click_button(port, session, "Install", exact=True)
            fl.wait_for_reloaded_text(port, session, "is ready in the library", time.time() + 90)
            print("FLATPAK_BUNDLE_PASS", flush=True)
        else:
            fl.click_button(port, session, "Review remote…", exact=False)
            fl.wait_for_reloaded_text(port, session, "Review the plan", time.time() + 60)
            fl.click_button(port, session, "Confirm")
            fl.wait_for_reloaded_text(port, session, "Source updated", time.time() + 90)
            install_from_catalog(port, session)
            print("FLATPAK_REF_PASS" if MODE == "ref" else "FLATPAK_REPO_PASS", flush=True)
        import sqlite3
        with sqlite3.connect(fl.DATABASE) as connection:
            key, = connection.execute("SELECT public_key FROM installations WHERE state = 'installed' ORDER BY id DESC LIMIT 1").fetchone()
        remove_app(port, session, key)
        with sqlite3.connect(fl.DATABASE) as connection:
            assert connection.execute("SELECT state FROM installations WHERE public_key = ?", (key,)).fetchone() == ("removed",)
        print(f"FLATPAK_{MODE.upper()}_REMOVAL_PASS", flush=True)
        return 0
    finally:
        if process is not None:
            try:
                fl.request(port, "DELETE", f"/session/{session}", timeout=10)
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
