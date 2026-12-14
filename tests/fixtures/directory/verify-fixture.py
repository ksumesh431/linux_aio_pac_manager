#!/usr/bin/env python3
"""Verify signed Popular directory fixtures without importing application code."""

from __future__ import annotations

import base64
import json
import sys
from pathlib import Path

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey

ROOT = Path(__file__).resolve().parent
NAMESPACE = b"aio-pac/directory/v1\0"


def verify(path: Path, key_id: str, public_key: str) -> dict:
    envelope = json.loads(path.read_text())
    if envelope.get("schema") != 1:
        raise ValueError("unsupported envelope schema")
    if envelope.get("keyId") != key_id:
        raise ValueError(f"unexpected key id {envelope.get('keyId')!r}")
    payload = base64.b64decode(envelope["payload"], validate=True)
    signature = base64.b64decode(envelope["signature"], validate=True)
    key = Ed25519PublicKey.from_public_bytes(base64.b64decode(public_key, validate=True))
    key.verify(signature, NAMESPACE + payload)
    parsed = json.loads(payload)
    if parsed.get("schema") != 1:
        raise ValueError("unsupported payload schema")
    if parsed.get("count") != len(parsed.get("entries", [])):
        raise ValueError("the payload count does not match its entries")
    return parsed


def main() -> int:
    public_key = (ROOT / "public-key.txt").read_text().strip()
    for name in ("sequence-10.json", "sequence-11.json"):
        parsed = verify(ROOT / "clean" / name, "directory-fixture", public_key)
        print(f"{name}: sequence={parsed['sequence']} entries={len(parsed['entries'])}")
    try:
        verify(ROOT / "bad" / "bad-signature.json", "directory-fixture", public_key)
    except InvalidSignature:
        print("bad-signature.json: rejected")
    else:
        print("bad-signature.json: ACCEPTED (unexpected)")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
