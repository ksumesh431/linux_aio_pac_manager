#!/usr/bin/env python3
"""50-cycle AppImage install/launch/remove soak through the native UI.

Run on an X11 session with the candidate installed. Uses the real GTK picker,
the normal review/install flow and the FUSE AppImage runtime.
"""

import hashlib
import json
import os
import shutil
import sqlite3
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import flatpak_intake as fk  # noqa: E402
import flatpak_lifecycle as ui  # noqa: E402

CYCLES = int(os.environ.get("AIO_CYCLES", "50"))
APP = os.environ.get("AIO_DESKTOP_BIN", "/usr/bin/aio-pac-manager")
DRIVER = os.environ.get("TAURI_DRIVER", "tauri-driver")
NATIVE = os.environ.get("WEBKIT_WEBDRIVER", "/usr/bin/WebKitWebDriver")
IMAGE = os.environ.get("AIO_APPIMAGE")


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
    ui.execute(port, session, "location.href = '/';")
    ui.wait_for_text(port, session, "Open package…", time.time() + 30)
    existing = {row[0] for row in windows()}
    ui.click_button(port, session, "Open package…", exact=True)
    dialog = wait_for(lambda: next((row for row in windows() if row[0] not in existing), None))
    run("wmctrl", "-ia", dialog[0])
    wait_for(lambda: int(run("xdotool", "getactivewindow")) == int(dialog[0], 16))
    time.sleep(0.5)
    run("xdotool", "key", "ctrl+l")
    time.sleep(0.3)
    run("xdotool", "type", "--clearmodifiers", "--delay", "10", str(path))
    time.sleep(0.4)
    run("xdotool", "key", "Return")
    ui.wait_for_text(port, session, "Inspect files", time.time() + 40)


def pss(root):
    data = str(Path(root) / "data")
    total = 0
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            argv0 = (entry / "cmdline").read_bytes().split(b"\0")[0].decode("utf-8", "replace")
            if os.path.realpath(argv0) != os.path.realpath(APP):
                continue
            if f"XDG_DATA_HOME={data}".encode() not in (entry / "environ").read_bytes():
                continue
            tree = [int(entry.name)]
            children = {}
            for child in Path("/proc").iterdir():
                if not child.name.isdigit():
                    continue
                stat = (child / "stat").read_text()
                after = stat[stat.rfind(")") + 2 :].split()
                children.setdefault(int(after[1]), []).append(int(child.name))
            pending = tree[:]
            while pending:
                pid = pending.pop()
                pending.extend(children.get(pid, []))
                rollup = Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()
                total += next(int(line.split()[1]) for line in rollup if line.startswith("Pss:"))
            return total
        except (OSError, ValueError, IndexError, StopIteration):
            continue
    return total


def start_driver(root):
    port = ui.free_port()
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
        ui.wait_for(port, time.time() + 30)
        caps = {"capabilities": {"alwaysMatch": {"browserName": "wry", "tauri:options": {"application": APP}}}}
        session = ui.request(port, "POST", "/session", caps)["value"]["sessionId"]
        ui.wait_for_text(port, session, "Applications", time.time() + 60)
        return process, port, session
    except Exception:
        if session:
            try:
                ui.request(port, "DELETE", f"/session/{session}", timeout=10)
            except Exception:
                pass
        process.terminate()
        raise


