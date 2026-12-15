#!/usr/bin/env python3
"""Native S20 X05 budget measurement for the 100k-offer / 50k-group catalog.

Measures empty and loaded process-tree PSS, the first native catalog load, and
the last-input-to-settled-results latency across 500 typed UI searches.
"""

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
import search_journey as journey  # noqa: E402

QUERIES = [
    "Clock",
    "clcok",
    "gmp",
    "c++",
    "café",
    "paint qt",
    "clok",
    "Clockwork",
    "Приложение",
    "музыка",
    "音乐",
    "Catalog Application 123",
    "Catalog Aplication 456",
    "Catalog",
    "Application 499",
    "Aplication",
    "Alarm",
    "Clocks",
    "GIMP",
    "Qt",
    "Café",
    "Приложение 020",
    "音乐应用 001",
    "Catalog Application 009",
    "zzzz-no-match",
]


def percentile(values, fraction):
    ordered = sorted(values)
    rank = max(1, math.ceil(fraction * len(ordered)))
    return ordered[min(rank - 1, len(ordered) - 1)]


def read_app_pid(root):
    data_home = str(Path(root) / "data")
    app_real = os.path.realpath(journey.APP)
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            cmdline = (entry / "cmdline").read_bytes().split(b"\0")
            if not cmdline or not cmdline[0]:
                continue
            argv0 = cmdline[0].decode("utf-8", "replace")
            if os.path.realpath(argv0) != app_real:
                continue
            environ = (entry / "environ").read_bytes()
            if f"XDG_DATA_HOME={data_home}".encode() in environ:
                return int(entry.name)
        except (OSError, ValueError):
            continue
    raise RuntimeError("manager process not found")


def process_tree(root):
    app_pid = read_app_pid(root)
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
    collected = []
    pending = [app_pid]
    while pending:
        pid = pending.pop()
        collected.append(pid)
        pending.extend(children.get(pid, []))
    return collected


def pss_sample(root):
    total = 0
    components = {}
    swap_pss = 0
    file_pss = 0
    for pid in process_tree(root):
        try:
            rollup = Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()
            fields = {}
            for line in rollup:
                key, _, value = line.partition(":")
                if key in {"Pss", "Pss_File", "SwapPss"}:
                    fields[key] = int(value.split()[0])
            pss = fields["Pss"]
            comm = Path(f"/proc/{pid}/comm").read_text().strip()
            components[comm] = components.get(comm, 0) + pss
            total += pss
            swap_pss += fields.get("SwapPss", 0)
            file_pss += fields.get("Pss_File", 0)
        except (OSError, KeyError, ValueError):
            continue
    if total == 0:
        raise RuntimeError("no PSS samples found for manager tree")
    return total, components, swap_pss, file_pss


def sample_series(root, settle_seconds, samples=12, interval=2.0):
    time.sleep(settle_seconds)
    totals = []
    swap_totals = []
    file_totals = []
    last_components = {}
    for index in range(samples):
        total, components, swap_pss, file_pss = pss_sample(root)
        totals.append(total)
        swap_totals.append(swap_pss)
        file_totals.append(file_pss)
        last_components = components
        if index + 1 < samples:
            time.sleep(interval)
    return {
        "samples": samples,
        "median_kb": statistics.median(totals),
        "p95_kb": percentile(totals, 0.95),
        "min_kb": min(totals),
        "max_kb": max(totals),
        "median_swap_pss_kb": statistics.median(swap_totals),
        "median_file_pss_kb": statistics.median(file_totals),
        "components_kb": last_components,
    }


def run_ui_series(port, session, count=500):
    timings = []
    for index in range(count):
        query = QUERIES[index % len(QUERIES)]
        journey.execute(
            port,
            session,
            """
            const element = document.querySelector('#catalog-search');
            const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
            window.__s20Start = performance.now();
            setter.call(element, arguments[0]);
            element.dispatchEvent(new Event('input', { bubbles: true }));
            element.dispatchEvent(new Event('change', { bubbles: true }));
            return true;
            """,
            [query],
        )
        expected = query.strip()
        deadline = time.time() + 6
        elapsed = None
        while time.time() < deadline:
            state = journey.execute(
                port,
                session,
                """
                const section = document.querySelector('[data-catalog-results]');
                return section ? {
                    query: section.getAttribute('data-filter-query') || '',
                    searching: section.getAttribute('data-searching'),
                    elapsed: performance.now() - window.__s20Start,
                } : null;
                """,
            )
            if state and state["query"] == expected and state["searching"] == "false":
                elapsed = state["elapsed"]
                break
            time.sleep(0.008)
        if elapsed is None:
            raise RuntimeError(f"typed search never settled: {query!r}")
        timings.append(elapsed)
        if (index + 1) % 100 == 0:
            print(f"TYPED_SEARCH_PROGRESS {index + 1}/{count}")
    return timings


