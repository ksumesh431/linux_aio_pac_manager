#!/usr/bin/env python3
"""Build the staged runtime tree, Debian reference package, SBOM and build metadata.

The staged root and deterministic root tarball are reused by the RPM and Arch
packaging helpers. Signing and checksum publication happen in finalize-release.py.
"""

from __future__ import annotations

import datetime as dt
import gzip
import hashlib
import json
import os
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PACKAGING = ROOT / "packaging"
DIST = ROOT / "dist"
BUILD = DIST / "build"


def run(args, *, cwd=ROOT, env=None, capture=False):
    print("+", " ".join(str(arg) for arg in args))
    result = subprocess.run(
        args,
        cwd=cwd,
        env=env,
        text=True,
        capture_output=capture,
    )
    if result.returncode != 0:
        if capture:
            print(result.stdout)
            print(result.stderr, file=sys.stderr)
        raise SystemExit(result.returncode)
    return result.stdout.strip() if capture else None


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def parse_version(text: str, path: str) -> str:
    for line in text.splitlines():
        if line.strip().startswith("version") and "=" in line:
            return line.split("=", 1)[1].strip().strip('"')
    raise SystemExit(f"no version in {path}")


def check_versions() -> str:
    cargo = (ROOT / "Cargo.toml").read_text()
    version = parse_version(cargo, "Cargo.toml")
    tauri = json.loads((ROOT / "tauri.conf.json").read_text())
    if tauri.get("version") != version:
        raise SystemExit(f"tauri.conf.json version {tauri.get('version')} != Cargo {version}")
    lock = (ROOT / "Cargo.lock").read_text()
    marker = 'name = "linux_aio_pac_manager"\nversion = "'
    index = lock.find(marker)
    if index < 0:
        raise SystemExit("Cargo.lock lacks the application package")
    lock_version = lock[index + len(marker) :].split('"', 1)[0]
    if lock_version != version:
        raise SystemExit(f"Cargo.lock version {lock_version} != Cargo {version}")
    return version


def revision_info() -> tuple[str, bool, int]:
    revision = run(["git", "rev-parse", "HEAD"], capture=True)
    dirty = bool(run(["git", "status", "--porcelain"], capture=True))
    if dirty and os.environ.get("AIO_ALLOW_DIRTY") != "1":
        raise SystemExit("the working tree is dirty; commit first or set AIO_ALLOW_DIRTY=1")
    epoch_text = os.environ.get("AIO_SOURCE_DATE_EPOCH") or run(
        ["git", "show", "-s", "--format=%ct", "HEAD"], capture=True
    )
    return revision, dirty, int(epoch_text)


def set_tree_metadata(root: Path, epoch: int) -> None:
    for path in sorted(root.rglob("*"), key=lambda item: len(item.parts), reverse=True):
        if path.is_symlink():
            os.utime(path, (epoch, epoch), follow_symlinks=False)
        elif path.is_dir():
            path.chmod(0o755)
            os.utime(path, (epoch, epoch))
        elif path.is_file():
            mode = 0o755 if path.stat().st_mode & 0o111 else 0o644
            path.chmod(mode)
            os.utime(path, (epoch, epoch))
    root.chmod(0o755)
    os.utime(root, (epoch, epoch))


def write_release_doc(target: Path, version: str, revision: str, date: str) -> None:
    template = (PACKAGING / "README.release.md.in").read_text()
    target.write_text(template.replace("@VERSION@", version).replace("@REVISION@", revision[:12]).replace("@DATE@", date))


