#!/usr/bin/env python3
"""Write release provenance, SHA-256 checksums and detached OpenPGP signatures."""

from __future__ import annotations

import datetime as dt
import hashlib
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def run(args, *, capture=False, env=None):
    print("+", " ".join(str(arg) for arg in args))
    result = subprocess.run(args, cwd=ROOT, env=env, text=True, capture_output=capture)
    if result.returncode != 0:
        if capture:
            print(result.stdout)
            print(result.stderr, file=sys.stderr)
        raise SystemExit(result.returncode)
    return result.stdout.strip() if capture else None


def version_from_cargo() -> str:
    for line in (ROOT / "Cargo.toml").read_text().splitlines():
        if line.strip().startswith("version") and "=" in line:
            return line.split("=", 1)[1].strip().strip('"')
    raise SystemExit("no version in Cargo.toml")


def main() -> int:
    key = os.environ.get("AIO_SIGNING_KEY_ID")
    if not key:
        raise SystemExit("AIO_SIGNING_KEY_ID must name the release signing key")
    version = version_from_cargo()
    revision = run(["git", "rev-parse", "HEAD"], capture=True)
    epoch = int(os.environ.get("AIO_SOURCE_DATE_EPOCH") or run(["git", "show", "-s", "--format=%ct", "HEAD"], capture=True))
    build_info_path = DIST / "build/root/usr/share/doc/aio-pac-manager/build-info.json"
    build_info = json.loads(build_info_path.read_text()) if build_info_path.is_file() else {}

    packages = sorted(
        path
        for path in DIST.iterdir()
        if path.is_file()
        and (
            path.name.endswith(".deb")
            or path.name.endswith(".rpm")
            or path.name.endswith(".pkg.tar.zst")
        )
    )
    if not packages:
        raise SystemExit("no package artifacts found in dist/")
    candidate = {
        package.name: {"bytes": package.stat().st_size, "sha256": sha256_file(package)}
        for package in packages
    }
    provenance = {
        "schema": 1,
        "name": "AIO PAC Manager",
        "version": version,
        "revision": revision,
        "sourceDateEpoch": epoch,
        "builtAt": dt.datetime.fromtimestamp(epoch, dt.UTC).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "build": build_info,
        "artifacts": candidate,
    }
    provenance_path = DIST / "provenance.json"
    provenance_path.write_text(json.dumps(provenance, indent=2, sort_keys=True) + "\n")

    # Remove previous signatures and checksum files before signing a fresh set.
    for path in DIST.iterdir():
        if path.is_file() and (path.name.endswith(".asc") or path.name == "SHA256SUMS"):
            path.unlink()
    signable = packages + [
        path
        for path in [DIST / "SBOM.cdx.json", provenance_path, DIST / "RELEASE-NOTES.md"]
        if path.is_file()
    ]
    checksum_lines = []
    for path in sorted(signable, key=lambda item: item.name):
        checksum_lines.append(f"{sha256_file(path)}  {path.name}\n")
    sums = DIST / "SHA256SUMS"
    sums.write_text("".join(checksum_lines))
    env = dict(os.environ, SOURCE_DATE_EPOCH=str(epoch))
    passphrase = os.environ.get("AIO_SIGNING_PASSPHRASE")
    passphrase_file = None
    if passphrase:
        handle, passphrase_file = tempfile.mkstemp(prefix="aio-signing-", text=True)
        with os.fdopen(handle, "w") as secret:
            secret.write(passphrase)
        os.chmod(passphrase_file, 0o600)
    try:
        for path in signable + [sums]:
            output = path.with_name(path.name + ".asc")
            if output.exists():
                output.unlink()
            command = [
                "gpg",
                "--batch",
                "--yes",
                "--armor",
                "--detach-sign",
                "--local-user",
                key,
            ]
            if passphrase_file:
                command += ["--pinentry-mode", "loopback", "--passphrase-file", passphrase_file]
            command += ["--output", str(output), str(path)]
            run(command, env=env)
            run(["gpg", "--batch", "--verify", str(output), str(path)], capture=True)
    finally:
        if passphrase_file:
            os.unlink(passphrase_file)
    public_key = run(["gpg", "--armor", "--export", key], capture=True)
    if not public_key:
        raise SystemExit("the release public key could not be exported")
    (DIST / "release-public.asc").write_text(public_key)
    print(f"finalized {len(packages)} packages")
    for line in checksum_lines:
        print(line.strip())
    return 0


if __name__ == "__main__":
    sys.exit(main())
