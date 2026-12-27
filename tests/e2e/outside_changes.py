#!/usr/bin/env python3
"""Desktop check for a host package that another tool updated and then removed.

No real package manager runs: the debug build reads a fake one from AIO_HOST_ROOT.

    export AIO_E2E_XDG_ROOT=$(mktemp -d)
    mkdir -p "$AIO_E2E_XDG_ROOT/data/com.kp.aiopacmanager"
    export DATABASE_URL="sqlite://$AIO_E2E_XDG_ROOT/data/com.kp.aiopacmanager/aio-pac-manager.sqlite?mode=rwc"
    cargo run --locked -- migrate
    cargo test --locked --test native_host lab_prepare -- --ignored
    cargo build --locked --bin desktop
    python3 tests/e2e/outside_changes.py

Requires `tauri-driver` and WebKitWebDriver (see tests/e2e/setup-lab.sh).
"""

import os
import shutil
import subprocess
import sys
import time

import appimage_lifecycle as ui


def write_installed(version: str) -> None:
    with open(os.path.join(ui.XDG_ROOT, "installed"), "w", encoding="utf-8") as handle:
        handle.write(f"{version} amd64\n")


def click_in_row(port, session, label: str) -> None:
    """Click a button of the only row. The page also has a "Check displayed apps" button."""
    ui.execute(
        port,
        session,
        """
        const buttons = Array.from(document.querySelectorAll('[data-installation-key] button'));
        const target = buttons.find((button) => button.textContent.trim() === arguments[0]);
        if (!target) throw new Error('missing row button: ' + arguments[0]);
        target.click();
        """,
        [label],
    )


def check(port, session, name: str) -> None:
    """Open the library, run Check and confirm it. Leaves the result page open."""
    ui.click_text(port, session, "Installed")
    ui.wait_for_text(port, session, "Desk Clock")
    click_in_row(port, session, "Check")
    ui.wait_for_reloaded_text(port, session, "Check result")
    ui.save_screenshot(port, session, f"outside-{name}-review.png")


def main() -> int:
    if not ui.XDG_ROOT:
        print("set AIO_E2E_XDG_ROOT to the prepared folder", file=sys.stderr)
        return 1
    driver = shutil.which(ui.DRIVER)
    native = shutil.which(ui.NATIVE or "WebKitWebDriver")
    if not driver or not native or not os.path.isfile(ui.APP):
        print("tauri-driver, WebKitWebDriver or the desktop binary is missing", file=sys.stderr)
        return 1
    port = ui.free_port()
    env = dict(
        os.environ,
        AIO_HOST_ROOT=ui.XDG_ROOT,
        XDG_DATA_HOME=os.path.join(ui.XDG_ROOT, "data"),
        XDG_CACHE_HOME=os.path.join(ui.XDG_ROOT, "cache"),
        WEBKIT_DISABLE_COMPOSITING_MODE="1",
    )
    process = subprocess.Popen([driver, "--port", str(port), "--native-driver", native], env=env)
    session = None
    try:
        ui.wait_for(port, time.time() + ui.TIMEOUT)
        caps = {"capabilities": {"alwaysMatch": {"browserName": "wry", "tauri:options": {"application": ui.APP}}}}
        session = ui.request(port, "POST", "/session", caps)["value"]["sessionId"]
        ui.wait_for_text(port, session, "Applications")

        write_installed("2.0-1")
        check(port, session, "update")
        ui.wait_for_text(port, session, "Changed outside AIO PAC Manager: 1.0-1 → 2.0-1")
        ui.click_text(port, session, "Run check")
        ui.wait_for_reloaded_text(port, session, "The version that is installed now was recorded.")
        ui.click_text(port, session, "Open library")
        ui.wait_for_text(port, session, "2.0-1")
        ui.save_screenshot(port, session, "outside-update-recorded.png")

        os.remove(os.path.join(ui.XDG_ROOT, "installed"))
        check(port, session, "removal")
        ui.click_text(port, session, "Run check")
        ui.wait_for_reloaded_text(port, session, "Needs attention: missing package.")
        ui.click_text(port, session, "Remove record")
        ui.wait_for_reloaded_text(port, session, "Do not run a package manager")
        ui.save_screenshot(port, session, "outside-record-review.png")
        ui.click_text(port, session, "Remove")
        ui.wait_for_reloaded_text(port, session, "Removed")
        ui.click_text(port, session, "Installed")
        ui.wait_for_text(port, session, "Nothing installed yet")
        print("OUTSIDE_CHANGES_PASS")
        return 0
    finally:
        if session:
            try:
                ui.request(port, "DELETE", f"/session/{session}", timeout=10)
            except OSError:
                pass
        process.terminate()
        process.wait(timeout=10)


if __name__ == "__main__":
    sys.exit(main())
