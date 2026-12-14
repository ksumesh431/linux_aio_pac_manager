#!/usr/bin/env python3
"""Seed the reviewed F07 portable pair into an existing manager database."""

from __future__ import annotations

import hashlib
import json
import sqlite3
from datetime import datetime, timezone
from pathlib import Path

GROUP_KEY = "3f2e2b24f70403dffcd7f7e9dfc41a81be4facbe5d39ee786524f12f993cdb2d"
FINGERPRINT = "61ffe62a475c1334e4b3de46026609d4cdf1e11093081c4547530a69608248e2"
PUBLIC_KEY = "Ez8gQj9ccmuu6JkiuO4pCNhqidErV5OzEw/xxvUw4ZU="
ENDPOINT_A = "f997338706f1a98acd4c1ad28751e361a69c360067319f2989f164c25a21f6d2"
ENDPOINT_B = "33750be62360aeef1d036f83a9c437798df6f9699870da69da44c90e6fd8490a"


def artifact_info() -> tuple[str, int]:
    path = Path(__file__).resolve().parent / "clock.tar.gz"
    return hashlib.sha256(path.read_bytes()).hexdigest(), path.stat().st_size


def seed(database: str | Path) -> None:
    pin, size = artifact_info()
    connection = sqlite3.connect(database, timeout=30)
    try:
        connection.execute("PRAGMA busy_timeout=30000")
        now = datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M:%S")
        with connection:
            connection.execute("DELETE FROM offers")
            connection.execute("DELETE FROM sources")
            source_ids = []
            for rank, (public_key, label, endpoint, base_url, generation) in enumerate(
                [
                    ("a" * 32, "Origin A", ENDPOINT_A, "https://127.0.0.1:18443/portable/", "gen-a"),
                    ("b" * 32, "Origin B", ENDPOINT_B, "https://127.0.0.1:18444/portable/", "gen-b"),
                ]
            ):
                cursor = connection.execute(
                    """INSERT INTO sources
                    (public_key, kind, profile, label, endpoint_key, config_json, revision, enabled,
                     retired_at, trust, verification_json, managed, preset_id, preset_sequence,
                     locally_edited, active_generation, last_attempt_at, last_success_at,
                     last_error_code, etag, created_at, updated_at, preset_digest)
                    VALUES (?, 'portable', 'portable', ?, ?, ?, 1, 1, NULL, 'pinned', ?, 1,
                            NULL, NULL, 0, ?, NULL, ?, NULL, NULL, ?, ?, NULL)""",
                    (
                        public_key,
                        label,
                        endpoint,
                        json.dumps(
                            {
                                "schema": 1,
                                "base_url": base_url,
                                "options": {"index_path": "index.json"},
                            }
                        ),
                        json.dumps(
                            {
                                "scheme": "ed25519",
                                "key_id": "selection-fixture",
                                "public_key": PUBLIC_KEY,
                                "fingerprint": FINGERPRINT,
                            }
                        ),
                        generation,
                        now,
                        now,
                        now,
                    ),
                )
                source_ids.append(cursor.lastrowid)
            for rank, (generation, offer_key) in enumerate(
                [("gen-a", "1" * 64), ("gen-b", "2" * 64)]
            ):
                connection.execute(
                    """INSERT INTO offers
                    (source_id, generation, offer_key, app_key, provider, profile, native_id, version,
                     arch, channel, display_name, summary, group_name, group_summary, canonical_id,
                     edition, release_line, auto_allowed, group_registry_version, aliases_json,
                     icon_digest, artifact_pin, download_bytes, installed_bytes, metadata_json,
                     created_at)
                    VALUES (?, ?, ?, ?, 'tar', 'portable', 'org.example.Clock', '1.0.0', 'x86_64',
                            'stable', 'Clock', 'Fixture portable clock', 'Clock',
                            'Fixture portable clock', 'org.example.clock', 'portable', 'stable',
                            1, 2, '[]', NULL, ?, ?, NULL, ?, ?)""",
                    (
                        source_ids[rank],
                        generation,
                        offer_key,
                        GROUP_KEY,
                        pin,
                        size,
                        json.dumps({"artifact_path": "clock.tar.gz"}),
                        now,
                    ),
                )
            connection.execute(
                "UPDATE catalog_state SET revision = revision + 1, identity_version = 2, "
                "updated_at = ? WHERE id = 1",
                (now,),
            )
    finally:
        connection.close()


if __name__ == "__main__":
    import sys

    if len(sys.argv) != 2:
        raise SystemExit("usage: seed_selection.py <manager-database.sqlite>")
    seed(sys.argv[1])
    print("SEEDED selection pair")
