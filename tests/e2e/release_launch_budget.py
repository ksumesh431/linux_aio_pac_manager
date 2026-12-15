#!/usr/bin/env python3
import json
import math
import os
import shutil
import statistics
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
os.environ.setdefault("AIO_DESKTOP_BIN", str(ROOT / "dist/build/root/usr/bin/aio-pac-manager"))
sys.path.insert(0, str(ROOT / "tests/e2e"))
import search_journey as journey  # noqa: E402


def percentile(values, fraction):
    ordered = sorted(values)
    rank = max(1, math.ceil(fraction * len(ordered)))
    return ordered[min(rank - 1, len(ordered) - 1)]


def one_launch(root):
    start = time.time()
    process = port = session = None
    try:
        process, port, session = journey.start_driver(root)
        elapsed = time.time() - start
        return elapsed
    finally:
        if process is not None:
            journey.stop_driver(process, port, session)


def main():
    cold = []
    first_migration = None
    cold_roots = []
    try:
        for index in range(20):
            root = tempfile.mkdtemp(prefix="aio-s23-cold-")
            cold_roots.append(root)
            elapsed = one_launch(root)
            if index == 0:
                first_migration = elapsed
            cold.append(elapsed)
            print(f"COLD {index + 1}/20 seconds={elapsed:.3f}", flush=True)
        warm_root = tempfile.mkdtemp(prefix="aio-s23-warm-")
        cold_roots.append(warm_root)
        warmup = one_launch(warm_root)
        print(f"WARM_WARMUP seconds={warmup:.3f}", flush=True)
        warm = []
        for index in range(20):
            elapsed = one_launch(warm_root)
            warm.append(elapsed)
            print(f"WARM {index + 1}/20 seconds={elapsed:.3f}", flush=True)
        cold_p95 = percentile(cold, 0.95)
        warm_p95 = percentile(warm, 0.95)
        result = {
            "cold_samples": 20,
            "cold_median_s": round(statistics.median(cold), 3),
            "cold_p95_s": round(cold_p95, 3),
            "cold_min_s": round(min(cold), 3),
            "cold_max_s": round(max(cold), 3),
            "first_migration_launch_s": round(first_migration, 3),
            "warm_samples": 20,
            "warm_median_s": round(statistics.median(warm), 3),
            "warm_p95_s": round(warm_p95, 3),
            "warm_min_s": round(min(warm), 3),
            "warm_max_s": round(max(warm), 3),
            "cold_series_s": [round(value, 3) for value in cold],
            "warm_series_s": [round(value, 3) for value in warm],
        }
        print("LAUNCH_BUDGET " + json.dumps(result, sort_keys=True), flush=True)
        if cold_p95 > 3.0:
            raise AssertionError(f"cold p95 exceeded 3s: {cold_p95:.3f}")
        if warm_p95 > 1.5:
            raise AssertionError(f"warm p95 exceeded 1.5s: {warm_p95:.3f}")
        print("LAUNCH_BUDGET_PASS", flush=True)
    finally:
        for root in cold_roots:
            shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    main()
