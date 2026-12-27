# 03 · Storage, identity and ownership

[Architecture](02-architecture.md) · [Operation protocol](04-operations.md) · [Validation](11-validation.md)

## Identity rules

1. Use integer `id` primary keys for local SQL joins. Expose `public_key` as a 32-character lowercase hexadecimal string generated from 16 random bytes for operations, installations and sources. Generate fresh keys even on reinstall. Do not construct a path from a package name, version, URL or display label.
2. `appKey` and `offerKey` are **64** lower-hex SHA-256 digests. To hash a tuple, encode each UTF-8 field as `u32` big-endian byte length followed by bytes, prepend a fixed domain/version field, and hash the concatenation. Use canonical normalized fields. Never join with a delimiter that a field might contain.
3. `offerKey = H("offer-v1", sourceKey, profile, provider, nativeId, version, arch, channel, artifactPin)`. A refreshed mirror of identical bytes can retain its offer key; its **source revision and generation still have to match**. Use the [catalog identity rules](10-discovery.md#identity) for `appKey`. Local-only entries use `H("local-v1", provider, ownershipKey)` until a reviewed mapping exists.
4. `ownershipKey` is a full digest over the provider's exclusive install slot, distinct from a display group. Portable: provider + payload digest. Flatpak: user scope + full application ref, independent of remote or commit. Guest: profile + architecture + native package name; AUR uses the **same Arch slot** as pacman. Host package (D40): host package manager + package name + architecture. The stored key also contains the version, so [S27.a](work/06-updates.md#s27a) keeps one active row per package by closing the others whenever it publishes or checks one. A repeated version change is a conflict, not consent to replace. A different provider can coexist through an explicit plan.
5. Store full SHA-256 digests for bytes, not merely size or timestamps. For signed data verify the specified exact bytes. For locally generated plan/receipt JSON use versioned fixed-field structs, stable ordering of lists and maps, integer quantities, UTF-8, compact serialization and a domain-separated digest. Hash the serialized bytes actually persisted. No floats, lossy path conversion or reserialization in TypeScript.
6. Dates are UTC timestamps, transmitted as RFC 3339 with `Z`. Use `laravel::now()` for application time and a monotonic clock for elapsed measurements. Use checked nonnegative integers for byte counts and durations. Never expose a SQL integer as a JS number outside the safe range.

**Additional slots.** S07.a keeps the portable `tar` slot regardless of the compression alias. S17.a/S17.b use the guest slot with the target profile's ABI and architecture, not the package's `noarch` spelling. A new XBPS revision or Slackware build does not create a second slot. At S25, Snap uses system scope and the canonical instance name across all channels, revisions and origins. A private SQLite constraint cannot coordinate other OS users; require [S24's external ownership proof](15-snap.md#scope-gate) too.

**Phase 2 delta (S27.a):** an accepted [outside update](16-updates.md#updates-made-outside-the-manager) keeps the installation key, `installed_at` and creating operation. It writes one new receipt generation with the observed version and locator.

**Phase 2 delta (S28.b):** the installation key and common directory remain stable. For a reviewed portable update only, preserve ownership of both payload-derived slots through the [update transaction](16-updates.md#update-transaction) and switch the active slot only with verified publication. No change to Phase 1 install or duplicate handling.

## Paths

`D` = desktop data directory for `com.kp.aiopacmanager`, normally `${XDG_DATA_HOME:-$HOME/.local/share}/com.kp.aiopacmanager`. Resolve using the same policy at UI startup and launch, pass the chosen value to the desktop runner, and assert `Tauri::data_dir()` agrees. `C` = corresponding app directory under `${XDG_CACHE_HOME:-$HOME/.cache}`. Ignore relative XDG values. Use an injected private root in tests.

```text
D/
  aio-pac-manager.sqlite          desktop registry and journal (existing filename)
  .app_key                        managed by the vendored runtime
  storage/logs/                   bounded, redacted logs; configure the actual log sink
  locks/ui                        one open exclusive lock for the UI lifetime
  locks/apps/<installationKey>    shared launch / exclusive change lock
  backups/<schema>-<timestamp>/   verified SQLite backup + inventory summary
  staging/<operationKey>/
    input                         exact private copy, never the original path
    work/                         unpack, verification and provider scratch
    entry/                        candidate directory for atomic publication
  apps/<installationKey>/         THE common managed application directory
    manifest.json                 versioned receipt, digest in SQLite
    launch.desktop                stable entry for every launchable app
    icon.png                      optional normalized local image
    inventory.json                portable file list and digests where needed
    payload/                      AppImage or tar files only
  retired/<operationKey>/         owned entry temporarily withdrawn for removal
  user-data/<installationKey>/    separate guest home; preserved after removal
C/
  icons/<digest>.png              bounded, regenerable catalog icon cache
  downloads/<digest>              verified optional cache; never authoritative
  sources/<sourceKey>/            disposable metadata scratch, not the live directory
XDG_DATA_HOME/applications/       app-owned exported desktop entries where needed
```

- Example: **Show in folder** for either a Flatpak or an AppImage always reveals `D/apps/<installationKey>/`. The details panel also says `Flatpak · user · app/...`, `Podman · <profile> · <image>`, or `Managed files · payload/`. Do not present a remote ref as a host directory.
- Stage the publishable entry on the same filesystem as `apps/`. Download cache entries may require a bounded copy and re-hash. Use private directories, restrictive initial permissions, exclusive temporary creation, no-follow operations relative to opened directory handles, atomic no-replace rename, file flush and parent directory sync. If atomicity is unavailable, fail before applying. Recheck the root/owner, not a string prefix.
- Keep stable lock files; lock the open handle, not existence of a sentinel. A stale filename is harmless. Another UI process reports **Already open** before migrations. A launcher can run when the manager is closed. Never remove or recreate a locked file to resolve contention.
- Treat `D` as non-public data. Neither Laravel's public mount nor a WebView asset protocol may address it. Do not mix browser `storage/app/database.sqlite` with the desktop database. Never carry a dev `.env`, database or `public/hot` into a release.

## Logical schema

Use compiled, forward-only Rust migrations under `database/migrations/`, following the sibling `migrate(tx: &mut Transaction<'_>)` pattern, with schema builder operations and bound statements for SQLite-specific indexes. `build.rs` already watches this directory. Never edit shipped migrations. Use `#[model]` with factory states beside that model and re-export from `src/models/mod.rs`. Serialize dedicated view objects.

Notation: `U` unique, `?` nullable, `FK` restricted reference unless stated, `ts` UTC timestamp. All tables except append-only or singleton tables have `created_at, updated_at`. Required fields are non-null. Use bounded strings or `TEXT` plus length/enum validation. For SQLite, enable and prove FK enforcement on **every** connection; validate JSON with typed deserialization and version checks even if DB JSON checks are available.

```mermaid
erDiagram
  SOURCES ||--o{ OFFERS : publishes
  SOURCES o|--o{ INSTALLATIONS : provenance
  INSTALLATIONS o|--o{ OPERATIONS : targets
  OPERATIONS ||--o{ OPERATION_EVENTS : journals
  OPERATIONS ||--o| INSTALLATIONS : creates
  CATALOG_STATE ||--o{ SOURCES : versions
```

The diagram shows logical relationships. Some keys are intentionally copied as historical values; a source or offer disappearing must never delete an installation.

### Library tables

**S02 · `installations`**

| Fields | Contract |
|---|---|
| `id`, `public_key U`, `ownership_key`, `app_key` | Immutable install ID and slot. The display mapping can be refreshed from verified data without changing the slot. |
| `provider`, `profile`, `native_id`, `version`, `arch`, `channel`, `display_name` | Values observed on install. For a local app of unknown version, store explicit `unknown`, not a guessed version from a filename. |
| `state`, `revision` | `pending`, `installed`, `removing`, `needs_repair`, `removed`; start revision 1 and increment on durable transitions. |
| `source_key?`, `source_revision?`, `origin_json`, `artifact_pin` | Historical snapshot, even after source retirement. Local origin stores a safe label and hash, never the picked path. |
| `created_by_operation_key U`, `locator_json?`, `receipt_json?`, `receipt_digest?` | One install operation per new copy. The last three must exist to reach `installed`. No FK to a future table in S02. Locator is provider-specific typed data. |
| `installed_at?`, `removed_at?`, `last_observed_at?`, `problem_code?` | Set only on the corresponding observations. Removed rows are history, never launchable. |

Indexes: partial unique `ownership_key WHERE state <> 'removed'`; `(state, display_name, id)`; `(source_key, state)`; `(app_key, state)`. Enforce at most one active owner even with racing confirmations. The creating operation can be found by its immutable key without cyclic schema dependencies.

### Journal tables

**S03 · `operations`**

| Fields | Contract |
|---|---|
| `id`, `public_key U`, `request_key U`, `request_digest` | One immutable request key per user action or native item. Same key with a different intent is rejected. |
| `kind`, `state`, `revision`, `phase`, `cancel_requested` | Closed enums in [state machine](04-operations.md#state-machine); revision starts at 1. Progress alone does not invalidate a review. |
| `installation_key?`, `source_key?`, `display_label`, `intent_json` | Safe versioned intent; an install reserves its installation key before applying. No raw handles or original paths. |
| `plan_json?`, `plan_digest?`, `expires_at?`, `confirmed_at?` | Immutable version of what was reviewed. Replanning clears all approval. Persist the selected source, versions, hashes and choices. |
| `checkpoint_json?`, `progress_permille?`, `error_code?`, `error_detail_json?` | Reconciliation data and small presentable failure details. `null` progress = indeterminate; otherwise 0–1000. |
| `started_at?`, `finished_at?` | Queued time is `created_at`. `finished_at` only for terminal rows. |

Indexes: `(state, created_at, id)` for queue claims; `(installation_key, id)`; `(source_key, state)`; `(updated_at, id)` for activity. Store operation event rows and state changes in the same transaction.

**S03 · `operation_events`**: `id`, `operation_id FK operations.id`, `seq`, `event`, `state`, `phase`, `data_json?`, `recorded_at`. Unique `(operation_id, seq)`. Append a row for a transition, side-effect intent, observation, cancellation or error, not every byte. Store sequence numbers under the same writer transaction. Delete subordinate events only when their terminal history is eligible for pruning.

### Source tables

**S08 · `sources`**

| Fields | Contract |
|---|---|
| `id`, `public_key U`, `kind`, `profile`, `label`, `endpoint_key` | Canonical endpoint key includes kind, profile, normalized base and release/components. Duplicate aliases cannot circumvent uniqueness. |
| `config_json`, `revision`, `enabled`, `retired_at?` | Closed typed config; positive revision changes for any user edit or enable/disable. Retired rows leave historical provenance. |
| `trust`, `verification_json`, `managed`, `preset_id?`, `preset_sequence?`, `preset_digest?`, `locally_edited` | Public verification material/fingerprints only. `preset_digest` binds the exact canonical Popular entry; `locally_edited` blocks automatic replacement. External user Flatpak remotes are marked unmanaged. No private credentials. |
| `active_generation?`, `last_attempt_at?`, `last_success_at?`, `last_error_code?`, `etag?` | Old visible generation survives a failed refresh. An edit that changes identity/trust invalidates it immediately. |

Indexes: partial unique `endpoint_key WHERE retired_at IS NULL`; `(profile, enabled, retired_at)`; partial unique `preset_id WHERE retired_at IS NULL AND preset_id IS NOT NULL`. Source revisions and catalog generations have separate meanings.

**S09 · `catalog_state`**: one row `id=1`, `revision`, `updated_at`, `identity_version`. Increment `revision` in the transaction that changes visible offers, source eligibility or identity mapping. `identity_version` records the reviewed registry generation and triggers a bounded remap when it changes. Use both for cache invalidation and stale pagination, not as a substitute for validating the chosen source.

**S20 search index (no migration).** Catalog search uses a process-local, disposable compact normalized index keyed by `catalog_state.revision` and normalization version; it is rebuilt from active offers in bounded batches and never persisted. No search table or schema change was introduced. Repository icon ingestion remains the separate S09 open cell. S21 selection evidence is stored only inside the immutable operation plan JSON/digest (and Intent until planned); network samples remain in memory and expire by age; no new table or migration was introduced.


**S09 · `offers`**: `id`, `source_id FK sources.id`, `generation`, `offer_key`, `app_key`, `provider`, `profile`, `native_id`, `version`, `arch`, `channel`, `display_name`, `summary?`, `group_name?`, `group_summary?`, `canonical_id?`, `edition?`, `release_line?`, `auto_allowed`, `group_registry_version`, `aliases_json`, `icon_digest?`, `artifact_pin`, `download_bytes?`, `installed_bytes?`, `metadata_json`, `created_at`. Include availability/verification facts in versioned metadata; compute current eligibility at read time. `generation` is a fresh 32-hex key per sync. The group columns are a forward projection of the reviewed identity registry; a registry version change remaps offers in bounded batches before grouping reads.

- Unique `(source_id, generation, offer_key)`; indexes `(source_id, generation, app_key)`, `(app_key, offer_key)`, `(offer_key, generation)`. Never look up by display name alone. Query only enabled, non-retired sources with `offers.generation = sources.active_generation`.
- Insert a new generation in bounded batches, verify counts and hashes, compare source revision, then swap the source pointer and increment `catalog_state.revision` atomically. Unreferenced rows are disposable. An old plan holds exact signed facts, not a pointer requiring its old rows to survive forever.
- S20 search keys are a bounded, rebuildable read index over these rows. Probe results are short-lived memory, not permanent browsing history.

**S18 · `directory_state`**: singleton `id=1`, `highest_sequence`, `payload_digest`, `verified_envelope`, `key_id`, `issued_at`, `expires_at`, `checked_at`, `etag?`, `last_error_code?`. Preserve highest accepted sequence across expiry; only replace the envelope after full verification. Keep the trusted root in the signed application release, not in the feed itself.

### Transaction rules

- Use `db::transaction` for short model/state changes. Compare `WHERE public_key = ? AND state = ? AND revision = ?` and require exactly one updated row. A unique violation or zero-row update is a deterministic conflict, not a reason to repeat external work.
- No file copies, subprocess, network, dialog, waiting on another lock, or spawned task inside the transaction. Notify the executor only after commit. It re-reads the row; an in-memory message is never proof of durable work.
- Prove busy-timeout behavior using two independent connections. Bound retries of **DB-only** transactions to three attempts with short jitter. Do not assume WAL is enabled; benchmark and explicitly configure only if needed. Backups must be transaction-consistent whether WAL is on or off.
- Test true commits and restart with a disposable file DB and multiple application lifetimes. `refresh_database()` is ideal for HTTP features, not an abrupt-process-exit simulation.

## Receipt

The on-disk `manifest.json` and SQLite `receipt_json` are the same bytes. The digest lives outside those bytes. Example data uses fictional IDs and hashes. `receiptVersion` versions the file format; `generation` is the immutable content revision of this installed copy, independent of the SQL row's changing state revision.

```json
{
  "receiptVersion": 1,
  "installationKey": "1b17d5a02f5d4cf9ad5da4c16265fe82",
  "operationKey": "2c28e6b1306e4df8be6eb5d273760f93",
  "generation": 1,
  "provider": "appimage",
  "profile": "portable",
  "identity": {"nativeId":"org.example.Clock","version":"1.2.0","arch":"x86_64","channel":"local"},
  "origin": {"kind":"file","label":"Clock.AppImage","sourceKey":null},
  "artifactPin": "fefefefefefefefefefefefefefefefefefefefefefefefefefefefefefefefe",
  "locator": {"kind":"portable","entry":"payload/app.AppImage"},
  "inventoryDigest": "abababababababababababababababababababababababababababababababab",
  "exports": [{"kind":"desktop","name":"com.kp.aiopacmanager.i1b17d5a02f5d4cf9ad5da4c16265fe82.desktop","digest":"cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd"}]
}
```

| Locator variant | Allowed fields and recovery observation |
|---|---|
| `portable` | Relative entry under `payload/`; verify inventory digest and regular executable before launch. Inventory lists every owned path relative to payload, type, mode, byte count and file digest, sorted by path. |
| `flatpak` | `scope=user`, `ref`, `origin`, `commit`. Query the user installation; an identical system ref is a different object. Never enumerate or delete OSTree object files. |
| `guest` | `imageId` with `sha256:` prefix, `profileDigest`, `packageIdentity`, validated `entryId` and guest executable tuple, optional `recipeDigest`. Match image ID and manager/installation labels and query the installed package inside the image. |
| `native` · D40 | Host package manager, package name, observed version and architecture, `entryId` and executable tuple. Query the host package database. The version is an observation, not part of the identity. |
| `snap` · S25 only | System scope, canonical instance, snap ID, publisher ID, revision, verified native SHA3-384, proof digest, daemon installation generation and change ID, validated app entry. Compare with live provider state and the [ownership checks](15-snap.md#launch-and-removal). The source channel is provenance, not an uninstall key. |

For `guest`, keep XBPS name, full `pkgver`, native architecture and libc, or Slackware name, version, architecture and full build tag, in the typed `packageIdentity`. Store the staged SHA-256 separately from native signature evidence. At S25 journal daemon IDs per effect; retain the verified snapshot reference and restore instructions with the removed record, never the snapshot contents. Add readers before writing new variants; extend SQL constraints by forward migration only where required. Test old portable and guest receipts across the upgrade.

No receipt grants arbitrary file or command authority. Derive export directory and filename from type and key, compare the digest of the actual file, reject unexpected components, and validate all locator fields again when loading. Keep ordinary application-generated data out of `payload/`. A changed file or unrecognized directory entry requires review; never infer ownership from a path alone.

## Launch integration

1. Generate `launch.desktop` using the [Desktop Entry specification](https://specifications.freedesktop.org/desktop-entry/latest/exec-variables.html). `Type=Application`, sanitized `Name`, local `Icon` or theme fallback, `Terminal=false`, and `Exec` pointing to the stable installed manager executable with the literal `--launch` and one validated installation key. Escape according to desktop-entry rules, not shell rules. Never copy a package's raw `Exec`, additional actions or arbitrary field codes to the host.
2. Export `com.kp.aiopacmanager.i<key>.desktop` in the user's applications directory for portable and guest apps. Check for conflicts, publish atomically, validate using `desktop-file-validate` in tests, and track its exact digest. Use Flatpak's own exported entry where present. S25 requires a working snapd-owned export. Never overwrite, duplicate or withdraw a provider-owned menu entry. Keep a common private `launch.desktop` even then.
3. The fast path opens the known DB read-only, without a UI server, takes a shared per-app lock, checks `installed`, compares receipt digests, validates key, schema and provider state, then starts the selected provider from typed fields. Use the existing SQLite stack. Do not resolve a different package from the network. If the schema is unreadable direct the user to open the manager.
4. The launch supervisor waits for its direct child with the app lock held and releases on exit. Check provider-reported running instances as well before removal. If a forked app cannot be tracked, report the limit and do not promise to terminate it. Closing the manager must not close an already launched app.
5. Treat the launcher path as a release ABI: native packages install a stable absolute executable. If the binary moves, repair only unmodified owned entries after revalidation. Test spaces, non-ASCII app names, percent signs and launch from a working directory outside the checkout.

## Retention and upgrades

- Staging is private. Delete uncommitted inputs on safe cancel, failure or expiry when no worker holds them; clean abandoned scratch at recovery. Keep evidence needed by `needs_repair`. Keep `retired/` only until absence and cleanup are verified. Never auto-delete unrecognized files.
- Default to 30 days of terminal operation detail, capped at the most recent 1,000 terminal entries; keep unresolved events, active provenance and current receipts. Keep removed tombstones for 30 days, longer if needed for preserved data references. Reused request IDs are rejected while retained; ownership constraints survive pruning.
- Cap regenerable icon/download cache with LRU eviction, excluding active pins. Keep two verified pre-upgrade database backups, rotating **after** successful migration and health checks. Never evict app payloads, user data, active receipts or pending recovery material to meet a cache target.
- Before a schema-changing launch, hold the UI lock, quiesce writers, take a SQLite online backup or a supported consistent snapshot, verify integrity and schema on an independent read, and record the receipt digest inventory. Do not just copy a live `.sqlite` file. If preflight cannot complete, keep the old DB and block migration. Forward-only migrations require [restore and roll-forward procedures](14-delivery.md#upgrades-and-recovery).
**S22 packaging and restore (no migration).** The candidate schema remains the nine compiled migrations. `library::prepare` refuses a database whose recorded migration count exceeds the compiled schema, cleans incomplete `schema-*` backup directories left by an interrupted run, verifies the pre-migration copy, and backs up under the existing two-slot rotation. `services/recovery.rs` validates a backup's summary, byte size, SHA-256, SQLite integrity and schema before staging a verified copy, requires the exclusive UI lock/writers stopped, retains the displaced database plus sidecars, atomically replaces the database, and reconciles `apps/<key>/manifest.json` and exported desktop files. Missing/changed copies are marked `needs_repair` for review; unknown app directories and unresolved operations are reported and never deleted. The per-user XDG root and newly created storage directories use 0700 and `.app_key` uses 0600; package files under `/usr/lib/aio-pac-manager` are read-only.
- Respect [XDG base directory rules](https://specifications.freedesktop.org/basedir/latest/). Test unset, overridden, read-only, low-space, wrong-owner and relative roots. Back up the database independently of provider data; restoring a DB alone never proves an app is installed.
