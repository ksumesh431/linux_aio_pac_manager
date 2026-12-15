#!/usr/bin/env python3
"""Provider-level 50-cycle Flatpak install/remove soak.

Uses a local signed fixture repository and an isolated XDG root. It does not
launch the application, so it records refs, exports, runtime retention and
unrelated system inventory rather than process-tree PSS.
"""

import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

CYCLES = int(os.environ.get("AIO_CYCLES", "50"))
REFERENCE = os.environ.get("AIO_FLATPAK_REF", "app/org.example.Clock/x86_64/master")
RUNTIME = os.environ.get("AIO_FLATPAK_RUNTIME", "runtime/org.example.Platform/x86_64/master")
REPO_URL = os.environ.get("AIO_FLATPAK_REPO_URL")
GPG_KEY = os.environ.get("AIO_FLATPAK_GPG_KEY")


def flatpak(root, *args):
    environment = dict(
        os.environ,
        XDG_DATA_HOME=str(root / "data"),
        XDG_CONFIG_HOME=str(root / "config"),
        XDG_CACHE_HOME=str(root / "cache"),
    )
    return subprocess.check_output(["flatpak", "--user", *args], env=environment, text=True, stderr=subprocess.STDOUT)


def refs(root, kind):
    return [line for line in flatpak(root, "list", kind, "--columns=ref").splitlines() if line]


def main() -> int:
    if not REPO_URL or not GPG_KEY:
        print("AIO_FLATPAK_REPO_URL and AIO_FLATPAK_GPG_KEY are required", file=sys.stderr)
        return 1
    root = Path(tempfile.mkdtemp(prefix="aio-flatpak-soak-"))
    system_before = subprocess.check_output(["flatpak", "--system", "list", "--columns=ref"], text=True)
    timings = []
    try:
        flatpak(root, "remote-add", "--gpg-import", GPG_KEY, "fixture", REPO_URL)
        flatpak(root, "install", "-y", "--noninteractive", "fixture", RUNTIME)
        for index in range(CYCLES):
            started = time.monotonic()
            flatpak(root, "install", "-y", "--noninteractive", "fixture", REFERENCE)
            installed = refs(root, "--app")
            assert installed == [REFERENCE.removeprefix("app/")], f"cycle {index}: {installed}"
            exports = list((root / "data/flatpak/exports/share/applications").glob("*.desktop"))
            assert [item.name for item in exports] == ["org.example.Clock.desktop"], exports
            flatpak(root, "uninstall", "-y", REFERENCE)
            assert refs(root, "--app") == [], f"cycle {index}: app ref survived"
            assert not list((root / "data/flatpak/exports/share/applications").glob("*.desktop"))
            assert refs(root, "--runtime") == [RUNTIME.removeprefix("runtime/")], f"cycle {index}: runtime changed"
            assert not list((root / "data/flatpak/app").glob("*")), f"cycle {index}: residual app dirs"
            timings.append(time.monotonic() - started)
            if (index + 1) % 10 == 0:
                print(f"CYCLE_PROGRESS {index + 1}/{CYCLES} median_s={sorted(timings)[len(timings) // 2]:.2f}", flush=True)
        system_after = subprocess.check_output(["flatpak", "--system", "list", "--columns=ref"], text=True)
        result = {
            "adapter": "flatpak",
            "cycles": CYCLES,
            "median_cycle_s": round(sorted(timings)[len(timings) // 2], 3),
            "min_cycle_s": round(min(timings), 3),
            "max_cycle_s": round(max(timings), 3),
            "runtime_retained": refs(root, "--runtime") == [RUNTIME.removeprefix("runtime/")],
            "residual_app_refs": len(refs(root, "--app")),
            "residual_exports": len(list((root / "data/flatpak/exports/share/applications").glob("*.desktop"))),
            "residual_app_dirs": len(list((root / "data/flatpak/app").glob("*"))),
            "system_inventory_unchanged": system_before == system_after,
        }
        print("FLATPAK_SOAK_RESULT " + json.dumps(result, sort_keys=True), flush=True)
        assert result["runtime_retained"] and result["residual_app_refs"] == 0
        assert result["residual_exports"] == 0 and result["residual_app_dirs"] == 0
        assert result["system_inventory_unchanged"], "system Flatpak inventory changed"
        print("FLATPAK_SOAK_PASS", flush=True)
        return 0
    finally:
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
