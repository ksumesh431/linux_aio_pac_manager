#!/usr/bin/env python3
"""Generate deterministic test-only signed Popular directory fixtures.

This key is public test material. It cannot authenticate a production directory:
the release publisher must supply its own HTTPS location, signing key, rotation
procedure and owner. Nothing here satisfies the S18 production round-trip gate.
"""

from __future__ import annotations

import base64
import hashlib
import json
from pathlib import Path

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

ROOT = Path(__file__).resolve().parent
SEED = hashlib.sha256(b"aio-pac-directory-fixture-v1").digest()
KEY_ID = "directory-fixture"
NAMESPACE = b"aio-pac/directory/v1\0"
PORTABLE_NAMESPACE = b"aio-pac/portable/v1\0"


def public_key(private: Ed25519PrivateKey) -> str:
    raw = private.public_key().public_bytes_raw()
    return base64.b64encode(raw).decode("ascii")


def sign(payload: dict, namespace: bytes = NAMESPACE, key_id: str = KEY_ID) -> bytes:
    body = json.dumps(payload, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    signature = KEYS.get(key_id, KEYS[KEY_ID]).sign(namespace + body)
    envelope = {
        "schema": 1,
        "keyId": key_id,
        "payload": base64.b64encode(body).decode("ascii"),
        "signature": base64.b64encode(signature).decode("ascii"),
    }
    return json.dumps(envelope, indent=2).encode("utf-8") + b"\n"


KEYS = {
    KEY_ID: Ed25519PrivateKey.from_private_bytes(SEED),
    "directory-next": Ed25519PrivateKey.from_private_bytes(
        hashlib.sha256(b"aio-pac-directory-next-v1").digest()
    ),
}
PUBLIC = {key_id: public_key(key) for key_id, key in KEYS.items()}


def portable_definition(label: str) -> dict:
    return {
        "kind": "portable",
        "profile": "portable",
        "label": label,
        "enabled": True,
        "base_url": f"https://raw.githubusercontent.com/ksumesh431/linux_aio_pac_manager/{BRANCH}/clean/portable/",
        "verification": {
            "scheme": "ed25519",
            "key_id": KEY_ID,
            "public_key": PUBLIC[KEY_ID],
        },
        "options": {"index_path": "index.json"},
    }


BRANCH = "directory-fixture"


def entry(
    preset_id: str,
    display_name: str,
    description: str,
    rank: int,
    status: str = "active",
    supported: list[str] | None = None,
    reason: str | None = None,
) -> dict:
    return {
        "presetId": preset_id,
        "displayName": display_name,
        "publisherLabel": "AIO fixture publisher",
        "description": description,
        "rank": rank,
        "definition": portable_definition(display_name),
        "supportedProfileReleases": supported or ["portable:portable:x86_64"],
        "status": status,
        "reason": reason,
    }


def payload(sequence: int, entries: list[dict], issued: str, expires: str, count: int | None = None) -> dict:
    return {
        "schema": 1,
        "sequence": sequence,
        "issuedAt": issued,
        "expiresAt": expires,
        "count": len(entries) if count is None else count,
        "entries": entries,
    }


def main() -> None:
    clean = ROOT / "clean"
    bad = ROOT / "bad"
    clean.mkdir(exist_ok=True)
    bad.mkdir(exist_ok=True)

    (ROOT / "public-key.txt").write_text(PUBLIC[KEY_ID] + "\n")
    (ROOT / "next-public-key.txt").write_text(PUBLIC["directory-next"] + "\n")

    issued = "2026-12-14T00:00:00Z"
    expires = "2026-12-20T00:00:00Z"

    sequence_10 = [
        entry("clock", "Clock", "A signed portable fixture app.", 10),
        entry(
            "retired-clock",
            "Retired clock",
            "A withdrawn fixture preset.",
            20,
            status="withdrawn",
            reason="The fixture publisher retired this entry.",
        ),
        entry(
            "foreign-clock",
            "Foreign clock",
            "A preset aimed at a different desktop target.",
            30,
            supported=["flatpak:user:amd64"],
        ),
    ]
    clean.joinpath("sequence-10.json").write_bytes(sign(payload(10, sequence_10, issued, expires)))

    changed = [
        entry("clock", "Clock 2", "A changed signed portable fixture app.", 10),
        sequence_10[1],
        sequence_10[2],
    ]
    clean.joinpath("sequence-11.json").write_bytes(sign(payload(11, changed, issued, expires)))

    portable = {
        "schema": 1,
        "sequence": 1,
        "issuedAt": issued,
        "expiresAt": expires,
        "count": 0,
        "entries": [],
    }
    (clean / "portable").mkdir(exist_ok=True)
    (clean / "portable" / "index.json").write_bytes(
        sign(portable, namespace=PORTABLE_NAMESPACE)
    )

    # A distinct same-sequence replacement must be rejected, not applied.
    other = [
        entry("clock", "Clock other", "Different bytes at the same sequence.", 10),
        sequence_10[1],
        sequence_10[2],
    ]
    bad.joinpath("same-sequence-changed.json").write_bytes(
        sign(payload(11, other, issued, expires))
    )
    bad.joinpath("rollback.json").write_bytes(
        sign(payload(9, sequence_10[:1], issued, expires))
    )
    bad.joinpath("expired.json").write_bytes(
        sign(payload(12, sequence_10[:1], "2026-12-01T00:00:00Z", "2026-12-02T00:00:00Z"))
    )
    bad.joinpath("future-issued.json").write_bytes(
        sign(payload(12, sequence_10[:1], "2099-01-01T00:00:00Z", "2099-01-02T00:00:00Z"))
    )
    bad.joinpath("duplicate-preset.json").write_bytes(
        sign(payload(12, [sequence_10[0], sequence_10[0]], issued, expires))
    )
    bad.joinpath("count-mismatch.json").write_bytes(
        sign(payload(12, sequence_10[:1], issued, expires, count=2))
    )
    bad.joinpath("wrong-purpose.json").write_bytes(
        sign(payload(12, sequence_10[:1], issued, expires), namespace=PORTABLE_NAMESPACE)
    )
    bad.joinpath("unknown-key.json").write_bytes(
        sign(payload(12, sequence_10[:1], issued, expires), key_id="unknown-key")
    )

    forged = json.loads(clean.joinpath("sequence-10.json").read_text())
    signature = bytearray(base64.b64decode(forged["signature"]))
    signature[0] ^= 0x01
    forged["signature"] = base64.b64encode(bytes(signature)).decode("ascii")
    bad.joinpath("bad-signature.json").write_text(json.dumps(forged, indent=2) + "\n")


if __name__ == "__main__":
    main()
