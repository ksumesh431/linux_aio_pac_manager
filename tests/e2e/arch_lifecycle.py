#!/usr/bin/env python3
"""Native Arch pacman source -> exact package offer -> launch -> removal journey."""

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
ui.ARTIFACTS = os.path.join(ROOT, "target", "e2e", "s15")
ui.TIMEOUT = float(os.environ.get("AIO_E2E_TIMEOUT", "60"))
ui.BASE = os.environ.get(
    "AIO_S15_BASE",
    "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/arch-fixture/clean/",
)
ui.KEY = os.environ.get("AIO_S15_KEY", "/tmp/aio-s15/out/arch-public.asc")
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


def expand_offers(port, session):
    ui.request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {
            "script": """
            const button = [...document.querySelectorAll('button')].find(
                (candidate) => /^Show \\d+ sources?$/.test(candidate.textContent.trim())
            );
            if (button) button.click();
            return true;
            """,
            "args": [],
        },
        timeout=30,
    )
    ui.wait_for_text(port, session, "Install from", timeout=30)


def main() -> int:
    if not os.path.isfile(ui.APP):
        print(f"desktop binary not found: {ui.APP}", file=sys.stderr)
        return 1
    if not os.path.isfile(ui.KEY):
        print(f"fixture key not found: {ui.KEY}", file=sys.stderr)
        return 1
    driver = shutil.which(ui.DRIVER) if os.sep not in ui.DRIVER else ui.DRIVER
    native = shutil.which(ui.NATIVE) if ui.NATIVE and os.sep not in ui.NATIVE else ui.NATIVE
    if not driver or not native:
        print("tauri-driver or WebKitWebDriver not found", file=sys.stderr)
        return 1
    root = tempfile.mkdtemp(prefix="aio-s15-")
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
        ui.set_select(port, session, "kind", "pacman")
        time.sleep(0.3)
        public_key = open(ui.KEY).read()
        ui.set_value(port, session, "input[name=label]", "Arch fixture")
        ui.set_value(port, session, "input[name=base_url]", ui.BASE)
        ui.set_value(port, session, "input[name=release]", "rolling")
        ui.set_value(port, session, "input[name=repo_id]", "fixture")
        ui.set_value(port, session, "input[name=architectures]", "x86_64")
        ui.set_select(port, session, "scheme", "pinned")
        ui.set_value(port, session, "input[name=key_id]", "arch-fixture")
        ui.set_value(port, session, "textarea[name=public_key]", public_key)
        ui.request(
            port,
            "POST",
            f"/session/{session}/execute/sync",
            {"script": "document.querySelector('input[name=enabled]').click();", "args": []},
        )
        ui.click_text(port, session, "Review source")
        ui.wait_for_reloaded_text(port, session, "Review the plan")
        ui.wait_for_text(port, session, "Create an Arch pacman source definition")
        ui.wait_for_text(port, session, "Arch repositories are rolling")
        ui.screenshot(port, session, "arch-source-review.png")
        ui.click_text(port, session, "Apply source change")
        ui.wait_for_reloaded_text(port, session, "Source updated", timeout=120)
        ui.click_text(port, session, "Open repositories")
        ui.wait_for_text(port, session, "Arch fixture")
        ui.screenshot(port, session, "arch-source-saved.png")
        if os.environ.get("AIO_S15_SOURCE_ONLY") == "1":
            print("ARCH_SOURCE_UI_PASS")
            return 0

        ui.click_text(port, session, "Refresh catalog")
        ui.wait_for_reloaded_text(port, session, "Review the plan", timeout=120)
        ui.click_text(port, session, "Confirm")
        ui.wait_for_reloaded_text(port, session, "Catalog refreshed", timeout=120)
        ui.navigate(port, session, "/")
        ui.wait_for_text(port, session, "desk-clock", timeout=120)
        ui.screenshot(port, session, "arch-catalog.png")
        expand_offers(port, session)
        if os.environ.get("AIO_S15_QT") == "1":
            click_offer(port, session, "desk-clock-qt")
        else:
            ui.click_css(port, session, 'form[action="/install-plans"] button')
        ui.wait_for_reloaded_text(port, session, "Arch pacman details", timeout=120)
        ui.wait_for_text(port, session, "arch:rolling:x86_64")
        ui.wait_for_text(port, session, "Separately signed Arch repository")
        ui.wait_for_text(port, session, "1.0-1" if os.environ.get("AIO_S15_QT") == "1" else "1:1.2.3-1")
        ui.screenshot(port, session, "arch-review.png")
        ui.click_exact(port, session, "Install")
        ui.wait_for_reloaded_text(port, session, "is ready in the library", timeout=300)
        ui.screenshot(port, session, "arch-installed.png")
        ui.click_exact(port, session, "Open")
        time.sleep(8)
        ui.screenshot(port, session, "arch-launch.png")
        os.makedirs(ui.ARTIFACTS, exist_ok=True)
        shot = "arch-qt-launch-desktop.png" if os.environ.get("AIO_S15_QT") == "1" else "arch-launch-desktop.png"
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
        ui.screenshot(port, session, "arch-removed.png")
        print("ARCH_QT_UI_PASS" if os.environ.get("AIO_S15_QT") == "1" else "ARCH_UI_PASS")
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
