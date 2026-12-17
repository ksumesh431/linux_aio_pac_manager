#!/usr/bin/env python3
"""Native S27 read-only update availability journey.

Seeds a signed portable source and installs version 1.9.0 through the native UI.
A complete newer signed generation (1.10.0 plus namesakes) is then served from a
loopback HTTPS origin. The Installed page checks one row, displays the update,
then demonstrates a failed offline refresh retaining a timestamped stale hint
and an equal-version generation reporting no updates. No artifact is downloaded
and the installed files/receipt remain byte-for-byte unchanged.
"""

from __future__ import annotations

import base64
import gzip
import hashlib
import io
import json
import os
import sqlite3
import ssl
import sys
import tarfile
import tempfile
import threading
import time
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import selection_live as live  # noqa: E402

live.ARTIFACTS = ROOT / "target" / "e2e" / "s27"

CA = ROOT / "tests/fixtures/network/ca.pem"
SERVER_CERT = ROOT / "tests/fixtures/network/server.pem"
SERVER_KEY = ROOT / "tests/fixtures/network/server.key"
TIMEOUT = float(os.environ.get("AIO_E2E_TIMEOUT", "180"))
SOURCE_KEY = "c" * 32
ARTIFACT_DIR = ROOT / "tests/fixtures/network"


def tar_app(version: str, salt: str) -> bytes:
    desktop = (
        "[Desktop Entry]\nType=Application\nName=Clock\nExec=AppRun\nIcon=clock.png\n"
        f"X-AppImage-ID=org.example.Clock\nX-AppImage-Version={version}\n"
    ).encode()
    launcher = (ROOT / "tests/fixtures/launch-probe").read_bytes()
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w") as archive:
        for name, data, mode in [
            ("AppRun", launcher, 0o755),
            ("clock.desktop", desktop, 0o644),
            ("salt.txt", salt.encode(), 0o644),
        ]:
            info = tarfile.TarInfo(name)
            info.size = len(data)
            info.mode = mode
            info.mtime = 0
            info.uid = 0
            info.gid = 0
            archive.addfile(info, io.BytesIO(data))
    destination = io.BytesIO()
    with gzip.GzipFile(filename="", mode="wb", fileobj=destination, mtime=0, compresslevel=9) as compressed:
        compressed.write(raw.getvalue())
    return destination.getvalue()


def envelope(private_key: Ed25519PrivateKey, sequence: int, entries: list[dict]) -> bytes:
    now = datetime.now(timezone.utc)
    issued = now.strftime("%Y-%m-%dT%H:%M:%SZ")
    expires = datetime.fromtimestamp(now.timestamp() + 3600, timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    payload = json.dumps(
        {
            "schema": 1,
            "sequence": sequence,
            "issuedAt": issued,
            "expiresAt": expires,
            "count": len(entries),
            "entries": entries,
        },
        separators=(",", ":"),
    ).encode()
    signature = private_key.sign(b"aio-pac/portable/v1\0" + payload)
    return json.dumps(
        {
            "schema": 1,
            "keyId": "fixture",
            "payload": base64.b64encode(payload).decode(),
            "signature": base64.b64encode(signature).decode(),
        }
    ).encode()


class OriginState:
    def __init__(self):
        self.lock = threading.Lock()
        self.index = b""
        self.offline = False
        self.artifacts: dict[str, bytes] = {}
        self.index_requests = 0
        self.artifact_requests = 0

    def snapshot(self):
        with self.lock:
            return self.index_requests, self.artifact_requests


class OriginServer(ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(self, address, handler, state: OriginState):
        super().__init__(address, handler)
        self.state = state

    def handle_error(self, request, client_address):
        pass


class OriginHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, format, *args):
        pass

    def do_GET(self):
        state = self.server.state
        path = self.path.split("?", 1)[0]
        with state.lock:
            offline = state.offline
            if offline:
                body = None
            elif path == "/portable/index.json":
                state.index_requests += 1
                body = state.index
            elif path.startswith("/portable/artifacts/"):
                state.artifact_requests += 1
                body = state.artifacts.get(path.removeprefix("/portable/artifacts/"))
            else:
                body = None
        if offline:
            self.close_connection = True
            try:
                self.connection.close()
            except OSError:
                pass
            return
        if body is None:
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header("Content-Type", "application/json" if path.endswith(".json") else "application/gzip")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)
        self.close_connection = True


