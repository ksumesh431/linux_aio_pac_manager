#!/usr/bin/env python3
import json
import math
import os
import signal
import statistics
import sys
import time
from pathlib import Path

APP_REAL = os.environ.get("AIO_APP_REAL", "/usr/lib/aio-pac-manager/aio-pac-manager")
DATA_DIR = Path(os.environ.get("AIO_DATA_DIR", str(Path.home() / ".local/share/com.kp.aiopacmanager")))
SETTLE = float(os.environ.get("AIO_IDLE_SETTLE", "60"))
DURATION = float(os.environ.get("AIO_IDLE_DURATION", "300"))
INTERVAL = float(os.environ.get("AIO_IDLE_INTERVAL", "5"))
HZ = os.sysconf(os.sysconf_names["SC_CLK_TCK"])


def find_app_pid():
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            if os.path.realpath(entry / "exe") == os.path.realpath(APP_REAL):
                return int(entry.name)
        except OSError:
            pass
    return None


def tree(root_pid):
    children = {}
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            stat = (entry / "stat").read_text()
            after = stat[stat.rfind(")") + 2 :].split()
            parent = int(after[1])
            children.setdefault(parent, []).append(int(entry.name))
        except (OSError, ValueError, IndexError):
            continue
    out = []
    pending = [root_pid]
    while pending:
        pid = pending.pop()
        out.append(pid)
        pending.extend(children.get(pid, []))
    return out


def sample(root_pid):
    total_pss = 0
    total_ticks = 0
    components = {}
    fds = 0
    threads = 0
    for pid in tree(root_pid):
        try:
            lines = Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()
            pss = next(int(line.split()[1]) for line in lines if line.startswith("Pss:"))
            comm = Path(f"/proc/{pid}/comm").read_text().strip()
            components[comm] = components.get(comm, 0) + pss
            total_pss += pss
        except (OSError, StopIteration, ValueError):
            continue
        try:
            stat = Path(f"/proc/{pid}/stat").read_text()
            after = stat[stat.rfind(")") + 2 :].split()
            total_ticks += int(after[11]) + int(after[12])
            fds += len(list(Path(f"/proc/{pid}/fd").iterdir()))
            threads += len(list(Path(f"/proc/{pid}/task").iterdir()))
        except (OSError, ValueError, IndexError):
            pass
    return {"pss": total_pss, "ticks": total_ticks, "components": components, "fds": fds, "threads": threads}


def tree_size(path):
    total = 0
    if not path.exists():
        return 0
    for root, _dirs, files in os.walk(path):
        for name in files:
            try:
                total += os.path.getsize(os.path.join(root, name))
            except OSError:
                pass
    return total


def percentile(values, fraction):
    ordered = sorted(values)
    rank = max(1, math.ceil(fraction * len(ordered)))
    return ordered[min(rank - 1, len(ordered) - 1)]


def main():
    end = time.time() + 30
    pid = None
    while time.time() < end:
        pid = find_app_pid()
        if pid:
            break
        time.sleep(0.2)
    if not pid:
        raise SystemExit("manager process not found")
    print(f"APP_PID={pid} SETTLE={SETTLE} DURATION={DURATION} INTERVAL={INTERVAL}", flush=True)
    time.sleep(SETTLE)
    start = time.time()
    samples = []
    while time.time() - start < DURATION:
        t = time.time()
        data = sample(pid)
        data["t"] = t - start
        samples.append(data)
        remaining = DURATION - (time.time() - start)
        if remaining <= 0:
            break
        time.sleep(min(INTERVAL, remaining))
    pss = [s["pss"] for s in samples]
    elapsed = samples[-1]["t"] - samples[0]["t"]
    cpu_percent = 0.0
    if elapsed > 0:
        ticks = samples[-1]["ticks"] - samples[0]["ticks"]
        cpu_percent = ticks / HZ / elapsed * 100.0
    print(
        "IDLE_RESULT "
        + json.dumps(
            {
                "samples": len(samples),
                "pss_median_kb": statistics.median(pss),
                "pss_p95_kb": percentile(pss, 0.95),
                "pss_min_kb": min(pss),
                "pss_max_kb": max(pss),
                "mean_cpu_percent_one_core": round(cpu_percent, 4),
                "components_kb": samples[-1]["components"],
                "fds": samples[-1]["fds"],
                "threads": samples[-1]["threads"],
                "db_bytes": (DATA_DIR / "aio-pac-manager.sqlite").stat().st_size if (DATA_DIR / "aio-pac-manager.sqlite").exists() else 0,
                "manager_tree_bytes": tree_size(DATA_DIR),
                "samples_series_kb": pss,
            },
            sort_keys=True,
        ),
        flush=True,
    )


if __name__ == "__main__":
    main()
