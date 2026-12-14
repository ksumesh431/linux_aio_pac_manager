# 09 · Source management, synchronization and the popular directory

[UI](05-experience.md#repositories) · [Routes](06-contracts.md#routes) · [Storage](03-storage.md#source-tables) · [Network rules](11-validation.md#network-boundary)

## Three separate concerns

1. A **source definition** tells a particular provider/profile where and how to locate packages and which public verification material is trusted. It is local configuration. Editing the name of a source is not changing installed packages.
2. A **catalog generation** contains offers from one verified source snapshot. Failed downloads and invalid metadata do not replace working generations.
3. The **popular directory** is a web-published set of suggested definitions. It never silently enables a source or supplies arbitrary executable commands. A directory signature authenticates the suggestion, not every app in that repository.

## Source definitions

Use a closed, versioned tagged union in Rust. Form `definition` has common fields `kind`, `profile`, `label`, `enabled`, `base_url`, `verification` and a type-specific `options` object. Reject unknown keys in executable-policy/configuration data, cap nesting, and map into typed config rather than merging arbitrary JSON. Internally add `schema=1`. Canonicalize and validate **before** hashing, comparing or contacting an endpoint.

| Kind / target | Required options and trust | What the adapter materializes |
|---|---|---|
| `portable` / `portable` | `index_path` relative to HTTPS base, pinned Ed25519 public key and key ID | Signed v1 app index for AppImage and tar. No external installer scripts. |
| `flatpak` / `flatpak-user` | Stable `remote_name`, permitted collection ID if supplied, vetted remote verification key | A manager-owned **user** remote; enumerate existing user remotes as unmanaged until separately authorized. Read `.flatpakrepo` as constrained input. |
| `apt` / `debian` or `ubuntu` | `suite`, sorted unique `components[]`, supported `architectures[]`, scoped repository signing key(s) | A deb822 source with per-source key scope in that profile's disposable guest. Reject wrong distribution/release. |
| `dnf` / `fedora` | `release`, `architecture`, key fingerprint(s), native signature and metadata policy ID | A generated repository ID with concrete HTTPS base and required checks. No free-form `.repo` properties. |
| `pacman` / `arch` | `repo_name`, `architecture`, approved keyring ID and signature profile | A validated generated repository block and fixed server URL in the guest. No embedded include or command syntax. |
| `aur` / `arch` | `metadata_path`, `snapshot_origin`, supported service schema, HTTPS origin policy | Recipe metadata and snapshots. Never a pacman binary server. Community review stays mandatory, including when added from Popular. |
| `apk` / `alpine` | `branch`, `component`, `architecture`, approved Alpine signing key(s) | Matching `apk-tools` repository and key scope in the Alpine guest. |
| `xbps` / `void` | `architecture`, `libc`, `subrepository`, `snapshot_id`, scoped XBPS key fingerprint | One approved Void tree in the guest. Initially `x86_64`, glibc, main. Distinguish the glibc and musl paths even on the same mirror. |
| `slackware` / `slackware` | `release`, `architecture`, sorted `series[]`, `snapshot_id`, release OpenPGP fingerprint | One stable Slackware64 tree, selected package series and pinned release files; no host mirror edits or arbitrary slackpkg plugins. |
| `snap_store` / `snap-system` · S26 | Fixed public Store origin, Store trust root, `amd64`, `latest/stable` and reviewed app list from the release | One optional local catalog definition. Only label and enabled state are editable. Never change the daemon's store, device or update settings. |

`verification` is a typed reference to a packaged profile trust root or explicitly supplied, validated **public** key data with a displayed fingerprint and expected scheme. Never accept a local keyring filename, a command for retrieving keys, a switch to trust unsigned metadata, or credentials in a URL. A custom key is a local trust choice; it does not join the automatic equivalence map by itself. Show unsupported source kinds as such and use the [family extension process](08-subsystems.md#add-a-family).

For Void and Slackware, `snapshot_id` selects a supported, dated set of metadata pins from the signed profile, not a user-entered hash or a new form of trust. Include the tree, release, series/subrepository, architecture and ABI in the endpoint identity. Advancing the snapshot changes the source revision and invalidates dependent plans. A source cannot silently follow an untested rolling update.

Example form input at S12, with an illustrative profile trust-root ID that must exist in the compiled profile registry:

```json
{
  "request_key":"32323232323232323232323232323232",
  "definition":{
    "kind":"apt","profile":"debian","label":"Debian main","enabled":true,
    "base_url":"https://deb.debian.org/debian/",
    "verification":{"scheme":"profile","key_id":"debian-archive"},
    "options":{"suite":"trixie","components":["main"],"architectures":["amd64"]}
  }
}
```

No profile, release or trusted key in an illustrative record substitutes for checking real supported releases. Concrete test registries pin the versioned test keys and releases.

## Mutations

### Canonicalization and duplicate detection

- Parse once with a maintained URL parser. Require absolute HTTPS, no embedded user info, fragments or credentials; forbid arbitrary queries on base URLs. Normalize IDNA hostname/case and default port; ensure a directory base ends with one slash while preserving meaningful path case. Reject encoded separators, traversal and deceptive relative/absolute overrides in joined paths. Validate all effective endpoints, including redirects and declared mirrors.
- Trim labels; allow international display text without controls. Treat labels as presentation only. Normalize typed architecture aliases, sort/deduplicate sets and validate all enum values against the bound profile. Never concatenate raw option text into config.
- `endpointKey = H("source-v1", kind, profile, normalizedBase, normalized distribution-specific identity fields)`. Include suite/release, components, architecture and repo scope; exclude label, key, enabled state, preset version and local alias. Same identity plus different key is a trust conflict, not a second source. A Flatpak remote name collision is a separate conflict even with a different endpoint.

### Add, edit, disable, retire

1. Load the current source if any and verify `managed`, revision and type. `POST`, `PATCH` and `DELETE` create `source_change` operations; the actual live change belongs to the executor. Before S09 there are no visible offer generations to invalidate.
2. Validate endpoint, profile compatibility, public key fingerprint, source format and reachability in a bounded read-only check before enabling. A disabled custom draft may be stored offline; show **Not verified** and require verification before enabling. Disabling or retiring an existing source must not require a live network.
3. Present a diff: target, endpoint, trust, enabled state, expected effects on offers, number of installed copies and whether a provider remote will change. Kind/profile changes require a new source. Key/endpoint changes revalidate and invalidate outstanding plans. A local preset edit sets `locally_edited=true` and remains distinct from the next feed version.
4. On commit, use uniqueness and revision checks. For a guest source, persist the typed definition; it becomes active in the next disposable guest, never in `/etc` on the host. For a Flatpak user remote, record a before-image, recheck ownership, apply through its native API, then read back endpoint/key/state before publishing the DB change. Never modify a pre-existing external remote by alias.
5. In the SQL publish transaction increment source revision. Hide disabled or retired offers immediately. Invalidate the active generation on a material change; a cosmetic label edit can reuse verified offers. From S09 invalidate the catalog revision/caches in the same transaction. A new enabled source schedules a coalesced sync after commit. Distinguish **Added; refresh failed** from **Could not add**.
6. Retire sources by a timestamp; retain historical provenance. If a management operation uses the source, wait or fail `source_busy`. If an installed ref requires a Flatpak remote, offer Disable and explain the removal constraint. Removing any source cannot uninstall apps. Reject edits to unmanaged remotes with `not_owned`.
7. On failure preserve the previous working version. If external state changed, restore only the exact owned before-image if safe and verify independently. If external state is uncertain, show `needs_repair` and block dependent installs until reconciled. A stale editor must refresh and compare rather than overwrite.

## Catalog sync

`catalog_sync(sourceKey, revision)` is independent for each source. Each source has at most one queued or running refresh. A manual refresh can include a bounded list of enabled sources; report each result. No network calls from rendering a page or typing a search.

```text
read enabled definition and revision → acquire or coalesce sync
  → obtain metadata with native verification or signed portable index
  → verify source identity, architecture, expiry, format and integrity
  → stream normalized offers into a new invisible generation
  → validate completeness, counts, duplicate IDs and mandatory fields
  → in one transaction: compare source revision and enabled state,
       swap active_generation, clear last_error, set last_success_at,
       bump catalog_state.revision, record completed sync
  → invalidate search view and schedule bounded cleanup of obsolete rows
```

- Stage in batches of 500 rows or smaller; bound decoded bytes and count, enforce a whole-generation time limit and check cancellation. A partial import, parse failure, stale revision, signature failure or suspicious empty replacement cannot replace a known good generation. A signed explicitly empty index with verified count zero can do so. Preserve a safe reason and timestamp for failure.
- Conditional fetches use ETag/Last-Modified where supported. `304` updates last-checked time only after verifying the cached artifact is still valid; it cannot extend signed expiration. Prefer manual refresh plus a coalesced background refresh when explicitly enabled and data is over 24 h old. Avoid refresh storms, retries on every focus or periodic work while hidden.
- Ordinary old-but-valid metadata is browsable with **Last refreshed …**. Expired, revoked, disabled, incompatible or stale-generation offers cannot be silently installed. At install time re-resolve the exact signed candidate or return a fresh review. Icons are optional and independently bounded. Never discard an entire verified catalog because one icon was unavailable.
- Ingest verified [AppStream](https://www.freedesktop.org/software/appstream/docs/) metadata when available. Fall back to native package name, summary and a local generic icon. Preserve native case and version ordering. Do not run package scripts to fill missing catalog fields.

| Adapter | Catalog evidence to pin before publishing an offer |
|---|---|
| Portable | Signed index and per-artifact SHA-256, byte count, architecture, relative download path and validity. |
| Flatpak | Full app ref, user remote, resolved commit and verified metadata. Runtimes are dependencies, not standalone app rows. |
| APT | Verified suite and Release/Packages generation, package/version/architecture, repository identity and artifact hash. |
| DNF | Repository metadata identity, NEVRA, checksum and actual verification policy. |
| pacman | Coherent repository database generation, exact package/arch/version and signature policy. |
| AUR | Published package-base metadata, split outputs, snapshot pin when resolved. Tag manual review; bulk listing is not a verified binary offer. |
| Alpine | Branch/component, verified native index, matching version, architecture and package pin. |
| Void XBPS | Profile snapshot, matching architecture repodata, package name, full `pkgver`, native architecture, size, SHA-256 and expected signer. |
| Slackware | Release tree, authenticated `PACKAGES.TXT` generation, series, exact relative package path, tuple with build, size, SHA-256 and detached signature policy. |
| Snap Store · S26 | [Verified channel observation](15-snap.md#store-input), publisher, snap ID, architecture, revision, size and native asserted digest. Manual system-scope offer only. |

### Void and Slackware verification

- **Void.** Match the profile's SHA-256 for the exact architecture repodata before trusting its records. Check the advertised public key against the scoped fingerprint; its presence alone does not authenticate the index. Require the [native signatures](https://docs.voidlinux.org/xbps/repositories/signing.html) of every remote package and dependency at fetch, in addition to the planned content pins. Reject a changed key or snapshot rather than importing a key interactively. A dropped local binary's private index is never a configured source.
- **Slackware.** Check the release fingerprint and signed `CHECKSUMS.md5.asc` against `CHECKSUMS.md5` where supplied. These legacy checks alone are insufficient. Require a trusted profile snapshot binding SHA-256 and exact byte counts for `PACKAGES.TXT` and selected artifacts; also verify the package's detached OpenPGP signature before apply. Check `PACKAGE NAME` and `PACKAGE LOCATION` against the permitted release/series and validated basename. Do not use rounded display sizes as exact pins. Missing evidence blocks the affected source or offer.
- **Both.** Validate relative paths before resolving them against the configured HTTPS mirror. Keep the previous complete generation on mismatches. Provide one real compatible mirror/snapshot and one rejected variant in each card's evidence. Editing a source never rewrites an installed guest.

## Signed documents

Use the same small envelope parser for portable indexes and Popular, with **different namespaces, purposes and trust roots**. This avoids maintaining two signature algorithms. The verification root for the directory ships with the release. A portable source uses its own pinned key. A directory key cannot sign arbitrary application bytes by implication.

```text
EnvelopeV1 = { schema: 1, keyId: bounded string, payload: base64, signature: base64 }
Signed bytes = ASCII("aio-pac/directory/v1") + NUL + exact decoded payload bytes
            OR ASCII("aio-pac/portable/v1") + NUL + exact decoded payload bytes
Signature = Ed25519 over signed bytes; verify with a maintained implementation.
Payload common fields = { schema:1, sequence, issuedAt, expiresAt, count, entries[] }
```

1. Bound transport and decoded sizes before allocation. Decode strictly. Select a non-revoked, purpose-appropriate verification key by ID. Verify signature **before** interpreting untrusted payload entries. Reject malformed UTF-8, duplicate keys, invalid structure, unknown schema and duplicate entry IDs. Do not reserialize arbitrary JSON to verify it.
2. Use checked integer sequence values and UTC timestamps. Reject `issuedAt` more than five minutes in the future, `expiresAt <= issuedAt`, expired replacements and validity beyond 30 days. Keep the highest accepted sequence and body digest. A lower sequence or equal sequence with a different digest is invalid. Equal sequence and equal digest is idempotent. Persist the portable equivalent with source verification state; key changes require a reviewed trust transition.
3. Validate `count` exactly. Validate every typed entry and its final URLs. Use bounded strings, no HTML, executable expressions, environment expansion, arbitrary argument templates or signing private material. A duplicate key or unsupported required field invalidates the candidate generation; keep the previous verified one.

### Portable index

Decoded entry contract (the envelope is separate):

```text
{ id, name, summary, provider: "appimage" | "tar", version, arch, channel,
  artifactPath, sha256, downloadBytes, installedBytes?,
  iconPath?, iconSha256?, aliases? }
```

`artifactPath` and `iconPath` are relative to the certified source base; icon path requires its hash. Verify the complete downloaded bytes, classifier, architecture and planned digest before reusing the portable install path. A signed `tar` label cannot override [archive dispatch](07-intake.md#archive-dispatch). A feed ID does not establish cross-provider equivalence. Verify a separately pinned curated identity mapping at S19.

## Popular directory

**S18 requires an actual publisher.** No production endpoint or key is specified in the repository. Product/release owners must supply them. Keep the runtime endpoint in validated release configuration, not a URL submitted by the page. A local fixture server supports deterministic CI but cannot satisfy the production publish gate.

Decoded directory entry contract:

```text
{ presetId, displayName, publisherLabel, description, rank, definition,
  supportedProfileReleases[], status: "active" | "withdrawn", reason? }
```

- `presetId` is a stable slug. `definition` uses the exact typed source schema; pre-validate it exactly as a manual addition. Calculate `presetDigest` over the canonical validated entry. Rank numerically ascending, tie by `presetId`. Display target, issuer, verification status and last check. AUR is always labeled as containing recipes.
- **Publisher:** maintain reviewed declarative entries, validate endpoint health, fingerprints, licenses and supported releases, run schema and negative fixtures, increment sequence, sign through the release signing service, and atomically publish to the configured static HTTPS location with ETag. Re-fetch and verify as a clean client. Never distribute signing credentials with the app.
- **Fetch:** offer Refresh on demand. On opening Popular in a visible online session request one conditional background refresh when the previous check is older than 24 h. Trigger via a typed refresh action, not a mutating GET. Cache only a verified envelope. A failed or offline refresh keeps the last-good view and shows staleness. After expiry display it for reference but disable one-click additions. No cache produces an explicit empty/error state and manual source form.
- **One-click:** user sees a current, compatible, verified, unmodified preset; **Add** sends only preset ID, digest, sequence and request key. Re-read the local verified envelope, expiry, support and duplicate state. If unchanged and trust policy allows, commit the preauthorized source change and schedule sync. No second form or package install. If data changed, require a new displayed selection; a conflict cannot silently replace a key. **Edit first** always creates a local draft with normal review.
- **Future editions:** a new directory sequence may show **Update available**. Never overwrite a user's edits or enable a disabled source. Show a diff for an explicit update. A withdrawn preset is removed from suggestions and its managed derivative flagged for review; block new auto-installs where trust was revoked. Existing installed applications and receipts remain intact.
- **Key rotation:** distribute the next trusted public key via a signed app release before switching signing keys. During overlap accept either explicitly allowed root. On revocation withdraw the affected key/entries via the trusted release process and require a verified newer directory. Reverting a bad directory means re-publishing last-good content under a **higher** sequence, never lowering the high-water mark.

**S18 implementation.** The release configuration is read from `AIO_DIRECTORY_URL`, the primary `AIO_DIRECTORY_KEY_ID` / `AIO_DIRECTORY_PUBLIC_KEY`, optional next-root variables and a comma-separated revoked-key list. The runtime never accepts an endpoint from the page. `directory_state` keeps the highest accepted sequence, exact verified envelope, payload digest, key id, issued/expiry/checked times, ETag and last error. `sources.preset_digest` binds the source to the canonical entry; `locally_edited` blocks automatic replacement. A refresh is a typed `directory_sync`; a one-click add re-reads the cached envelope, auto-confirms only the validated preset add and schedules one catalog sync. The test publisher in `tests/fixtures/directory/` and its independent Python verifier are lab material only. S18's production round trip remains blocked until the release owner supplies the endpoint, root and rotation procedure.

## Required race tests

Two adds of the same preset, duplicate endpoints with conflicting keys, simultaneous editors, disable during sync, refresh after source retirement, dropped connection during verification, failed external-remote read-back, older signed feed, edited preset on republish, cache eviction and offline restart. Verify DB pointers, provider state, eligible offers, existing receipts and what the user sees in each case.