def start_origin(state: OriginState, port: int) -> OriginServer:
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(str(SERVER_CERT), str(SERVER_KEY))
    server = OriginServer(("127.0.0.1", port), OriginHandler, state)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def entry(version: str, artifact: str, data: bytes, *, provider="tar", arch="x86_64", channel="stable", name="Clock", app_id="org.example.Clock"):
    return {
        "id": app_id,
        "name": name,
        "summary": "Fixture clock",
        "provider": provider,
        "version": version,
        "arch": arch,
        "channel": channel,
        "artifactPath": f"artifacts/{artifact}",
        "sha256": sha256(data),
        "downloadBytes": len(data),
    }


def seed_database(database: Path, public_key_b64: str, fingerprint: str, offer_key: str, artifact_pin: str, size: int, port: int):
    connection = sqlite3.connect(database, timeout=30)
    try:
        connection.execute("PRAGMA busy_timeout=30000")
        now = datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M:%S")
        with connection:
            cursor = connection.execute(
                """INSERT INTO sources
                (public_key, kind, profile, label, endpoint_key, config_json, revision, enabled,
                 retired_at, trust, verification_json, managed, preset_id, preset_sequence,
                 locally_edited, active_generation, last_attempt_at, last_success_at,
                 last_error_code, etag, created_at, updated_at, preset_digest)
                VALUES (?, 'portable', 'portable', 'Fixture Origin', ?, ?, 1, 1, NULL, 'pinned', ?, 1,
                        NULL, NULL, 0, 'gen-a', NULL, ?, NULL, NULL, ?, ?, NULL)""",
                (
                    SOURCE_KEY,
                    sha256(b"fixture-origin-endpoint"),
                    json.dumps(
                        {
                            "schema": 1,
                            "base_url": f"https://127.0.0.1:{port}/portable/",
                            "options": {"index_path": "index.json"},
                        }
                    ),
                    json.dumps(
                        {
                            "scheme": "ed25519",
                            "key_id": "fixture",
                            "public_key": public_key_b64,
                            "fingerprint": fingerprint,
                        }
                    ),
                    now,
                    now,
                    now,
                ),
            )
            source_id = cursor.lastrowid
            connection.execute(
                """INSERT INTO offers
                (source_id, generation, offer_key, app_key, provider, profile, native_id, version,
                 arch, channel, display_name, summary, group_name, group_summary, canonical_id,
                 edition, release_line, auto_allowed, group_registry_version, aliases_json,
                 icon_digest, artifact_pin, download_bytes, installed_bytes, metadata_json,
                 created_at)
                VALUES (?, 'gen-a', ?, ?, 'tar', 'portable', 'org.example.Clock', '1.9.0',
                        'x86_64', 'stable', 'Clock', 'Fixture clock', 'Clock',
                        'Fixture clock', 'org.example.clock', 'portable', 'stable',
                        0, 2, '[]', NULL, ?, ?, NULL, ?, ?)""",
                (
                    source_id,
                    offer_key,
                    sha256(b"fixture-app-key"),
                    artifact_pin,
                    size,
                    json.dumps({"artifact_path": "artifacts/Clock-1.9.0.tar.gz"}),
                    now,
                ),
            )
            connection.execute(
                "UPDATE catalog_state SET revision = revision + 1, identity_version = 2, updated_at = ? WHERE id = 1",
                (now,),
            )
    finally:
        connection.close()


def db_scalar(database: Path, query: str, params=()):
    connection = sqlite3.connect(database, timeout=30)
    try:
        connection.execute("PRAGMA busy_timeout=30000")
        return connection.execute(query, params).fetchone()
    finally:
        connection.close()


def file_hashes(app_dir: Path) -> dict[str, str]:
    return {
        str(path.relative_to(app_dir)): sha256(path.read_bytes())
        for path in sorted(app_dir.rglob("*"))
        if path.is_file()
    }


