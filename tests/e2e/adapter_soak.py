#!/usr/bin/env python3
"""50-cycle guest-adapter install/launch/remove soak through the native UI.

Runs one reviewed fixture source, then cycles the exact catalog offer through
the app's apt, dnf or pacman guest adapter. Requires rootless Podman and the
profile's pinned test image (see resources/guest-profiles/*.json).

Env: AIO_ADAPTER=apt|dnf|pacman, AIO_CYCLES, AIO_ADAPTER_KEY, AIO_ADAPTER_BASE,
AIO_DESKTOP_BIN, TAURI_DRIVER, WEBKIT_WEBDRIVER, AIO_E2E_TIMEOUT.
"""

from __future__ import annotations

import json
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import ubuntu_lifecycle as ui  # noqa: E402

ADAPTER = os.environ.get("AIO_ADAPTER", "apt")
CYCLES = int(os.environ.get("AIO_CYCLES", "50"))
LABEL = os.environ.get("AIO_ADAPTER_LABEL", "lab")
KEY = os.environ["AIO_ADAPTER_KEY"]
BASE = os.environ["AIO_ADAPTER_BASE"]
APP = os.environ.get("AIO_DESKTOP_BIN", "/usr/bin/aio-pac-manager")
DRIVER = os.environ.get("TAURI_DRIVER", "tauri-driver")
NATIVE = os.environ.get("WEBKIT_WEBDRIVER", "/usr/bin/WebKitWebDriver")
TIMEOUT = float(os.environ.get("AIO_E2E_TIMEOUT", "300"))
OFFER = os.environ.get("AIO_ADAPTER_OFFER", "desk-clock")
MANAGER = None
DATABASE = None
APPLICATIONS = None

REVIEW = {"apt": "Package details", "dnf": "Fedora RPM details", "pacman": "Arch pacman details"}[ADAPTER]
PROVIDER = "guest"
SOURCE = {"apt": "apt", "dnf": "dnf", "pacman": "pacman"}[ADAPTER]

ui.APP = APP
ui.DRIVER = DRIVER
ui.NATIVE = NATIVE
ui.TIMEOUT = TIMEOUT
ui.ARTIFACTS = os.path.join(os.getcwd(), "target", "e2e", "soak")
os.makedirs(ui.ARTIFACTS, exist_ok=True)


def podman(*args: str) -> str:
    # The app runs Podman with only PATH, HOME and XDG_RUNTIME_DIR, so it uses the
    # host store; the soak's own XDG_DATA_HOME points at the disposable manager
    # root and must not leak into these queries.
    env = {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "HOME": os.environ.get("HOME", ""),
        "XDG_RUNTIME_DIR": os.environ.get("XDG_RUNTIME_DIR", ""),
    }
    try:
        result = subprocess.run(
            ["podman", *args],
            check=False,
            capture_output=True,
            text=True,
            env=env,
            timeout=float(os.environ.get("AIO_PODMAN_TIMEOUT", "20")),
        )
        return result.stdout.strip()
    except subprocess.TimeoutExpired:
        return ""


def managed_containers(keys: set[str] | None = None) -> list[str]:
    out = podman(
        "ps",
        "-a",
        "--filter",
        "label=io.aiopac.manager=aio-pac-manager",
        "--format",
        '{{.Names}}\t{{.Label "io.aiopac.installation"}}',
    )
    names = []
    for line in out.splitlines():
        name, _, installation = line.partition("\t")
        if name and (keys is None or installation in keys):
            names.append(name)
    return names


def manager_images(keys: set[str]) -> set[str]:
    out = podman("images", "--format", '{{.ID}}\t{{.Label "io.aiopac.installation"}}')
    images = set()
    for line in out.splitlines():
        identifier, _, installation = line.partition("\t")
        if identifier and installation in keys:
            images.add(identifier)
    return images


def own_keys() -> set[str]:
    with sqlite3.connect(DATABASE) as connection:
        return {row[0] for row in connection.execute("SELECT public_key FROM installations")}


def db_scalar(query: str, params=()):
    with sqlite3.connect(DATABASE) as connection:
        row = connection.execute(query, params).fetchone()
    return row


def start_driver(root: str):
    port = ui.free_port()
    env = dict(
        os.environ,
        XDG_DATA_HOME=os.path.join(root, "data"),
        XDG_CACHE_HOME=os.path.join(root, "cache"),
        XDG_CONFIG_HOME=os.path.join(root, "config"),
        WEBKIT_DISABLE_COMPOSITING_MODE="1",
    )
    native_port = ui.free_port()
    process = subprocess.Popen(
        [DRIVER, "--port", str(port), "--native-port", str(native_port), "--native-driver", NATIVE],
        env=env,
    )
    session = None
    try:
        ui.wait_for(port, time.time() + 30)
        caps = {"capabilities": {"alwaysMatch": {"browserName": "wry", "tauri:options": {"application": APP}}}}
        session = ui.request(port, "POST", "/session", caps)["value"]["sessionId"]
        ui.wait_for_text(port, session, "Applications")
        return process, port, session
    except Exception:
        if session:
            ui.request(port, "DELETE", f"/session/{session}", timeout=10)
        process.terminate()
        raise


