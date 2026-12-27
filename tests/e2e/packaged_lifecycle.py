#!/usr/bin/env python3
"""Installed-package lifecycle check for the S22 clean VM candidate.

Run with the packaged binary at /usr/bin/aio-pac-manager (or AIO_DESKTOP_BIN).
Phase `install` performs first migration, records user permissions, installs a
portable app from the controlled F07 origins, launches it and leaves the app
installed for package uninstall/reinstall retention. Phase `verify` runs after
reinstallation: it checks the retained copy, launches it again, reconciles it
with Check and removes it through the package binary.
"""

from __future__ import annotations

import json
import os
import shutil
import sqlite3
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(ROOT / "tests/fixtures/network"))
import selection_live as live  # noqa: E402
import seed_selection  # noqa: E402

APP = os.environ.get("AIO_DESKTOP_BIN", "/usr/bin/aio-pac-manager")
DRIVER = os.environ.get("TAURI_DRIVER", "tauri-driver")
NATIVE = os.environ.get("WEBKIT_WEBDRIVER", "/usr/bin/WebKitWebDriver")
XDG_DATA = Path(os.environ.get("AIO_PACKAGE_XDG_ROOT", str(Path.home() / ".local/share")))
XDG_CACHE = Path(os.environ.get("AIO_PACKAGE_CACHE_ROOT", str(Path.home() / ".cache")))
MANAGER = XDG_DATA / "com.kp.aiopacmanager"
DATABASE = MANAGER / "aio-pac-manager.sqlite"
APPLICATIONS = XDG_DATA / "applications"
CA = ROOT / "tests/fixtures/network/ca.pem"
ARTIFACT = ROOT / "tests/fixtures/network/clock.tar.gz"
TIMEOUT = float(os.environ.get("AIO_E2E_TIMEOUT", "120"))


def db_scalar(query: str, params=()):
    connection = sqlite3.connect(DATABASE, timeout=30)
    try:
        row = connection.execute(query, params).fetchone()
        return row
    finally:
        connection.close()


def wait_text(port, session, expected, timeout=TIMEOUT):
    return live.wait_for_text(port, session, expected, timeout)


def click_text(port, session, text, exact=False):
    return live.click_text(port, session, text, exact=exact)


def start_driver(attempts=3):
    driver = shutil.which(DRIVER) if os.sep not in DRIVER else DRIVER
    native = shutil.which(NATIVE) if os.sep not in NATIVE else NATIVE
    if not driver or not native:
        raise RuntimeError(f"tauri-driver or WebKitWebDriver not found: {driver} {native}")
    last = None
    for _ in range(attempts):
        port = live.free_port()
        env = dict(
            os.environ,
            XDG_DATA_HOME=str(XDG_DATA),
            XDG_CACHE_HOME=str(XDG_CACHE),
            WEBKIT_DISABLE_COMPOSITING_MODE="1",
            SSL_CERT_FILE=str(CA),
        )
        process = subprocess.Popen(
            [driver, "--port", str(port), "--native-driver", native],
            env=env,
            start_new_session=True,
        )
        session = None
        try:
            live.wait_for(port, time.time() + 30)
            caps = {"capabilities": {"alwaysMatch": {"browserName": "wry", "tauri:options": {"application": APP}}}}
            session = live.request(port, "POST", "/session", caps)["value"]["sessionId"]
            wait_text(port, session, "Applications")
            return process, port, session
        except Exception as error:
            last = error
            try:
                live.stop_driver(process, port, session)
            except Exception:
                process.terminate()
            time.sleep(1.0)
    raise RuntimeError(f"tauri-driver never served the app: {last}")


def markers_under(path: Path) -> list[Path]:
    return [item for item in path.rglob("launch-probe-ran") if item.is_file()]


def click_default_install(port, session):
    click_text(port, session, "Install", exact=True)
    wait_text(port, session, "Cancel operation", timeout=TIMEOUT)
    end = time.time() + TIMEOUT
    last = ""
    while time.time() < end:
        last = live.body_text(port, session)
        if "Source selection" in last:
            break
        live.execute(port, session, "location.reload(); return true;")
        time.sleep(0.15)
    else:
        raise RuntimeError(f"review never showed source selection: {last[:400]}")
    wait_text(port, session, "Review the plan")
    operation = live.wait_operation_state(DATABASE, "awaiting_review", timeout=30)
    return operation