def run_prior_schema_smoke(root: Path) -> None:
    manager = root / "prior" / "data" / "com.kp.aiopacmanager"
    manager.mkdir(parents=True)
    database = manager / "aio-pac-manager.sqlite"
    sql = (ROOT / "tests/fixtures/upgrade/prior-0.1.0.sql").read_text()
    connection = sqlite3.connect(database)
    connection.executescript(sql)
    connection.close()
    before = db_scalar(database, "SELECT public_key, receipt_digest FROM installations ORDER BY public_key")
    process = port = session = None
    try:
        process, port, session = live.start_driver(str(root / "prior"), CA)
        assert db_scalar(database, "SELECT count(*) FROM migrations")[0] == 10
        after = db_scalar(database, "SELECT public_key, receipt_digest FROM installations ORDER BY public_key")
        assert before == after, "prior receipts changed during migration"
        live.execute(port, session, "location.href = '/installed'; return true;")
        live.wait_for_text(port, session, "AppImage Clock", timeout=TIMEOUT)
        body = live.body_text(port, session)
        assert "Not checked" in body, body[:500]
        assert db_scalar(database, "SELECT count(*) FROM installation_updates")[0] == 0
        print("PRIOR_SCHEMA_UPDATE_SMOKE_PASS", flush=True)
    finally:
        if process is not None:
            live.stop_driver(process, port, session)