def add_source(port, session):
    key = Path(KEY).read_text()
    ui.click_text(port, session, "Repositories")
    ui.wait_for_text(port, session, "No sources configured")
    ui.set_select(port, session, "kind", SOURCE)
    time.sleep(0.4)
    ui.set_value(port, session, "input[name=label]", LABEL)
    ui.set_value(port, session, "input[name=base_url]", BASE)
    if ADAPTER == "apt":
        ui.set_select(port, session, "profile", "ubuntu")
        time.sleep(0.3)
        ui.set_value(port, session, "input[name=suite]", "noble")
        ui.set_value(port, session, "input[name=components]", "main")
        ui.set_value(port, session, "input[name=architectures]", "amd64")
        key_id = "ubuntu-fixture"
    elif ADAPTER == "dnf":
        ui.set_value(port, session, "input[name=release]", "43")
        ui.set_value(port, session, "input[name=repo_id]", "fixture")
        ui.set_value(port, session, "input[name=architectures]", "x86_64")
        key_id = "fedora-fixture"
    else:
        ui.set_value(port, session, "input[name=release]", "rolling")
        ui.set_value(port, session, "input[name=repo_id]", "fixture")
        ui.set_value(port, session, "input[name=architectures]", "x86_64")
        key_id = "arch-fixture"
    ui.set_select(port, session, "scheme", "pinned")
    ui.set_value(port, session, "input[name=key_id]", key_id)
    ui.set_value(port, session, "textarea[name=public_key]", key)
    ui.request(
        port,
        "POST",
        f"/session/{session}/execute/sync",
        {"script": "document.querySelector('input[name=enabled]').click();", "args": []},
    )
    ui.click_text(port, session, "Review source")
    ui.wait_for_reloaded_text(port, session, "Review the plan")
    ui.click_text(port, session, "Apply source change")
    ui.wait_for_reloaded_text(port, session, "Source updated", timeout=180)
    ui.click_text(port, session, "Open repositories")
    ui.wait_for_text(port, session, LABEL)


def refresh_catalog(port, session):
    ui.click_text(port, session, "Refresh catalog")
    ui.wait_for_reloaded_text(port, session, "Review the plan", timeout=180)
    ui.click_text(port, session, "Confirm")
    ui.wait_for_reloaded_text(port, session, "Catalog refreshed", timeout=180)


def open_offer(port, session):
    ui.navigate(port, session, "/")
    ui.wait_for_text(port, session, "desk-clock", timeout=180)
    time.sleep(1.5)
    for attempt in range(3):
        ui.request(
            port,
            "POST",
            f"/session/{session}/execute/sync",
            {
                "script": """
                for (const button of [...document.querySelectorAll('button')]) {
                    if (/^Show \\d+ sources?$/.test(button.textContent.trim())) button.click();
                }
                return true;
                """,
                "args": [],
            },
        )
        time.sleep(1.0)
        ui.request(
            port,
            "POST",
            f"/session/{session}/execute/sync",
            {
                "script": """
                const form = [...document.querySelectorAll('form[action="/install-plans"]')]
                    .find((candidate) => candidate.querySelector('input[name=policy][value=exact]'));
                if (!form) throw new Error('no exact offer form');
                form.querySelector('button').click();
                return true;
                """,
                "args": [],
            },
        )
        try:
            ui.wait_for_reloaded_text(port, session, REVIEW, timeout=60)
            break
        except RuntimeError:
            print("OFFER_BODY", ui.body_text(port, session)[:600].replace("\n", " | "), file=sys.stderr, flush=True)
            if attempt == 2:
                raise
            ui.navigate(port, session, "/")
            ui.wait_for_text(port, session, "desk-clock", timeout=60)
            time.sleep(1.5)
    ui.wait_for_text(port, session, "Install", timeout=30)