def main() -> int:
    if not IMAGE or not os.path.isfile(IMAGE):
        print(f"missing AppImage: {IMAGE}", file=sys.stderr)
        return 1
    root = tempfile.mkdtemp(prefix="aio-appimage-soak-")
    os.environ["AIO_E2E_XDG_ROOT"] = root
    os.environ["XDG_DATA_HOME"] = os.path.join(root, "data")
    os.environ["XDG_CONFIG_HOME"] = os.path.join(root, "config")
    os.environ["XDG_CACHE_HOME"] = os.path.join(root, "cache")
    for path in (os.environ["XDG_DATA_HOME"], os.environ["XDG_CONFIG_HOME"], os.environ["XDG_CACHE_HOME"]):
        os.makedirs(path, exist_ok=True)
    staged_dir = Path(tempfile.mkdtemp(prefix="aio-appimage-drop-"))
    staged_image = staged_dir / Path(IMAGE).name
    shutil.copy2(IMAGE, staged_image)
    manager = Path(root) / "data" / "com.kp.aiopacmanager"
    database = manager / "aio-pac-manager.sqlite"
    applications = Path(root) / "data" / "applications"
    apps = manager / "apps"
    apps.mkdir(parents=True, exist_ok=True)
    sentinel = apps / "sentinel.txt"
    sentinel.write_bytes(b"unowned-sentinel")
    document = manager / "user-data" / "document.txt"
    document.parent.mkdir(parents=True, exist_ok=True)
    document.write_bytes(b"preserved-document")
    sentinel_hash = hashlib.sha256(sentinel.read_bytes()).hexdigest()
    document_hash = hashlib.sha256(document.read_bytes()).hexdigest()
    process = port = session = None
    timings = []
    pss_series = []
    try:
        process, port, session = start_driver(root)
        before = pss(root)
        for index in range(CYCLES):
            started = time.monotonic()
            if os.environ.get("AIO_APPIMAGE_DROP") == "1":
                fk.drop(port, session, str(staged_image))
            else:
                choose(port, session, IMAGE)
            fk.press(port, session, "Install…", exact=False)
            fk.wait_advanced(port, session, "Review the plan", 60)
            fk.press(port, session, "Install", exact=True)
            ui.wait_for_reloaded_text(port, session, "is ready in the library", time.time() + 90)
            with sqlite3.connect(database) as connection:
                key, provider = connection.execute("SELECT public_key, provider FROM installations WHERE state = 'installed' ORDER BY id DESC LIMIT 1").fetchone()
            assert provider == "appimage", provider
            app_dir = apps / key
            ui.execute(port, session, "location.href = '/installed';")
            ui.wait_for_text(port, session, "Open", time.time() + 40)
            ui.click_button(port, session, "Open", exact=True)
            markers = wait_for(lambda: list(app_dir.rglob("launch-probe-ran")), seconds=30)
            for marker in markers:
                marker.unlink()
            fk.press(port, session, "Remove…", exact=False)
            fk.wait_advanced(port, session, "Review the plan", 40)
            fk.press(port, session, "Remove", exact=True)
            fk.wait_advanced(port, session, "Removed", 60)
            assert not app_dir.exists(), f"cycle {index}: app dir survived"
            assert sorted(item.name for item in apps.iterdir()) == ["sentinel.txt"], f"cycle {index}: residue"
            timings.append(time.monotonic() - started)
            if (index + 1) % 10 == 0:
                pss_series.append((index + 1, pss(root)))
                print(f"CYCLE_PROGRESS {index + 1}/{CYCLES} median_s={statistics.median(timings):.2f} pss_kb={pss_series[-1][1]}", flush=True)
        time.sleep(30)
        after = pss(root)
        exports = list(applications.glob("com.kp.aiopacmanager.*.desktop")) if applications.exists() else []
        with sqlite3.connect(database) as connection:
            orphan_rows = connection.execute("SELECT count(*) FROM installations WHERE state != 'removed'").fetchone()[0]
        result = {
            "adapter": "appimage",
            "cycles": CYCLES,
            "median_cycle_s": round(statistics.median(timings), 3),
            "min_cycle_s": round(min(timings), 3),
            "max_cycle_s": round(max(timings), 3),
            "before_pss_kb": before,
            "after_pss_kb": after,
            "warm_pss_growth_pct": round((after - before) / before * 100.0, 2) if before else 0.0,
            "steady_pss_growth_pct": round((after - pss_series[0][1]) / pss_series[0][1] * 100.0, 2) if pss_series else 0.0,
            "pss_series_kb": pss_series,
            "sentinel_unchanged": hashlib.sha256(sentinel.read_bytes()).hexdigest() == sentinel_hash,
            "user_document_unchanged": hashlib.sha256(document.read_bytes()).hexdigest() == document_hash,
            "residual_app_dirs": len(list(apps.iterdir())) - 1,
            "residual_exports": len(exports),
            "residual_staging_dirs": len(list((manager / "staging").iterdir())) if (manager / "staging").exists() else 0,
            "staging_bytes": sum(item.stat().st_size for item in (manager / "staging").rglob("*") if item.is_file()) if (manager / "staging").exists() else 0,
            "orphan_install_rows": orphan_rows,
        }
        print("APPIMAGE_SOAK_RESULT " + json.dumps(result, sort_keys=True), flush=True)
        assert result["sentinel_unchanged"] and result["user_document_unchanged"]
        assert result["residual_app_dirs"] == 0 and result["residual_exports"] == 0
        assert result["residual_staging_dirs"] <= 16 and result["orphan_install_rows"] == 0
        assert result["staging_bytes"] <= 64 * 1024 * 1024
        assert result["warm_pss_growth_pct"] <= 20.0
        assert result["steady_pss_growth_pct"] <= 5.0
        print("APPIMAGE_SOAK_PASS", flush=True)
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
        shutil.rmtree(root, ignore_errors=True)
        shutil.rmtree(staged_dir, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
