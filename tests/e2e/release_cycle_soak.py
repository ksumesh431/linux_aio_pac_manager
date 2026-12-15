#!/usr/bin/env python3
import hashlib
import json
import math
import os
import shutil
import sqlite3
import statistics
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
os.environ.setdefault("AIO_DESKTOP_BIN", str(ROOT / "dist/build/root/usr/bin/aio-pac-manager"))
sys.path.insert(0, str(ROOT / "tests/e2e"))
sys.path.insert(0, str(ROOT / "tests/fixtures/network"))
import selection_live as live  # noqa: E402
import seed_selection  # noqa: E402

CYCLES = int(os.environ.get("AIO_CYCLES", "50"))


def db_scalar(database, query, params=()):
    con = sqlite3.connect(database, timeout=30)
    try:
        return con.execute(query, params).fetchone()
    finally:
        con.close()


def tree_pss(root):
    app_real = os.path.realpath(live.APP)
    data_home = f"XDG_DATA_HOME={Path(root) / 'data'}".encode()
    app_pid = None
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            if os.path.realpath(entry / "exe") != app_real:
                continue
            if data_home in (entry / "environ").read_bytes():
                app_pid = int(entry.name)
                break
        except OSError:
            pass
    if app_pid is None:
        raise RuntimeError("app process not found")
    children = {}
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            stat = (entry / "stat").read_text()
            after = stat[stat.rfind(")") + 2 :].split()
            children.setdefault(int(after[1]), []).append(int(entry.name))
        except (OSError, ValueError, IndexError):
            continue
    total = 0
    pending = [app_pid]
    while pending:
        pid = pending.pop()
        pending.extend(children.get(pid, []))
        try:
            for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines():
                if line.startswith("Pss:"):
                    total += int(line.split()[1])
                    break
        except OSError:
            pass
    return total


def main():
    artifact = (ROOT / "tests/fixtures/network/clock.tar.gz").read_bytes()
    origin_a = live.OriginState("A", 18443)
    origin_b = live.OriginState("B", 18444)
    origin_a.latency_ms, origin_a.bytes_per_sec = 20, 512 * 1024
    origin_b.latency_ms, origin_b.bytes_per_sec = 120, 256 * 1024
    servers = [live.start_origin(origin_a, artifact), live.start_origin(origin_b, artifact)]
    root = tempfile.mkdtemp(prefix="aio-s23-cycles-")
    manager = Path(root) / "data" / "com.kp.aiopacmanager"
    database = manager / "aio-pac-manager.sqlite"
    applications = Path(root) / "data" / "applications"
    process = port = session = None
    try:
        process, port, session = live.start_driver(root, live.CERT)
        live.stop_driver(process, port, session)
        process = port = session = None
        seed_selection.seed(database)
        process, port, session = live.start_driver(root, live.CERT)
        apps = manager / "apps"
        sentinel = apps / "sentinel.txt"
        sentinel.write_bytes(b"unowned-sentinel")
        user_sentinel = manager / "user-data" / "document.txt"
        user_sentinel.write_bytes(b"preserved-document")
        sentinel_hash = hashlib.sha256(sentinel.read_bytes()).hexdigest()
        user_hash = hashlib.sha256(user_sentinel.read_bytes()).hexdigest()
        before_pss = tree_pss(root)
        times = []
        for index in range(CYCLES):
            started = time.time()
            live.execute(port, session, "location.href = '/'; return true;")
            live.wait_for_text(port, session, "Clock", timeout=120)
            live.wait_for_text(port, session, "Show 2 sources")
            live.click_text(port, session, "Install", exact=True)
            live.wait_for_text(port, session, "Cancel operation", timeout=120)
            end = time.time() + 120
            last = ""
            while time.time() < end:
                last = live.body_text(port, session)
                if "Source selection" in last:
                    break
                live.execute(port, session, "location.reload(); return true;")
                time.sleep(0.15)
            else:
                raise RuntimeError(f"review not reached: {last[:300]}")
            live.wait_for_text(port, session, "Review the plan")
            live.click_text(port, session, "Install", exact=True)
            live.wait_for_reloaded_text(port, session, "is ready in the library", timeout=180)
            active = db_scalar(database, "SELECT count(*) FROM installations WHERE state = 'installed'")[0]
            assert active == 1, f"cycle {index}: active={active}"
            live.execute(port, session, "location.href = '/installed'; return true;")
            live.wait_for_text(port, session, "Clock", timeout=60)
            live.click_text(port, session, "Remove…")
            live.wait_for_reloaded_text(port, session, "Review the plan", timeout=60)
            live.click_text(port, session, "Remove", exact=True)
            live.wait_for_reloaded_text(port, session, "Removed", timeout=180)
            active = db_scalar(database, "SELECT count(*) FROM installations WHERE state = 'installed'")[0]
            assert active == 0, f"cycle {index}: active={active}"
            assert sorted(p.name for p in apps.iterdir()) == ["sentinel.txt"], f"residual app dirs: {list(apps.iterdir())}"
            time.sleep(0.35)
            times.append(time.time() - started)
            if (index + 1) % 10 == 0:
                print(f"CYCLE_PROGRESS {index + 1}/{CYCLES} median_s={statistics.median(times):.2f}", flush=True)
        assert hashlib.sha256(sentinel.read_bytes()).hexdigest() == sentinel_hash
        assert hashlib.sha256(user_sentinel.read_bytes()).hexdigest() == user_hash
        time.sleep(30)
        after_pss = tree_pss(root)
        growth_pct = (after_pss - before_pss) / before_pss * 100.0 if before_pss else 0.0
        exports = list(applications.glob("com.kp.aiopacmanager.*.desktop")) if applications.exists() else []
        result = {
            "adapter": "portable-tar",
            "cycles": CYCLES,
            "median_cycle_s": round(statistics.median(times), 3),
            "p95_cycle_s": round(sorted(times)[math.ceil(0.95 * len(times)) - 1], 3),
            "min_cycle_s": round(min(times), 3),
            "max_cycle_s": round(max(times), 3),
            "before_pss_kb": before_pss,
            "after_pss_kb": after_pss,
            "warm_pss_growth_pct": round(growth_pct, 2),
            "sentinel_unchanged": True,
            "user_document_unchanged": True,
            "residual_app_dirs": 0,
            "residual_staging_dirs": len(list((manager / "staging").iterdir())),
            "residual_staging_bytes": sum(f.stat().st_size for f in (manager / "staging").rglob("*") if f.is_file()),
            "staging_dirs_growth": len(list((manager / "staging").iterdir())),
            "residual_exports": len(exports),
            "orphan_install_rows": db_scalar(database, "SELECT count(*) FROM installations WHERE state != 'removed'")[0],
            "db_bytes": database.stat().st_size,
        }
        print("CYCLES_RESULT " + json.dumps(result, sort_keys=True), flush=True)
        assert growth_pct <= 10.0, f"warm PSS grew {growth_pct:.2f}%"
        assert result["residual_staging_dirs"] == 0, (
            f"staging residue grew to {result['residual_staging_dirs']} dirs / "
            f"{result['residual_staging_bytes']} bytes"
        )
        assert result["residual_exports"] == 0, f"residual desktop exports: {exports}"
        assert result["orphan_install_rows"] == 0, f"orphan installation rows: {result['orphan_install_rows']}"
        print("CYCLES_50_PASS", flush=True)
    finally:
        if process is not None:
            live.stop_driver(process, port, session)
        for server in servers:
            server.shutdown()
            server.server_close()
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    main()
