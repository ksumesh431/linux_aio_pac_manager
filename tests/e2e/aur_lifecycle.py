#!/usr/bin/env python3
"""Native AUR source -> recipe review -> acknowledged build -> launch -> removal."""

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
ui.ARTIFACTS = os.path.join(ROOT, "target", "e2e", "s16")
ui.TIMEOUT = float(os.environ.get("AIO_E2E_TIMEOUT", "60"))
ui.BASE = os.environ.get(
    "AIO_S16_BASE",
    "https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/aur-fixture-v3/",
)
_original_request = ui.request


def _patient_request(port, method, path, body=None, timeout=300):
    return _original_request(port, method, path, body=body, timeout=timeout)


ui.request = _patient_request


def click_recipe(port, session, pkgbase):
    ui.request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {
            "script": """
            const items = Array.from(document.querySelectorAll('li'));
            const item = items.find((element) => element.textContent.includes(arguments[0]));
            if (!item) throw new Error('missing recipe: ' + arguments[0]);
            const button = Array.from(item.querySelectorAll('button')).find((value) =>
                value.textContent.includes('Review recipe')
            );
            if (!button) throw new Error('missing review button: ' + arguments[0]);
            button.click();
            """,
            "args": [pkgbase],
        },
        timeout=30,
    )


def choose_output(port, session, output):
    ui.request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {
            "script": """
            const input = document.querySelector('input[name=choice_id][value="' + arguments[0] + '"]');
            if (!input) throw new Error('missing choice: ' + arguments[0]);
            input.click();
            """,
            "args": [output],
        },
        timeout=30,
    )


def main() -> int:
    if not os.path.isfile(ui.APP):
        print(f"desktop binary not found: {ui.APP}", file=sys.stderr)
        return 1
    driver = shutil.which(ui.DRIVER) if os.sep not in ui.DRIVER else ui.DRIVER
    native = shutil.which(ui.NATIVE) if ui.NATIVE and os.sep not in ui.NATIVE else ui.NATIVE
    if not driver or not native:
        print("tauri-driver or WebKitWebDriver not found", file=sys.stderr)
        return 1
    root = tempfile.mkdtemp(prefix="aio-s16-")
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
        ui.set_select(port, session, "kind", "aur")
        time.sleep(0.3)
        ui.set_value(port, session, "input[name=label]", "AUR fixture")
        ui.set_value(port, session, "input[name=base_url]", ui.BASE)
        ui.set_value(port, session, "input[name=index_path]", "index.json")
        ui.set_value(port, session, "input[name=release]", "snapshots")
        ui.request(
            port,
            "POST",
            f"/session/{session}/execute/sync",
            {"script": "document.querySelector('input[name=enabled]').click();", "args": []},
        )
        ui.click_text(port, session, "Review source")
        ui.wait_for_reloaded_text(port, session, "Review the plan")
        ui.wait_for_text(port, session, "Create an AUR recipe source")
        ui.wait_for_text(port, session, "This is a recipe source")
        ui.screenshot(port, session, "aur-source-review.png")
        ui.click_text(port, session, "Apply source change")
        ui.wait_for_reloaded_text(port, session, "Source updated", timeout=120)
        ui.click_text(port, session, "Open repositories")
        ui.wait_for_text(port, session, "AUR fixture")
        ui.screenshot(port, session, "aur-source-saved.png")
        if os.environ.get("AIO_S16_SOURCE_ONLY") == "1":
            print("AUR_SOURCE_UI_PASS")
            return 0

        ui.click_text(port, session, "Refresh catalog")
        ui.wait_for_reloaded_text(port, session, "Review the plan", timeout=120)
        ui.click_text(port, session, "Confirm")
        ui.wait_for_reloaded_text(port, session, "Catalog refreshed", timeout=120)
        ui.click_text(port, session, "Recipes")
        ui.wait_for_text(port, session, "desk-clock-aur", timeout=120)
        ui.screenshot(port, session, "aur-recipes.png")
        click_recipe(port, session, "desk-clock-aur")
        ui.wait_for_reloaded_text(port, session, "AUR recipe details", timeout=120)
        ui.wait_for_text(port, session, "desk-clock-aur-extra")
        ui.screenshot(port, session, "aur-recipe-review.png")
        ui.click_text(port, session, "Cancel operation")
        ui.wait_for_reloaded_text(port, session, "cancelled", timeout=60)
        ui.screenshot(port, session, "aur-cancelled.png")

        ui.navigate(port, session, "/recipes")
        ui.wait_for_text(port, session, "desk-clock-aur", timeout=60)
        click_recipe(port, session, "desk-clock-aur")
        ui.wait_for_reloaded_text(port, session, "Choose an option", timeout=120)
        choose_output(port, session, "desk-clock-aur")
        ui.click_text(port, session, "Continue")
        ui.wait_for_reloaded_text(port, session, "AUR recipe details", timeout=120)
        ui.wait_for_text(port, session, "reviewed recipe")
        ui.wait_for_text(port, session, "disposable unprivileged Arch builder")
        ui.screenshot(port, session, "aur-recipe-confirm.png")
        ui.request(
            port,
            "POST",
            f"/session/{session}/execute/sync",
            {
                "script": """
                const input = document.querySelector('input[name="acknowledgements[]"][value=reviewed_recipe]');
                if (!input) throw new Error('missing reviewed_recipe acknowledgement');
                input.click();
                """,
                "args": [],
            },
            timeout=30,
        )
        ui.click_text(port, session, "Build and install")
        ui.wait_for_reloaded_text(port, session, "is ready in the library", timeout=300)
        ui.screenshot(port, session, "aur-installed.png")
        ui.click_exact(port, session, "Open")
        time.sleep(8)
        ui.screenshot(port, session, "aur-launch.png")
        os.makedirs(ui.ARTIFACTS, exist_ok=True)
        subprocess.run(
            ["spectacle", "-b", "-n", "-f", "-o", os.path.join(ui.ARTIFACTS, "aur-launch-desktop.png")],
            check=False,
            capture_output=True,
        )
        subprocess.run(["pkill", "-f", "desk-clock-aur"], check=False)
        time.sleep(1)
        subprocess.run(
            ["sh", "-c", "podman ps -q --filter label=io.aiopac.manager=aio-pac-manager | xargs -r podman stop"],
            check=False,
        )
        ui.navigate(port, session, "/installed")
        ui.wait_for_text(port, session, "desk-clock-aur", timeout=60)
        ui.click_text(port, session, "Remove…")
        ui.wait_for_reloaded_text(port, session, "Review the plan", timeout=60)
        ui.click_exact(port, session, "Remove")
        ui.wait_for_reloaded_text(port, session, "Removed", timeout=120)
        ui.screenshot(port, session, "aur-removed.png")
        print("AUR_UI_PASS")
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
