#!/usr/bin/env python3
"""Native cross-source grouping and exact-source action journey for S19.

    AIO_S19_DEBIAN_KEY=/tmp/aio-s13/debian-branch-public.asc \
    AIO_S19_UBUNTU_KEY=/tmp/aio-s13/ubuntu/ubuntu-public.asc \
    python3 tests/e2e/catalog_grouping.py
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
ARTIFACTS = os.path.join(ROOT, "target", "e2e", "s19")
TIMEOUT = float(os.environ.get("AIO_E2E_TIMEOUT", "60"))
DEBIAN_BASE = "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/debian-fixture/repo/"
UBUNTU_BASE = "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/ubuntu-fixture/repo/"
DEBIAN_KEY = os.environ.get("AIO_S19_DEBIAN_KEY", "/tmp/aio-s13/debian-branch-public.asc")
UBUNTU_KEY = os.environ.get("AIO_S19_UBUNTU_KEY", "/tmp/aio-s13/ubuntu/ubuntu-public.asc")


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


def wait_for_reloaded_text(port, session, expected, timeout=120):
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


def click_text(port, session, text, timeout=20):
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


def add_source(port, session, profile, label, base, suite, key_id, key_path):
    click_text(port, session, "Repositories")
    wait_for_text(port, session, "Add a source")
    set_select(port, session, "kind", "apt")
    time.sleep(0.3)
    set_select(port, session, "profile", profile)
    time.sleep(0.3)
    set_value(port, session, "input[name=label]", label)
    set_value(port, session, "input[name=base_url]", base)
    set_value(port, session, "input[name=suite]", suite)
    set_value(port, session, "input[name=components]", "main")
    set_value(port, session, "input[name=architectures]", "amd64")
    set_select(port, session, "scheme", "pinned")
    set_value(port, session, "input[name=key_id]", key_id)
    set_value(port, session, "textarea[name=public_key]", open(key_path).read())
    request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {"script": "document.querySelector('input[name=enabled]').click();", "args": []},
    )
    click_text(port, session, "Review source")
    wait_for_reloaded_text(port, session, "Review the plan")
    click_text(port, session, "Apply source change")
    wait_for_reloaded_text(port, session, "Source updated", timeout=120)
    click_text(port, session, "Open repositories")
    wait_for_text(port, session, "Add a source")
    wait_for_text(port, session, label)


def sync_source(port, session, label):
    # The refresh button is inside the source card; use the card scoped click.
    request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {
            "script": """
            const card = Array.from(document.querySelectorAll('li')).find(
                (element) => element.textContent.includes(arguments[0]) && element.querySelector('button')
            );
            if (!card) throw new Error('missing source card: ' + arguments[0]);
            const target = Array.from(card.querySelectorAll('button')).find(
                (element) => element.textContent.trim().startsWith('Refresh catalog')
            );
            if (!target) throw new Error('missing refresh control');
            target.click();
            """,
            "args": [label],
        },
        timeout=10,
    )
    wait_for_reloaded_text(port, session, "Review the plan", timeout=120)
    click_text(port, session, "Confirm")
    wait_for_reloaded_text(port, session, "Catalog refreshed", timeout=120)


def drag_debian_offer(port, session):
    result = request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {
            "script": """
            try {
                const row = Array.from(document.querySelectorAll('li[draggable="true"]')).find(
                    (element) => element.textContent.includes('Debian fixture')
                );
                if (!row) return 'missing Debian offer row';
                const form = row.querySelector('form[action="/install-plans"]');
                if (!form) return 'missing exact offer form';
                const payload = {
                    offerKey: form.querySelector('input[name=offer_key]').value,
                    generation: form.querySelector('input[name=generation]').value,
                    sourceRevision: form.querySelector('input[name=source_revision]').value,
                    sourceLabel: 'Debian fixture',
                    app_key: form.querySelector('input[name=app_key]').value,
                };
                const store = {};
                const start = new Event('dragstart', { bubbles: true });
                start.dataTransfer = {
                    effectAllowed: '',
                    setData: (type, value) => { store[type] = value; },
                };
                row.dispatchEvent(start);
                const drop = new Event('drop', { bubbles: true });
                drop.dataTransfer = {
                    types: ['application/x-aio-offer'],
                    getData: (type) => store[type] || '',
                };
                window.dispatchEvent(drop);
                return 'ok';
            } catch (error) {
                return String(error);
            }
            """,
            "args": [],
        },
        timeout=10,
    )
    wait_for_reloaded_text(port, session, "Package details", timeout=120)


def ensure_collapsed(port, session):
    for _ in range(4):
        if "Show 2 sources" in body_text(port, session):
            return
        try:
            click_text(port, session, "Hide sources", timeout=5)
        except RuntimeError:
            pass
        time.sleep(0.6)
    raise RuntimeError("the Desk Clock group never collapsed")


def ensure_expanded(port, session):
    for _ in range(4):
        if "Install from Debian fixture" in body_text(port, session):
            return
        try:
            click_text(port, session, "Show 2 sources", timeout=5)
        except RuntimeError:
            pass
        time.sleep(0.6)
    raise RuntimeError("the Desk Clock group never expanded")


def main() -> int:
    if not os.path.isfile(APP):
        print(f"desktop binary not found: {APP}", file=sys.stderr)
        return 1
    for key in (DEBIAN_KEY, UBUNTU_KEY):
        if not os.path.isfile(key):
            print(f"fixture key not found: {key}", file=sys.stderr)
            return 1
    driver = shutil.which(DRIVER) if os.sep not in DRIVER else DRIVER
    native = shutil.which(NATIVE) if NATIVE and os.sep not in NATIVE else NATIVE
    if not driver or not native:
        print("tauri-driver or WebKitWebDriver not found", file=sys.stderr)
        return 1
    root = tempfile.mkdtemp(prefix="aio-s19-")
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
        wait_for(port, time.time() + TIMEOUT)
        caps = {"capabilities": {"alwaysMatch": {"browserName": "wry", "tauri:options": {"application": APP}}}}
        session = request(port, "POST", "/session", caps)["value"]["sessionId"]
        wait_for_text(port, session, "Applications")

        add_source(port, session, "debian", "Debian fixture", DEBIAN_BASE, "trixie", "fixture", DEBIAN_KEY)
        sync_source(port, session, "Debian fixture")
        add_source(port, session, "ubuntu", "Ubuntu fixture", UBUNTU_BASE, "noble", "ubuntu-fixture", UBUNTU_KEY)
        sync_source(port, session, "Ubuntu fixture")

        navigate(port, session, "/")
        wait_for_text(port, session, "Desk Clock", timeout=120)
        wait_for_text(port, session, "2 sources")
        screenshot(port, session, "catalog-grouped.png")

        ensure_expanded(port, session)
        wait_for_text(port, session, "Install from Ubuntu fixture")
        screenshot(port, session, "catalog-expanded.png")

        ensure_collapsed(port, session)
        wait_for_text(port, session, "2 sources")
        set_value(port, session, "input[name=q]", "Desk Clock")
        click_text(port, session, "Search")
        wait_for_text(port, session, "Desk Clock")
        wait_for_text(port, session, "1 application")
        screenshot(port, session, "catalog-query.png")

        click_text(port, session, "Debian fixture")
        wait_for_text(port, session, "1 source")
        screenshot(port, session, "catalog-source-filter.png")
        if os.environ.get("AIO_S19_GROUP_ONLY") == "1":
            print("CATALOG_GROUPING_UI_PASS")
            return 0
        click_text(port, session, "All sources")
        wait_for_text(port, session, "2 sources")
        ensure_expanded(port, session)
        wait_for_text(port, session, "Install from Debian fixture")
        if os.environ.get("AIO_S19_SKIP_DRAG") == "1":
            click_text(port, session, "Install from Debian fixture")
            wait_for_reloaded_text(port, session, "Package details", timeout=120)
        else:
            drag_debian_offer(port, session)
        wait_for_text(port, session, "debian:trixie:amd64")
        screenshot(port, session, "catalog-drag-review.png")
        click_text(port, session, "Cancel operation")
        wait_for_text(port, session, "cancelled")

        navigate(port, session, "/")
        wait_for_text(port, session, "Desk Clock", timeout=120)
        ensure_expanded(port, session)
        click_text(port, session, "Install from Ubuntu fixture")
        wait_for_reloaded_text(port, session, "Package details", timeout=120)
        wait_for_text(port, session, "ubuntu:noble:amd64")
        screenshot(port, session, "catalog-exact-review.png")
        click_text(port, session, "Cancel operation")
        wait_for_text(port, session, "cancelled")

        navigate(port, session, "/")
        wait_for_text(port, session, "Desk Clock", timeout=120)
        request(
            port,
            "POST",
            f"/session/{session}/window/rect",
            {"width": 900, "height": 700},
            timeout=10,
        )
        time.sleep(0.4)
        wait_for_text(port, session, "Desk Clock")
        screenshot(port, session, "catalog-resized.png")
        print("CATALOG_GROUPING_UI_PASS")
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
    except Exception as error:  # noqa: BLE001 - report the actual UI failure
        print(f"CATALOG_GROUPING_UI_FAIL: {error}", file=sys.stderr)
        sys.exit(1)
