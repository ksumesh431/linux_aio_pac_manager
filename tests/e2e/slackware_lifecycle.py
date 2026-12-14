#!/usr/bin/env python3
"""Native Slackware pkgtools source -> exact package offer -> launch -> removal journey."""

import os
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ubuntu_lifecycle as ui  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ui.APP = os.environ.get("AIO_DESKTOP_BIN", os.path.join(ROOT, "target", "debug", "desktop"))
ui.DRIVER = os.environ.get("TAURI_DRIVER", "tauri-driver")
ui.NATIVE = os.environ.get("WEBKIT_WEBDRIVER")
ui.ARTIFACTS = os.path.join(ROOT, "target", "e2e", "s17b")
ui.TIMEOUT = float(os.environ.get("AIO_E2E_TIMEOUT", "60"))
ui.BASE = os.environ.get(
    "AIO_S17B_BASE",
    "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/958ad6b3c7b1a04818d0ae4459cfe9b2c3aea971/clean/",
)
ui.KEY = os.environ.get("AIO_S17B_KEY", "/tmp/aio-s17b/out/slack-public.asc")
ui.CHECKSUMS = os.environ.get("AIO_S17B_CHECKSUMS", "/tmp/aio-s17b/out/clean-checksums.sha256")
ui.PACKAGES = os.environ.get("AIO_S17B_PACKAGES", "/tmp/aio-s17b/out/clean-packages.sha256")
_original_request = ui.request


def _patient_request(port, method, path, body=None, timeout=300):
    return _original_request(port, method, path, body=body, timeout=timeout)


ui.request = _patient_request


def click_offer(port, session, name):
    ui.request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {
            "script": """
            const items = Array.from(document.querySelectorAll('li'));
            const item = items.find(
                (element) => element.textContent.includes(arguments[0]) &&
                    element.querySelector('form[action="/install-plans"] button')
            );
            if (!item) throw new Error('missing offer: ' + arguments[0]);
            item.querySelector('form[action="/install-plans"] button').click();
            """,
            "args": [name],
        },
        timeout=30,
    )