def cycle(port, session) -> float:
    started = time.monotonic()
    open_offer(port, session)
    ui.click_exact(port, session, "Install")
    ui.wait_for_reloaded_text(port, session, "is ready in the library", timeout=TIMEOUT)
    row = db_scalar("SELECT provider, state, public_key FROM installations ORDER BY id DESC LIMIT 1")
    assert row[:2] == (PROVIDER, "installed"), row
    key = {row[2]}

    ui.navigate(port, session, "/installed")
    ui.wait_for_text(port, session, "desk-clock", timeout=60)
    ui.click_exact(port, session, "Open")
    end = time.time() + 300
    next_report = time.time()
    while time.time() < end and not managed_containers(key):
        if time.time() >= next_report:
            print(f"LAUNCH_WAIT {int(time.time() - (end - 300))}s containers={managed_containers(key)}", flush=True)
            next_report = time.time() + 10
        time.sleep(0.3)
    assert managed_containers(key), "the adapter did not start a managed container"
    podman("stop", *managed_containers(key))
    time.sleep(1)

    ui.click_text(port, session, "Remove…")
    ui.wait_for_reloaded_text(port, session, "Review the plan", timeout=60)
    ui.click_exact(port, session, "Remove")
    ui.wait_for_reloaded_text(port, session, "Removed", timeout=TIMEOUT)
    row = db_scalar("SELECT state FROM installations ORDER BY id DESC LIMIT 1")
    assert row == ("removed",), row
    assert not managed_containers(key), f"containers survived removal: {managed_containers(key)}"
    extra = manager_images(key)
    assert not extra, f"derived images survived removal: {extra}"
    return time.monotonic() - started


def main() -> int:
    if not Path(KEY).is_file():
        print(f"missing adapter key: {KEY}", file=sys.stderr)
        return 1
    root = tempfile.mkdtemp(prefix=f"aio-adapter-soak-{ADAPTER}-")
    global MANAGER, DATABASE, APPLICATIONS
    ui.XDG_ROOT = root
    MANAGER = os.path.join(root, "data", "com.kp.aiopacmanager")
    DATABASE = os.path.join(MANAGER, "aio-pac-manager.sqlite")
    APPLICATIONS = os.path.join(root, "data", "applications")
    os.environ["AIO_E2E_XDG_ROOT"] = root
    os.environ["XDG_DATA_HOME"] = os.path.join(root, "data")
    os.environ["XDG_CACHE_HOME"] = os.path.join(root, "cache")
    os.environ["XDG_CONFIG_HOME"] = os.path.join(root, "config")
    for path in (os.environ["XDG_DATA_HOME"], os.environ["XDG_CACHE_HOME"], os.environ["XDG_CONFIG_HOME"]):
        os.makedirs(path, exist_ok=True)
    process = port = session = None
    timings = []
    try:
        process, port, session = start_driver(root)
        add_source(port, session)
        refresh_catalog(port, session)
        manager = Path(MANAGER)
        for index in range(CYCLES):
            timings.append(cycle(port, session))
            if (index + 1) % 10 == 0:
                print(
                    f"CYCLE_PROGRESS {index + 1}/{CYCLES} median_s={sorted(timings)[len(timings) // 2]:.2f}",
                    flush=True,
                )
        staging = manager / "staging"
        staging_dirs = len(list(staging.iterdir())) if staging.exists() else 0
        staging_bytes = sum(item.stat().st_size for item in staging.rglob("*") if item.is_file()) if staging.exists() else 0
        exports = list(Path(APPLICATIONS).glob("com.kp.aiopacmanager.*.desktop")) if Path(APPLICATIONS).exists() else []
        result = {
            "adapter": ADAPTER,
            "cycles": CYCLES,
            "median_cycle_s": round(sorted(timings)[len(timings) // 2], 3),
            "min_cycle_s": round(min(timings), 3),
            "max_cycle_s": round(max(timings), 3),
            "residual_staging_dirs": staging_dirs,
            "staging_bytes": staging_bytes,
            "residual_exports": len(exports),
            "residual_app_dirs": len(list((manager / "apps").iterdir())) if (manager / "apps").exists() else 0,
            "orphan_install_rows": db_scalar("SELECT count(*) FROM installations WHERE state != 'removed'")[0],
            "managed_containers": managed_containers(own_keys()),
            "derived_images": sorted(manager_images(own_keys())),
        }
        print("ADAPTER_SOAK_RESULT " + json.dumps(result, sort_keys=True), flush=True)
        assert result["residual_staging_dirs"] <= 16 and result["staging_bytes"] <= 64 * 1024 * 1024
        assert result["residual_exports"] == 0 and result["residual_app_dirs"] == 0
        assert result["orphan_install_rows"] == 0
        assert not result["managed_containers"] and not result["derived_images"]
        print(f"ADAPTER_SOAK_PASS {ADAPTER}", flush=True)
        return 0
    finally:
        if process is not None:
            try:
                ui.request(port, "DELETE", f"/session/{session}", timeout=10)
            except Exception:
                pass
            process.terminate()
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
        if os.environ.get("AIO_SOAK_KEEP") != "1":
            shutil.rmtree(root, ignore_errors=True)
        else:
            print(f"SOAK_ROOT {root}", flush=True)


if __name__ == "__main__":
    sys.exit(main())
