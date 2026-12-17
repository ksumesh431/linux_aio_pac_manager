#!/usr/bin/env python3
"""Native X05 loaded-list memory growth measurement for Installed updates."""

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
os.environ.setdefault("AIO_DESKTOP_BIN", str(ROOT / "target" / "release" / "desktop"))
sys.path.insert(0, str(ROOT / "tests" / "e2e"))
import search_budget as budget  # noqa: E402
import search_journey as journey  # noqa: E402


def seed(database: Path, rows: int = 500) -> None:
    connection = sqlite3.connect(database, timeout=30)
    try:
        connection.execute("PRAGMA busy_timeout=30000")
        with connection:
            for index in range(rows):
                key = f"{index:032x}"
                connection.execute(
                    """INSERT INTO installations
                    (public_key, ownership_key, app_key, provider, profile, native_id, version, arch,
                     channel, display_name, state, revision, source_key, source_revision, origin_json,
                     artifact_pin, created_by_operation_key, locator_json, receipt_json, receipt_digest,
                     installed_at, removed_at, last_observed_at, problem_code, created_at, updated_at,
                     update_binding_json)
                    VALUES (?, ?, ?, 'tar', 'portable', ?, '1.9.0', 'x86_64', 'stable', ?, 'installed',
                            1, NULL, NULL, '{"kind":"file","label":"Fixture"}', ?, ?, NULL, NULL, NULL,
                            CURRENT_TIMESTAMP, NULL, NULL, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, NULL)""",
                    (
                        key,
                        f"slot-{index}",
                        f"app-{index}",
                        f"org.example.Clock{index}",
                        f"Clock {index}",
                        f"{index:064x}",
                        f"{index + 1:032x}",
                    ),
                )
                connection.execute(
                    """INSERT INTO installation_updates
                    (installation_key, receipt_generation, receipt_digest, stream_digest, checked_at,
                     verified_at, valid_until, status, reason_code, last_error_code, source_key,
                     source_revision, generation, offer_key, candidate_version, artifact_pin,
                     decision_digest, created_at, updated_at)
                    VALUES (?, 0, NULL, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP,
                            '2099-01-01 00:00:00', 'available', NULL, NULL, NULL, NULL, NULL, NULL,
                            '2.0.0', ?, ?, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)""",
                    (key, f"{index:064x}", f"{index + 7:064x}"),
                )
    finally:
        connection.close()


def sample_series(root: Path, count: int = 8, interval: float = 1.5) -> list[int]:
    totals = []
    for index in range(count):
        total, _, _, _ = budget.pss_sample(str(root))
        totals.append(total)
        if index + 1 < count:
            time.sleep(interval)
    return totals


def main() -> int:
    root = Path(tempfile.mkdtemp(prefix="aio-s27-list-"))
    process = port = session = None
    try:
        process, port, session = journey.start_driver(str(root))
        journey.stop_driver(process, port, session)
        process = port = session = None
        database = root / "data" / "com.kp.aiopacmanager" / "aio-pac-manager.sqlite"
        seed(database)
        process, port, session = journey.start_driver(str(root))
        time.sleep(3)
        empty = sample_series(root)
        journey.execute(port, session, "location.href = '/installed'; return true;")
        journey.wait_for_text(port, session, "Clock 0", timeout=60)
        journey.wait_for_text(port, session, "Updates (500)", timeout=60)
        time.sleep(2)
        loaded = sample_series(root)
        empty_median = statistics.median(empty)
        loaded_median = statistics.median(loaded)
        delta_kb = loaded_median - empty_median
        result = {
            "rows": 500,
            "page_rows": 30,
            "empty_samples": len(empty),
            "loaded_samples": len(loaded),
            "empty_median_kb": empty_median,
            "loaded_median_kb": loaded_median,
            "delta_kb": delta_kb,
            "delta_mib": round(delta_kb / 1024, 2),
            "loaded_max_kb": max(loaded),
        }
        print("INSTALLED_LIST_BUDGET " + json.dumps(result, sort_keys=True), flush=True)
        if delta_kb > 64 * 1024:
            raise AssertionError(f"loaded Installed list grew by {delta_kb / 1024:.2f} MiB")
        print("INSTALLED_LIST_BUDGET_PASS", flush=True)
        return 0
    finally:
        if process is not None:
            journey.stop_driver(process, port, session)
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