def phase_install() -> None:
    if MANAGER.exists():
        raise RuntimeError(f"run install phase with a clean XDG data root: {MANAGER}")
    artifact = ARTIFACT.read_bytes()
    origin_a = live.OriginState("A", 18443)
    origin_b = live.OriginState("B", 18444)
    origin_a.latency_ms, origin_a.bytes_per_sec = 300, 128 * 1024
    origin_b.latency_ms, origin_b.bytes_per_sec = 20, 512 * 1024
    servers = [
        live.start_origin(origin_a, artifact),
        live.start_origin(origin_b, artifact),
    ]
    process = port = session = None
    try:
        process, port, session = start_driver()
        assert db_scalar("SELECT count(*) FROM migrations")[0] == 10
        assert db_scalar("SELECT count(*) FROM installations")[0] == 0
        key_mode = (MANAGER / ".app_key").stat().st_mode & 0o777
        assert key_mode == 0o600, oct(key_mode)
        for directory in [MANAGER, MANAGER / "storage", MANAGER / "apps", MANAGER / "backups"]:
            mode = directory.stat().st_mode & 0o777
            assert mode == 0o700, (directory, oct(mode))
        resource_manifest = Path(APP).resolve().parent / "public/build/manifest.json"
        assert resource_manifest.is_file(), resource_manifest
        if os.environ.get("AIO_PACKAGE_SKIP_READONLY") != "1":
            assert not os.access(resource_manifest, os.W_OK)
        live.note(port, session, "packaged-first-run.png")
        live.stop_driver(process, port, session)
        process = port = session = None

        seed_selection.seed(DATABASE)
        process, port, session = start_driver()
        live.execute(port, session, "location.href = '/'; return true;")
        wait_text(port, session, "Clock", timeout=TIMEOUT)
        wait_text(port, session, "Show 2 sources")
        operation = click_default_install(port, session)
        evidence = operation["plan"]["selection"]
        assert evidence["chosenSourceLabel"] == "Origin B", evidence
        click_text(port, session, "Install", exact=True)
        live.wait_for_reloaded_text(port, session, "is ready in the library", timeout=TIMEOUT)
        installed = db_scalar(
            "SELECT public_key, state, provider FROM installations ORDER BY id DESC LIMIT 1"
        )
        assert installed and installed[1] == "installed" and installed[2] == "tar", installed
        app_dir = MANAGER / "apps" / installed[0]
        assert (app_dir / "manifest.json").is_file()
        assert (app_dir / "payload" / "AppRun").is_file()
        export = APPLICATIONS / f"com.kp.aiopacmanager.i{installed[0]}.desktop"
        assert export.is_file()
        desktop_text = export.read_text()
        assert "--launch " in desktop_text and installed[0] in desktop_text, desktop_text
        live.execute(port, session, "location.href = '/installed'; return true;")
        wait_text(port, session, "Clock", timeout=TIMEOUT)
        click_text(port, session, "Open")
        end = time.time() + 20
        while time.time() < end and not markers_under(app_dir):
            time.sleep(0.2)
        markers = markers_under(app_dir)
        assert markers, "the packaged manager did not launch the installed copy"
        marker_name = markers[0].relative_to(app_dir)
        for marker in markers:
            marker.unlink()
        live.note(port, session, "packaged-installed.png")
        print(
            f"PACKAGED_INSTALL_PASS key={installed[0]} data={MANAGER} export={export.name} "
            f"marker={marker_name}"
        )
    finally:
        for server in servers:
            server.shutdown()
            server.server_close()
        if process is not None:
            live.stop_driver(process, port, session)


def wait_check_terminal(timeout=60):
    end = time.time() + timeout
    while time.time() < end:
        row = db_scalar("SELECT state FROM operations WHERE kind = 'check' ORDER BY id DESC LIMIT 1")
        if row and row[0] in ("succeeded", "failed", "cancelled"):
            return
        time.sleep(0.2)
    raise RuntimeError("the check operation did not reach a terminal state")


def phase_verify() -> None:
    assert MANAGER.is_dir(), "retained manager data is missing after package uninstall"
    rows = db_scalar(
        "SELECT public_key, state FROM installations ORDER BY id DESC LIMIT 1"
    )
    assert rows and rows[1] == "installed", rows
    key = rows[0]
    app_dir = MANAGER / "apps" / key
    assert app_dir.is_dir(), "retained managed copy is missing before reinstall"
    export = APPLICATIONS / f"com.kp.aiopacmanager.i{key}.desktop"
    process = port = session = None
    for marker in markers_under(app_dir):
        marker.unlink()
    try:
        process, port, session = start_driver()
        live.execute(port, session, "location.href = '/installed'; return true;")
        wait_text(port, session, "Clock", timeout=TIMEOUT)
        click_text(port, session, "Check", exact=True)
        live.wait_for_reloaded_text(port, session, "Check result", timeout=TIMEOUT)
        wait_text(port, session, "exact", timeout=10)
        click_text(port, session, "Run check", exact=True)
        live.wait_for_reloaded_text(port, session, "Check complete", timeout=TIMEOUT)
        wait_check_terminal()
        click_text(port, session, "Open library")
        wait_text(port, session, "Remove…", timeout=TIMEOUT)
        for marker in markers_under(app_dir):
            marker.unlink()
        click_text(port, session, "Open")
        end = time.time() + 20
        while time.time() < end and not markers_under(app_dir):
            time.sleep(0.2)
        assert markers_under(app_dir), "launch after reinstall did not run the retained copy"
        for marker in markers_under(app_dir):
            marker.unlink()
        live.note(port, session, "packaged-retained.png")
        click_text(port, session, "Remove…")
        live.wait_for_reloaded_text(port, session, "Review the plan", timeout=TIMEOUT)
        click_text(port, session, "Remove", exact=True)
        live.wait_for_reloaded_text(port, session, "Removed", timeout=TIMEOUT)
        assert not app_dir.exists(), "managed copy survived removal after reinstall"
        assert not export.exists(), "exported desktop entry survived removal"
        assert db_scalar("SELECT state FROM installations WHERE public_key = ?", (key,))[0] == "removed"
        assert MANAGER.is_dir() and DATABASE.is_file()
        live.note(port, session, "packaged-removed.png")
        print(f"PACKAGED_VERIFY_PASS key={key} data_retained={MANAGER.is_dir()}")
    finally:
        if process is not None:
            live.stop_driver(process, port, session)


def main() -> int:
    phase = os.environ.get("AIO_PACKAGED_PHASE", sys.argv[1] if len(sys.argv) > 1 else "install")
    if phase == "install":
        phase_install()
    elif phase == "verify":
        phase_verify()
    else:
        raise SystemExit(f"unknown phase {phase}")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:  # noqa: BLE001
        print(f"PACKAGED_LIFECYCLE_FAIL: {error}", file=sys.stderr)
        sys.exit(1)
