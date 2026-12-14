#!/usr/bin/env python3
"""Seed a reproducible F06 synthetic catalog into an existing manager SQLite DB.

The database must already have the application migrations applied. The fixture
creates 50,000 groups and 100,000 offers across two enabled sources, including
the deterministic ranking-vector names. It is test-only and uses no signing key.
"""

from __future__ import annotations

import hashlib
import json
import sqlite3
from datetime import datetime, timezone
from pathlib import Path

NAMED = [
    ("Clock", [], None),
    ("Clockwork", [], None),
    ("Alarm Clock", [], None),
    ("Cloud", [], None),
    ("Clocks", [], None),
    ("GIMP", [], None),
    ("Map", [], None),
    ("C++", [], None),
    ("C", [], None),
    ("C++ Tools", [], None),
    ("Café", [], None),
    ("Cafe", [], None),
    ("Qt Paint", [], None),
    ("Paint", [], None),
    ("音乐播放器", [], None),
    ("Приложение Часы", [], None),
    ("Text Editor", ["gedit"], "org.gnome.gedit"),
]

SOURCE_A = ("a" * 32, "generation-a", "Budget source A", "endpoint-a")
SOURCE_B = ("b" * 32, "generation-b", "Budget source B", "endpoint-b")


def sha256_hex(value: str) -> str:
    return hashlib.sha256(value.encode("utf-8")).hexdigest()


def single_v1_key(source_key: str, native_id: str) -> str:
    parts = ["single-v1", source_key, "portable", "portable", native_id, "x86_64", "stable"]
    return sha256_hex("\0".join(parts))


def seed(database: str | Path, groups: int = 50_000) -> dict[str, int]:
    path = Path(database)
    connection = sqlite3.connect(path, timeout=30)
    try:
        connection.execute("PRAGMA busy_timeout=30000")
        now = datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M:%S")
        with connection:
            connection.execute("DELETE FROM offers")
            connection.execute("DELETE FROM sources")
            source_ids = {}
            for rank, (public_key, generation, label, endpoint) in enumerate((SOURCE_A, SOURCE_B)):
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
                        sha256_hex(endpoint),
                        json.dumps({"schema": 1, "base_url": "https://fixture.invalid/"}),
                        json.dumps({"scheme": "ed25519", "key_id": "fixture", "public_key": ""}),
                        generation,
                        now,
                        now,
                        now,
                    ),
                )
                source_ids[rank] = cursor.lastrowid

            rows = []
            batch_size = 2000
            for index in range(groups):
                if index < len(NAMED):
                    name, aliases, native_override = NAMED[index]
                elif index % 100 == 0:
                    name, aliases, native_override = f"Приложение {index:05}", [], None
                elif index % 100 == 1:
                    name, aliases, native_override = f"音乐应用 {index:05}", [], None
                else:
                    name, aliases, native_override = f"Catalog Application {index:05}", [], None
                native_id = native_override or f"org.example.fixture{index}"
                source_rank = 0 if index < groups // 2 else 1
                public_key, generation, _, _ = SOURCE_A if source_rank == 0 else SOURCE_B
                app_key = single_v1_key(public_key, native_id)
                aliases_json = json.dumps(aliases, ensure_ascii=False)
                for slot in range(2):
                    offer_key = sha256_hex(f"fixture-offer:{index}:{slot}:{public_key}")
                    artifact_pin = sha256_hex(f"fixture-artifact:{index}:{slot}:{public_key}")
                    rows.append(
                        (
                            source_ids[source_rank],
                            generation,
                            offer_key,
                            app_key,
                            "portable",
                            "portable",
                            native_id,
                            f"{slot + 1}.0",
                            "x86_64",
                            "stable",
                            name,
                            None,
                            None,
                            None,
                            None,
                            None,
                            None,
                            0,
                            1,
                            aliases_json,
                            None,
                            artifact_pin,
                            1024 * 1024,
                            None,
                            "{}",
                            now,
                        )
                    )
                    if len(rows) >= batch_size:
                        _insert_offers(connection, rows)
                        rows.clear()
            if rows:
                _insert_offers(connection, rows)
            connection.execute(
                "UPDATE catalog_state SET revision = revision + 1, identity_version = 1, "
                "updated_at = ? WHERE id = 1",
                (now,),
            )
        return {
            "sources": 2,
            "groups": groups,
            "offers": groups * 2,
        }
    finally:
        connection.close()


def _insert_offers(connection: sqlite3.Connection, rows: list[tuple]) -> None:
    connection.executemany(
        """INSERT INTO offers
        (source_id, generation, offer_key, app_key, provider, profile, native_id, version, arch,
         channel, display_name, summary, group_name, group_summary, canonical_id, edition,
         release_line, auto_allowed, group_registry_version, aliases_json, icon_digest,
         artifact_pin, download_bytes, installed_bytes, metadata_json, created_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)""",
        rows,
    )


if __name__ == "__main__":
    import sys

    if len(sys.argv) != 2:
        raise SystemExit("usage: seed.py <migrated-manager-database.sqlite>")
    print(seed(sys.argv[1]))