def main() -> int:
    if not os.path.isfile(journey.APP):
        print(f"desktop binary not found: {journey.APP}", file=sys.stderr)
        return 1
    root = tempfile.mkdtemp(prefix="aio-s20-budget-")
    database = Path(root) / "data" / "com.kp.aiopacmanager" / "aio-pac-manager.sqlite"
    process = port = session = None
    try:
        process, port, session = journey.start_driver(root)
        empty_home = journey.wait_results(port, session, "", timeout=120, condition=lambda s: s["total"] == 0)
        print(f"EMPTY_HOME total={empty_home['total']} names={len(empty_home['names'])}")
        journey.note(port, session, "search-empty.png")
        empty = sample_series(root, settle_seconds=60)
        print(
            f"EMPTY_PSS kB median={empty['median_kb']} p95={empty['p95_kb']} "
            f"min={empty['min_kb']} max={empty['max_kb']} samples={empty['samples']} "
            f"file_pss_kb={empty['median_file_pss_kb']} swap_pss_kb={empty['median_swap_pss_kb']} "
            f"components={empty['components_kb']}"
        )
        journey.stop_driver(process, port, session)
        process = port = session = None

        fixture = journey.search_seed.seed(database, groups=50_000)
        print(f"SEEDED groups={fixture['groups']} offers={fixture['offers']}")

        launched = time.time()
        process, port, session = journey.start_driver(root)
        loaded_home = journey.wait_results(
            port,
            session,
            "",
            timeout=180,
            condition=lambda state: state["total"] == 50_000 and len(state["names"]) == 30,
        )
        first_load_seconds = time.time() - launched
        print(f"FIRST_LOAD seconds={first_load_seconds:.2f} total={loaded_home['total']}")
        journey.note(port, session, "search-loaded.png")

        warmup = journey.search(port, session, "clock")
        print(f"WARMUP total={warmup['total']} first={warmup['names'][:3]}")
        pre_series = sample_series(root, settle_seconds=15, samples=4, interval=1.0)
        print(
            f"LOADED_STEADY_PSS kB median={pre_series['median_kb']} p95={pre_series['p95_kb']} "
            f"min={pre_series['min_kb']} max={pre_series['max_kb']} samples={pre_series['samples']} "
            f"file_pss_kb={pre_series['median_file_pss_kb']} swap_pss_kb={pre_series['median_swap_pss_kb']} "
            f"components={pre_series['components_kb']}"
        )
        pre_delta = pre_series["median_kb"] - empty["median_kb"]
        print(f"LOADED_STEADY_EXTRA_PSS_MIB delta_median={pre_delta / 1024:.2f} limit_mib=64")
        timings = run_ui_series(port, session, count=500)
        p50 = statistics.median(timings)
        p95 = percentile(timings, 0.95)
        print(
            f"TYPED_SEARCH count={len(timings)} median_ms={p50:.2f} p95_ms={p95:.2f} "
            f"min_ms={min(timings):.2f} max_ms={max(timings):.2f}"
        )
        if p95 > 300.0:
            raise AssertionError(f"last input to settled results p95 exceeded 300 ms: {p95:.2f}")

        loaded = sample_series(root, settle_seconds=30)
        delta = loaded["median_kb"] - empty["median_kb"]
        print(
            f"LOADED_PSS kB median={loaded['median_kb']} p95={loaded['p95_kb']} "
            f"min={loaded['min_kb']} max={loaded['max_kb']} samples={loaded['samples']} "
            f"file_pss_kb={loaded['median_file_pss_kb']} swap_pss_kb={loaded['median_swap_pss_kb']} "
            f"components={loaded['components_kb']}"
        )
        print(f"EXTRA_PSS_MIB delta_median={delta / 1024:.2f} limit_mib=64")
        if delta > 64 * 1024:
            raise AssertionError(f"extra steady PSS exceeded 64 MiB: {delta / 1024:.2f} MiB")
        print("SEARCH_BUDGET_PASS")
        return 0
    finally:
        if process is not None:
            journey.stop_driver(process, port, session)
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"SEARCH_BUDGET_FAIL: {error}", file=sys.stderr, flush=True)
        raise