def build_sbom(version: str, epoch: int) -> dict:
    metadata = json.loads(
        run(
            ["cargo", "metadata", "--locked", "--format-version", "1", "--features", "flatpak"],
            capture=True,
        )
    )
    components = []
    seen = set()
    for package in metadata.get("packages", []):
        key = ("cargo", package.get("name"), package.get("version"))
        if key in seen:
            continue
        seen.add(key)
        component = {
            "type": "library",
            "bom-ref": f"cargo:{package['name']}@{package['version']}",
            "name": package["name"],
            "version": package["version"],
            "purl": f"pkg:cargo/{package['name']}@{package['version']}",
            "properties": [{"name": "ecosystem", "value": "cargo"}],
            "externalReferences": [{"type": "vcs", "url": "https://crates.io/crates/" + package["name"]}],
        }
        license_name = package.get("license")
        if license_name:
            component["licenses"] = [{"expression": license_name}]
        components.append(component)

    lock = json.loads((ROOT / "package-lock.json").read_text())
    for path, package in sorted(lock.get("packages", {}).items()):
        if not path:
            continue
        if "version" not in package:
            continue
        name = path.split("node_modules/")[-1]
        key = ("npm", name, package["version"])
        if key in seen:
            continue
        seen.add(key)
        component = {
            "type": "library",
            "bom-ref": f"npm:{name}@{package['version']}",
            "name": name,
            "version": package["version"],
            "purl": f"pkg:npm/{name.replace('@', '%40')}@{package['version']}",
            "properties": [{"name": "ecosystem", "value": "npm"}],
        }
        if package.get("license"):
            component["licenses"] = [{"expression": package["license"]}]
        components.append(component)

    return {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {
            "timestamp": dt.datetime.fromtimestamp(epoch, dt.UTC).strftime("%Y-%m-%dT%H:%M:%SZ"),
            "tools": {
                "components": [
                    {
                        "type": "application",
                        "name": "packaging/build-release.py",
                        "version": version,
                    }
                ]
            },
            "component": {
                "type": "application",
                "bom-ref": f"pkg:generic/aio-pac-manager@{version}",
                "name": "AIO PAC Manager",
                "version": version,
                "licenses": [{"expression": "MIT"}],
            },
        },
        "components": components,
    }


def write_root_tarball(root: Path, target: Path, epoch: int) -> None:
    with target.open("wb") as raw:
        with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=epoch) as compressed:
            with tarfile.open(fileobj=compressed, mode="w") as archive:
                for path in sorted(root.rglob("*"), key=lambda item: item.relative_to(root).as_posix()):
                    arcname = path.relative_to(root).as_posix()
                    info = archive.gettarinfo(str(path), arcname=arcname)
                    info.uid = 0
                    info.gid = 0
                    info.uname = "root"
                    info.gname = "root"
                    info.mtime = epoch
                    if path.is_file() and not path.is_symlink():
                        with path.open("rb") as handle:
                            archive.addfile(info, handle)
                    else:
                        archive.addfile(info)


def shlib_depends(binary: Path) -> str:
    with tempfile.TemporaryDirectory(prefix="aio-deb-shlibs-") as scratch:
        work = Path(scratch)
        (work / "debian").mkdir()
        (work / "debian/control").write_text(
            "Source: aio-pac-manager\n"
            "Section: utils\n"
            "Priority: optional\n"
            "Maintainer: AIO PAC Manager maintainers <maintainers@example.invalid>\n"
            "Package: aio-pac-manager\n"
            "Architecture: amd64\n"
            "Depends: ${shlibs:Depends}\n"
        )
        clean_env = dict(os.environ)
        clean_env.pop("LD_LIBRARY_PATH", None)
        output = run(["dpkg-shlibdeps", "-O", f"-e{binary}"], cwd=work, env=clean_env, capture=True)
    for line in output.splitlines():
        if line.startswith("shlibs:Depends="):
            return line.split("=", 1)[1].strip()
    raise SystemExit(f"dpkg-shlibdeps produced no dependency line: {output}")


