# Popular directory fixture

This directory contains a **test-only** publisher for the signed Popular
repository directory. It exists so S18 can exercise schema, verification,
freshness, rollback and one-click behavior without pretending that the
production publisher exists.

## What is here

- `build-fixture.py` writes deterministic envelopes under `clean/` and `bad/`.
  It also writes a signed portable index at `clean/portable/index.json` used by
  the fixture preset.
- `verify-fixture.py` is an independent Python clean-client check. It imports
  only `cryptography` and verifies the same envelopes the Rust application
  verifies. `tests/directory.rs` also reads these files, so the publisher and
  verifier are tested across two implementations.
- `public-key.txt` and `next-public-key.txt` are public test material. The
  private seeds and key ids are intentionally fixed so fixtures are
  reproducible.

## Envelope and payload contract

The envelope is identical to the portable index envelope:

```text
EnvelopeV1 = { schema: 1, keyId, payload: base64, signature: base64 }
Signed bytes = ASCII("aio-pac/directory/v1") + NUL + exact decoded payload bytes
Signature = Ed25519 over signed bytes
```

The decoded payload is:

```text
{ schema: 1, sequence, issuedAt, expiresAt, count, entries[] }
```

Each entry is:

```text
{ presetId, displayName, publisherLabel, description, rank, definition,
  supportedProfileReleases[], status: "active" | "withdrawn", reason? }
```

`definition` is the exact typed source definition used by the manual add form.
The client normalizes it before accepting it. `supportedProfileReleases` is a
sorted, unique list of `<kind>:<profile-release>:<arch>` tokens; an entry is
addable only when the current build's target is listed. `rank` sorts the
presentation, ties break on `presetId`. `presetDigest` is the SHA-256 of the
canonical validated entry, not the whole envelope.

The client rejects duplicate preset ids, mismatched `count`, unknown fields,
future `issuedAt`, `expiresAt <= issuedAt`, validity longer than 30 days,
expired replacements, rollback sequences, equal sequences with different bytes,
an unknown or revoked signing key, and a key whose purpose is not the Popular
directory. A failed replacement always leaves the previous verified envelope in
place.

## Publisher procedure (required for production)

1. The release owner supplies the HTTPS endpoint, publisher identity, public
   verification root(s), overlap/revocation procedure and freshness policy.
   These are release configuration, never a URL supplied by the Popular page.
2. For each edition, maintain reviewed declarative entries, validate endpoint
   health, fingerprints, licenses and supported releases, and run schema plus
   negative fixtures.
3. Increment `sequence`, sign the exact payload through the release signing
   service, publish atomically to the static HTTPS location with an ETag.
4. Re-fetch as a clean client, verify signature, sequence, expiry and the full
   entry set, then record the public key id, sequence and digest.
5. Rotate by shipping the next public key in a signed application release
   before signing with it. During overlap both keys are accepted explicitly.
   Revocation is applied through a trusted release, not by the feed.

## Production gate

The test key in this directory is not a production publisher. S18's production
round trip remains blocked until an owner supplies the items above and a real
`publish -> fetch -> add -> edit -> republish` cycle is verified against the
release endpoint. Do not present these fixtures as that evidence.