def main() -> int:
    if not os.path.isfile(ui.APP):
        print(f"desktop binary not found: {ui.APP}", file=sys.stderr)
        return 1
    if not os.path.isfile(ui.KEY):
        print(f"fixture key not found: {ui.KEY}", file=sys.stderr)
        return 1
    if not os.path.isfile(ui.CHECKSUMS) or not os.path.isfile(ui.PACKAGES):
        print("fixture release pins not found", file=sys.stderr)
        return 1
    driver = shutil.which(ui.DRIVER) if os.sep not in ui.DRIVER else ui.DRIVER
    native = shutil.which(ui.NATIVE) if ui.NATIVE and os.sep not in ui.NATIVE else ui.NATIVE
    if not driver or not native:
        print("tauri-driver or WebKitWebDriver not found", file=sys.stderr)
        return 1
    root = tempfile.mkdtemp(prefix="aio-s17b-")
    port = ui.free_port()
    env = dict(
        os.environ,
        XDG_DATA_HOME=os.path.join(root, "data"),
        XDG_CACHE_HOME=os.path.join(root, "cache"),
        WEBKIT_DISABLE_COMPOSITING_MODE="1",
    )
    process = subprocess.Popen([driver, "--port", str(port), "--native-driver", native], env=env)
    session = None
    try:
        ui.wait_for(port, time.time() + ui.TIMEOUT)
        caps = {"capabilities": {"alwaysMatch": {"browserName": "wry", "tauri:options": {"application": ui.APP}}}}
        session = ui.request(port, "POST", "/session", caps)["value"]["sessionId"]
        ui.wait_for_text(port, session, "Applications")
        ui.click_text(port, session, "Repositories")
        ui.wait_for_text(port, session, "No sources configured")
        ui.set_select(port, session, "kind", "slackware")
        time.sleep(0.3)
        public_key = open(ui.KEY).read()
        checksums = open(ui.CHECKSUMS).read().strip()
        packages = open(ui.PACKAGES).read().strip()
        ui.set_value(port, session, "input[name=label]", "Slackware fixture")
        ui.set_value(port, session, "input[name=base_url]", ui.BASE)
        ui.set_value(port, session, "input[name=release]", "slackware64-15.0")
        ui.set_value(port, session, "input[name=architectures]", "x86_64")
        ui.set_select(port, session, "scheme", "pinned")
        ui.set_value(port, session, "input[name=key_id]", "slackware-fixture")
        ui.set_value(port, session, "input[name=repodata]", checksums)
        ui.set_value(port, session, "input[name=index_path]", packages)
        ui.set_value(port, session, "textarea[name=public_key]", public_key)
        ui.request(
            port,
            "POST",
            f"/session/{session}/execute/sync",
            {"script": "document.querySelector('input[name=enabled]').click();", "args": []},
        )
        ui.click_text(port, session, "Review source")
        ui.wait_for_reloaded_text(port, session, "Review the plan")
        ui.wait_for_text(port, session, "Create a Slackware release-tree source definition")
        ui.wait_for_text(port, session, "Slackware pkgtools has no dependency solver")
        ui.screenshot(port, session, "slack-source-review.png")
        ui.click_text(port, session, "Apply source change")
        ui.wait_for_reloaded_text(port, session, "Source updated", timeout=120)
        ui.click_text(port, session, "Open repositories")
        ui.wait_for_text(port, session, "Slackware fixture")
        ui.screenshot(port, session, "slack-source-saved.png")
        if os.environ.get("AIO_S17B_SOURCE_ONLY") == "1":
            print("SLACK_SOURCE_UI_PASS")
            return 0

        ui.click_text(port, session, "Refresh catalog")
        ui.wait_for_reloaded_text(port, session, "Review the plan", timeout=120)
        ui.click_text(port, session, "Confirm")
        ui.wait_for_reloaded_text(port, session, "Catalog refreshed", timeout=120)
        ui.navigate(port, session, "/")
        ui.wait_for_text(port, session, "desk-clock", timeout=120)
        ui.screenshot(port, session, "slack-catalog.png")
        if os.environ.get("AIO_S17B_QT") == "1":
            click_offer(port, session, "desk-clock-qt")
        else:
            ui.click_css(port, session, 'form[action="/install-plans"] button')
        ui.wait_for_reloaded_text(port, session, "Slackware pkgtools details", timeout=120)
        ui.wait_for_text(port, session, "slackware:15.0:x86_64")
        ui.wait_for_text(port, session, "Signed Slackware release tree")
        ui.wait_for_text(port, session, "desk-clock-qt-1.0-x86_64-1" if os.environ.get("AIO_S17B_QT") == "1" else "desk-clock-1.2-x86_64-2")
        ui.screenshot(port, session, "slack-review.png")
        ui.click_exact(port, session, "Install")
        ui.wait_for_reloaded_text(port, session, "is ready in the library", timeout=300)
        ui.screenshot(port, session, "slack-installed.png")
        ui.click_exact(port, session, "Open")
        time.sleep(8)
        ui.screenshot(port, session, "slack-launch.png")
        os.makedirs(ui.ARTIFACTS, exist_ok=True)
        shot = "slack-qt-launch-desktop.png" if os.environ.get("AIO_S17B_QT") == "1" else "slack-launch-desktop.png"
        subprocess.run(
            ["spectacle", "-b", "-n", "-f", "-o", os.path.join(ui.ARTIFACTS, shot)],
            check=False,
            capture_output=True,
        )
        subprocess.run(["pkill", "-f", "desk-clock"], check=False)
        subprocess.run(["pkill", "-f", "clock.py"], check=False)
        time.sleep(1)
        subprocess.run(
            ["sh", "-c", "podman ps -q --filter label=io.aiopac.manager=aio-pac-manager | xargs -r podman stop"],
            check=False,
        )
        ui.navigate(port, session, "/installed")
        ui.wait_for_text(port, session, "desk-clock", timeout=60)
        ui.click_text(port, session, "Remove…")
        ui.wait_for_reloaded_text(port, session, "Review the plan", timeout=60)
        ui.click_exact(port, session, "Remove")
        ui.wait_for_reloaded_text(port, session, "Removed", timeout=120)
        ui.screenshot(port, session, "slack-removed.png")
        print("SLACK_QT_UI_PASS" if os.environ.get("AIO_S17B_QT") == "1" else "SLACK_UI_PASS")
        return 0
    finally:
        if session:
            try:
                ui.request(port, "DELETE", f"/session/{session}", timeout=10)
            except Exception:
                pass
        process.terminate()
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
        subprocess.run(["pkill", "-f", ui.APP], check=False)
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