def main() -> int:
    if not os.path.isfile(live.APP):
        print(f"desktop binary not found: {live.APP}", file=sys.stderr)
        return 1
    root = Path(tempfile.mkdtemp(prefix="aio-s27-"))
    run_prior_schema_smoke(root)
    private_key = Ed25519PrivateKey.generate()
    public_b64 = base64.b64encode(
        private_key.public_key().public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)
    ).decode()
    fingerprint = sha256(public_b64.encode())
    bytes_a = tar_app("1.9.0", "a")
    bytes_b = tar_app("1.10.0", "b")
    artifact_a_name = "Clock-1.9.0.tar.gz"
    artifact_b_name = "Clock-1.10.0.tar.gz"
    index_a = envelope(
        private_key,
        1,
        [entry("1.9.0", artifact_a_name, bytes_a)],
    )
    index_b = envelope(
        private_key,
        2,
        [
            entry("1.10.0", artifact_b_name, bytes_b),
            entry("9.0.0", "OtherAppImage-9.0.0.tar.gz", bytes_b, provider="appimage", name="Clock AppImage", app_id="org.example.ClockAppImage"),
            entry("8.0.0", "Beta-8.0.0.tar.gz", bytes_b, channel="beta", name="Clock Beta", app_id="org.example.ClockBeta"),
            entry("7.0.0", "Arm-7.0.0.tar.gz", bytes_b, arch="aarch64", name="Clock Arm", app_id="org.example.ClockArm"),
            entry("99.0.0", "Other-99.0.0.tar.gz", bytes_b, name="Other", app_id="org.example.Other"),
        ],
    )
    index_current = envelope(private_key, 3, [entry("1.9.0", artifact_a_name, bytes_a)])
    state = OriginState()
    state.index = index_a
    state.artifacts = {artifact_a_name: bytes_a, artifact_b_name: bytes_b}
    origin_port = live.free_port()
    server = start_origin(state, origin_port)
    process = port = session = None
    try:
        process, port, session = live.start_driver(str(root / "fresh"), CA)
        live.stop_driver(process, port, session)
        process = port = session = None
        database = root / "fresh" / "data" / "com.kp.aiopacmanager" / "aio-pac-manager.sqlite"
        seed_database(
            database,
            public_b64,
            fingerprint,
            sha256(b"fixture-offer-a"),
            sha256(bytes_a),
            len(bytes_a),
            origin_port,
        )
        process, port, session = live.start_driver(str(root / "fresh"), CA)
        live.execute(port, session, "location.href = '/?show_sources=1'; return true;")
        live.wait_for_text(port, session, "Clock", timeout=TIMEOUT)
        live.wait_for_text(port, session, "Install from Fixture Origin", timeout=TIMEOUT)
        live.click_text(port, session, "Install from Fixture Origin")
        live.wait_for_text(port, session, "Review the plan", timeout=TIMEOUT)
        live.click_text(port, session, "Install", exact=True)
        live.wait_for_reloaded_text(port, session, "is ready in the library", timeout=TIMEOUT)
        installation_key, revision, binding, receipt_digest = db_scalar(
            database,
            "SELECT public_key, revision, update_binding_json, receipt_digest FROM installations ORDER BY id DESC LIMIT 1",
        )
        assert binding and receipt_digest, "new install must persist update binding and receipt digest"
        app_dir = root / "fresh" / "data" / "com.kp.aiopacmanager" / "apps" / installation_key
        baseline_files = file_hashes(app_dir)
        baseline_count = db_scalar(database, "SELECT count(*) FROM installations")[0]
        _, artifact_requests_before = state.snapshot()

        live.execute(port, session, "location.href = '/installed'; return true;")
        live.wait_for_text(port, session, "Clock", timeout=TIMEOUT)
        live.wait_for_text(port, session, "Not checked", timeout=TIMEOUT)
        live.note(port, session, "updates-installed-before.png")

        with state.lock:
            state.index = index_b
        live.click_text(port, session, "Check for updates")
        live.wait_for_text(port, session, "Update check details", timeout=TIMEOUT)
        live.wait_for_text(port, session, "1 target", timeout=TIMEOUT)
        live.click_text(port, session, "Check for updates", exact=True)
        live.wait_for_text(port, session, "Update check complete", timeout=TIMEOUT)
        body = live.body_text(port, session)
        assert "available" in body and "1.10.0" in body, body[:800]
        _, artifact_requests_after = state.snapshot()
        assert artifact_requests_after == artifact_requests_before, "update check downloaded an app artifact"
        assert db_scalar(database, "SELECT count(*) FROM installations")[0] == baseline_count
        assert db_scalar(database, "SELECT revision FROM installations WHERE public_key = ?", (installation_key,))[0] == revision
        assert db_scalar(database, "SELECT receipt_digest FROM installations WHERE public_key = ?", (installation_key,))[0] == receipt_digest
        assert file_hashes(app_dir) == baseline_files, "installed files changed during update check"
        status, candidate, can_plan = db_scalar(
            database,
            "SELECT status, candidate_version, receipt_digest FROM installation_updates WHERE installation_key = ?",
            (installation_key,),
        )
        assert (status, candidate) == ("available", "1.10.0"), (status, candidate)
        assert db_scalar(database, "SELECT active_generation FROM sources WHERE public_key = ?", (SOURCE_KEY,))[0] != "gen-a"

        live.execute(port, session, "location.href = '/installed'; return true;")
        live.wait_for_text(port, session, "Update available", timeout=TIMEOUT)
        live.wait_for_text(port, session, "1.9.0 → 1.10.0", timeout=TIMEOUT)
        live.note(port, session, "updates-installed-available.png")
        print("UPDATE_UI_AVAILABLE_PASS", flush=True)

        # Offline refresh keeps the last-good hint and marks it stale.
        with state.lock:
            state.offline = True
        live.click_text(port, session, "Check again")
        live.wait_for_text(port, session, "Update check details", timeout=TIMEOUT)
        live.click_text(port, session, "Check for updates", exact=True)
        live.wait_for_text(port, session, "Update check complete", timeout=TIMEOUT)
        body = live.body_text(port, session)
        assert "unreachable" in body or "failed" in body, body[:800]
        live.execute(port, session, "location.href = '/installed'; return true;")
        live.wait_for_text(port, session, "Update available (stale)", timeout=TIMEOUT)
        assert db_scalar(
            database,
            "SELECT candidate_version, last_error_code FROM installation_updates WHERE installation_key = ?",
            (installation_key,),
        ) == ("1.10.0", "unreachable")
        print("UPDATE_UI_STALE_HINT_PASS", flush=True)

        # A verified equal generation reports current / no updates found.
        with state.lock:
            state.offline = False
            state.index = index_current
        live.click_text(port, session, "Check again")
        live.wait_for_text(port, session, "Update check details", timeout=TIMEOUT)
        live.click_text(port, session, "Check for updates", exact=True)
        live.wait_for_text(port, session, "Update check complete", timeout=TIMEOUT)
        live.execute(port, session, "location.href = '/installed'; return true;")
        live.wait_for_text(port, session, "No updates found", timeout=TIMEOUT)
        live.note(port, session, "updates-installed-current.png")
        assert db_scalar(
            database,
            "SELECT status, candidate_version, last_error_code FROM installation_updates WHERE installation_key = ?",
            (installation_key,),
        ) == ("current", None, None)
        assert file_hashes(app_dir) == baseline_files
        assert db_scalar(database, "SELECT count(*) FROM operations WHERE kind = 'update_check'")[0] == 3
        print("UPDATE_UI_CURRENT_PASS", flush=True)
        print("UPDATE_LIFECYCLE_PASS", flush=True)
        return 0
    finally:
        if process is not None:
            live.stop_driver(process, port, session)
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    sys.exit(main())