def build_debian(version: str, root: Path, epoch: int) -> Path:
    with tempfile.TemporaryDirectory(prefix="aio-deb-stage-") as scratch:
        stage = Path(scratch) / "root"
        shutil.copytree(root, stage, symlinks=True)
        control_dir = stage / "DEBIAN"
        control_dir.mkdir()
        binary = root / "usr/lib/aio-pac-manager/aio-pac-manager"
        depends = shlib_depends(root / "usr/lib/aio-pac-manager/aio-pac-manager")
        extra = ["flatpak", "xdg-utils"]
        names = {part.strip().split(" ", 1)[0] for part in depends.split(",") if part.strip()}
        for package in extra:
            if package not in names:
                depends = f"{depends}, {package}" if depends else package
        installed_kib = sum(
            path.stat().st_size for path in root.rglob("*") if path.is_file() and not path.is_symlink()
        )
        installed_kib = max(1, (installed_kib + 1023) // 1024)
        control = (
            "Package: aio-pac-manager\n"
            f"Version: {version}-1\n"
            "Architecture: amd64\n"
            "Maintainer: AIO PAC Manager maintainers <maintainers@example.invalid>\n"
            f"Installed-Size: {installed_kib}\n"
            f"Depends: {depends}\n"
            "Recommends: podman\n"
            "Section: utils\n"
            "Priority: optional\n"
            "Homepage: https://github.com/ksumesh431/linux_aio_pac_manager\n"
            "Description: Install, launch and remove per-user Linux applications\n"
            " A lightweight per-user desktop application for Flatpak, AppImage, portable archives\n"
            " and isolated distribution-package profiles with verified receipts and recovery.\n"
        )
        (control_dir / "control").write_text(control)
        (control_dir / "control").chmod(0o644)
        os.utime(control_dir, (epoch, epoch))
        for path in sorted(stage.rglob("*"), key=lambda item: len(item.parts), reverse=True):
            if path.is_symlink():
                os.utime(path, (epoch, epoch), follow_symlinks=False)
            elif path.is_dir():
                path.chmod(0o755 if path != control_dir else 0o755)
                os.utime(path, (epoch, epoch))
            else:
                path.chmod(0o755 if path.stat().st_mode & 0o111 else 0o644)
                os.utime(path, (epoch, epoch))
        stage.chmod(0o755)
        os.utime(stage, (epoch, epoch))
        output = DIST / f"aio-pac-manager_{version}-1_amd64.deb"
        env = dict(os.environ, SOURCE_DATE_EPOCH=str(epoch))
        run(["dpkg-deb", "--root-owner-group", "--build", str(stage), str(output)], env=env)
        run(["dpkg-deb", "--info", str(output)])
        return output


def main() -> int:
    version = check_versions()
    revision, dirty, epoch = revision_info()
    date = dt.datetime.fromtimestamp(epoch, dt.UTC).strftime("%Y-%m-%d")
    env = dict(os.environ, SOURCE_DATE_EPOCH=str(epoch), CARGO_INCREMENTAL="0")

    skip_build = os.environ.get("AIO_SKIP_BUILD") == "1"
    if not skip_build:
        run(["npm", "run", "build"], env=env)
        run(["cargo", "build", "--locked", "--release", "--features", "flatpak", "--bin", "desktop"], env=env)
    binary = Path(os.environ.get("AIO_BINARY", str(ROOT / "target/release/desktop")))
    if not binary.is_file():
        raise SystemExit(f"release binary not found: {binary}")

    if DIST.exists():
        for entry in DIST.iterdir():
            if entry.name == ".gitkeep":
                continue
            if entry.is_dir():
                shutil.rmtree(entry)
            else:
                entry.unlink()
    else:
        DIST.mkdir()
    BUILD.mkdir(parents=True)

    root = BUILD / "root"
    runtime = root / "usr/lib/aio-pac-manager"
    (runtime / "public").mkdir(parents=True)
    (runtime / "resources").mkdir(parents=True)
    (root / "usr/bin").mkdir(parents=True)
    (root / "usr/share/applications").mkdir(parents=True)
    (root / "usr/share/icons/hicolor/64x64/apps").mkdir(parents=True)
    (root / "usr/share/metainfo").mkdir(parents=True)
    docs = root / "usr/share/doc/aio-pac-manager"
    docs.mkdir(parents=True)

    staged_binary = runtime / "aio-pac-manager"
    shutil.copy2(binary, staged_binary)
    original_size = staged_binary.stat().st_size
    run(["strip", "--strip-unneeded", str(staged_binary)])
    staged_binary.chmod(0o755)
    stripped_size = staged_binary.stat().st_size
    stripped_sha = sha256_file(staged_binary)
    os.symlink("../lib/aio-pac-manager/aio-pac-manager", root / "usr/bin/aio-pac-manager")

    shutil.copytree(ROOT / "public/build", runtime / "public/build")
    shutil.copy2(ROOT / "public/favicon.ico", runtime / "public/favicon.ico")
    shutil.copytree(ROOT / "resources/views", runtime / "resources/views")

    shutil.copy2(PACKAGING / "aio-pac-manager.desktop", root / "usr/share/applications/com.kp.aiopacmanager.desktop")
    shutil.copy2(ROOT / "icons/icon.png", root / "usr/share/icons/hicolor/64x64/apps/com.kp.aiopacmanager.png")
    shutil.copy2(PACKAGING / "com.kp.aiopacmanager.metainfo.xml", root / "usr/share/metainfo/com.kp.aiopacmanager.metainfo.xml")
    shutil.copy2(ROOT / "LICENSE.md", docs / "LICENSE.md")
    (docs / "copyright").write_text(
        "Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/\n"
        "Upstream-Name: AIO PAC Manager\n"
        "Source: https://github.com/ksumesh431/linux_aio_pac_manager\n"
        "\n"
        "Files: *\n"
        "Copyright: AIO PAC Manager maintainers\n"
        "License: MIT\n"
        + "\n".join(" " + line if line else " ." for line in (ROOT / "LICENSE.md").read_text().splitlines())
        + "\n"
    )
    write_release_doc(docs / "README.md", version, revision, date)
    write_release_doc(docs / "KNOWN-LIMITATIONS.md", version, revision, date)

    assets_dir = runtime / "public/build"
    asset_files = sorted(path for path in assets_dir.rglob("*") if path.is_file())
    build_info = {
        "schema": 1,
        "name": "AIO PAC Manager",
        "version": version,
        "revision": revision,
        "dirty": dirty,
        "builtAt": dt.datetime.fromtimestamp(epoch, dt.UTC).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "target": "x86_64-unknown-linux-gnu",
        "profile": "release",
        "features": ["flatpak"],
        "toolchain": {
            "rustc": run(["rustc", "--version"], capture=True),
            "cargo": run(["cargo", "--version"], capture=True),
            "node": run(["node", "--version"], capture=True),
            "npm": run(["npm", "--version"], capture=True),
        },
        "manifests": {
            "Cargo.lock": sha256_file(ROOT / "Cargo.lock"),
            "Cargo.toml": sha256_file(ROOT / "Cargo.toml"),
            "package.json": sha256_file(ROOT / "package.json"),
            "package-lock.json": sha256_file(ROOT / "package-lock.json"),
        },
        "binary": {
            "unstrippedBytes": original_size,
            "strippedBytes": stripped_size,
            "strippedSha256": stripped_sha,
        },
        "assets": {
            "count": len(asset_files),
            "bytes": sum(path.stat().st_size for path in asset_files),
            "manifestSha256": sha256_file(assets_dir / "manifest.json"),
        },
        "runtimeLayout": {
            "executable": "/usr/lib/aio-pac-manager/aio-pac-manager",
            "command": "/usr/bin/aio-pac-manager",
            "resources": "/usr/lib/aio-pac-manager/{public,resources}",
        },
    }
    (docs / "build-info.json").write_text(json.dumps(build_info, indent=2, sort_keys=True) + "\n")
    sbom = build_sbom(version, epoch)
    (docs / "sbom.cdx.json").write_text(json.dumps(sbom, indent=2, sort_keys=True) + "\n")
    (DIST / "SBOM.cdx.json").write_text(json.dumps(sbom, indent=2, sort_keys=True) + "\n")
    (DIST / "RELEASE-NOTES.md").write_text(
        (docs / "README.md").read_text()
        + "\n\n## Build metadata\n\n"
        + json.dumps(build_info, indent=2, sort_keys=True)
        + "\n"
    )

    set_tree_metadata(root, epoch)
    tarball = BUILD / f"aio-pac-manager-{version}-root.tar.gz"
    write_root_tarball(root, tarball, epoch)

    run(["desktop-file-validate", str(PACKAGING / "aio-pac-manager.desktop")])
    deb = build_debian(version, root, epoch)
    print(f"built {deb} sha256={sha256_file(deb)} bytes={deb.stat().st_size}")
    print(f"staged root {tarball} sha256={sha256_file(tarball)}")
    (BUILD / "root-tarball.txt").write_text(sha256_file(tarball) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
