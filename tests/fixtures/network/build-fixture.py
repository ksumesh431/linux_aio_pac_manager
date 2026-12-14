#!/usr/bin/env python3
"""Build deterministic test-only F07 HTTPS origins fixture material.

This CA, server certificate and portable tar are test only. They must never be
trusted by a production build; tests inject ca.pem with SSL_CERT_FILE or a test
client root. The tar contains the original launch-probe AppRun plus bounded
deterministic padding so Range probes can read >= 16 KiB and the full artifact
exceeds the 64 KiB per-origin probe cap.
"""

from __future__ import annotations

import gzip
import hashlib
import io
import os
import subprocess
import tarfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
OUT = Path(__file__).resolve().parent


def deterministic_padding(size: int = 128 * 1024) -> bytes:
    output = bytearray()
    counter = 0
    while len(output) < size:
        output.extend(hashlib.sha256(f"aio-pac-selection-padding:{counter}".encode()).digest())
        counter += 1
    return bytes(output[:size])


def build_artifact() -> Path:
    launcher = ROOT / "tests" / "fixtures" / "launch-probe"
    desktop = b"[Desktop Entry]\nType=Application\nName=Clock\nExec=AppRun\nIcon=clock.png\n"
    png = bytes.fromhex(
        "89504e470d0a1a0a0000000d49484452000000010000000108060000001f15c489"
        "0000000a49444154789c63000100000500010d0a2db40000000049454e44ae426082"
    )
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w") as archive:
        for name, data, mode in [
            ("AppRun", launcher.read_bytes(), 0o755),
            ("data.txt", b"clock\n", 0o644),
            ("clock.desktop", desktop, 0o644),
            ("clock.png", png, 0o644),
            ("padding.bin", deterministic_padding(), 0o644),
        ]:
            info = tarfile.TarInfo(name)
            info.size = len(data)
            info.mode = mode
            info.mtime = 0
            info.uid = 0
            info.gid = 0
            archive.addfile(info, io.BytesIO(data))
    destination = OUT / "clock.tar.gz"
    with destination.open("wb") as handle:
        with gzip.GzipFile(filename="", mode="wb", fileobj=handle, mtime=0, compresslevel=9) as compressed:
            compressed.write(raw.getvalue())
    return destination


def run(*args: str) -> None:
    subprocess.run(args, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def build_certificates() -> None:
    ca_key = OUT / "ca.key"
    ca_cert = OUT / "ca.pem"
    server_key = OUT / "server.key"
    server_csr = OUT / "server.csr"
    server_cert = OUT / "server.pem"
    ext = OUT / "server.ext"
    ext.write_text(
        "basicConstraints=critical,CA:FALSE\n"
        "keyUsage=critical,digitalSignature,keyEncipherment\n"
        "extendedKeyUsage=serverAuth\n"
        "subjectKeyIdentifier=hash\n"
        "authorityKeyIdentifier=keyid,issuer\n"
        "subjectAltName=IP:127.0.0.1,DNS:localhost\n"
    )
    run(
        "openssl", "req", "-x509", "-newkey", "ed25519", "-nodes",
        "-keyout", str(ca_key), "-out", str(ca_cert), "-days", "3650",
        "-subj", "/CN=AIO PAC Manager F07 test CA",
        "-addext", "basicConstraints=critical,CA:TRUE",
        "-addext", "keyUsage=critical,keyCertSign,cRLSign",
    )
    run("openssl", "genpkey", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256", "-out", str(server_key))
    run("openssl", "req", "-new", "-key", str(server_key), "-out", str(server_csr), "-subj", "/CN=127.0.0.1")
    run(
        "openssl", "x509", "-req", "-in", str(server_csr), "-CA", str(ca_cert), "-CAkey", str(ca_key),
        "-CAcreateserial", "-out", str(server_cert), "-days", "3650", "-sha256", "-extfile", str(ext),
    )
    for temporary in (server_csr, ext, OUT / "ca.srl"):
        temporary.unlink(missing_ok=True)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    artifact = build_artifact()
    build_certificates()
    digest = hashlib.sha256(artifact.read_bytes()).hexdigest()
    size = artifact.stat().st_size
    (OUT / "artifact.txt").write_text(f"clock.tar.gz sha256={digest} bytes={size}\n")
    print(f"built {artifact} sha256={digest} bytes={size}")


if __name__ == "__main__":
    main()
