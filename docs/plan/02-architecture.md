# 02 · High-level architecture

[Plan](README.md) · [Requirements](01-requirements.md) · [Low-level storage](03-storage.md) · [Execution](04-operations.md)

## Existing system

Inspected at `44f39cf`. These facts constrain the design. Verify versions against the lockfiles on each new implementation baseline.

| Actual code | Consequence |
|---|---|
| [`Cargo.toml`](../../Cargo.toml), `Cargo.lock`, [`package.json`](../../package.json) | Rust 2024, minimum 1.99, library `app`, `laravel-rust` 0.3.0 with SQLite, Inertia and MiniJinja; Tauri 2.13.0. React 19, Inertia v3, strict TypeScript, Tailwind v4 and Vite Plus already exist. |
| [`src/app.rs`](../../src/app.rs), [`src/main.rs`](../../src/main.rs), [`src/routes/web.rs`](../../src/routes/web.rs) | Shared builder, web and API groups, session model, Inertia middleware and `/up`. `/` is `Welcome`; `/api/version` is a starter endpoint. No package domain yet. `src/config/cors.rs` permits arbitrary origins on `api/*`; management belongs on protected `web` routes only. |
| [`src/bin/desktop.rs`](../../src/bin/desktop.rs), [`tauri.conf.json`](../../tauri.conf.json) | Identifier `com.kp.aiopacmanager`, window 1180×780, minimum 800×560, menu/tray, auto-migrated `aio-pac-manager.sqlite`. Windows are created in Rust. `csp` is null and the capability currently covers `*`. No `frontendDist` is expected. |
| [`crates/laravel-rust-tauri/VENDORED.md`](../../crates/laravel-rust-tauri/VENDORED.md), its `src/desktop.rs`, `server.rs`, `security.rs`, `provider.rs` | Vendored 0.1.1 adjusted for framework 0.3.0. One process runs a guarded ephemeral `127.0.0.1` server, bootstraps the main WebView and injects a live `Tauri`. The web command gets a detached handle. Desktop hooks exist; the vendor window-event handler does not implement intake. |
| Its `src/storage.rs`, [`src/config/database.rs`](../../src/config/database.rs), [`build.rs`](../../build.rs) | Desktop paths and a local app key are prepared at startup. Browser SQLite defaults to `storage/app/database.sqlite`. Migrations are compiled Rust modules. Directory creation alone does not prove Laravel reads assets or writes logs at the correct packaged paths. |
| [`resources/views/app.html`](../../resources/views/app.html), [`resources/js/app.tsx`](../../resources/js/app.tsx), [`vite.config.ts`](../../vite.config.ts) | Template uses a remote font. Desktop needs `public/build` and runtime views; it does not start Vite. `npm run check` excludes Markdown formatting. There is no installed end-to-end test script. |
| [`src/testing.rs`](../../src/testing.rs), [`tests/`](../../tests/), [CI](../../.github/workflows/ci.yml) | Isolated DB, in-memory sessions/test stores, sync test queue; only two application smoke tests. CI declares PostgreSQL and omits explicit Linux WebView build dependencies. Capture actual results before claiming a failure or fix. |

## System context

The manager is a local desktop application with an embedded HTTP interface. Its only remote inputs are explicitly configured package sources, pinned runtime images and the curated directory. The user's OS is the identity boundary. The per-user release needs no service account, cloud control plane, system daemon or external queue worker. The [post-S23 Snap proposal](15-snap.md#scope-gate) depends on an existing system service and is outside the diagrams below until Q11 is resolved.

```mermaid
flowchart LR
  U[Linux desktop user] --> FM[Nautilus or Dolphin]
  FM -->|native file drop| M[AIO PAC Manager]
  U -->|search, review, install, remove| M
  M -->|verified metadata and package downloads| R[Repositories and directory]
  M -->|user installation| F[Flatpak]
  M -->|optional managed guests| P[Rootless Podman]
  M -->|portable apps and receipts| D[XDG data and SQLite]
  M -->|launch entries and icons| X[Desktop menus]
  X -->|launch installed app| A[GTK or Qt application]
  A --> W[Mutter or KWin: Wayland or X11]
```

**Ownership:** the manager owns its private paths, journal, exported files it created and exact labeled provider resources it recorded. The OS owns desktop state. Flatpak owns its refs, runtimes and exports. Podman owns OCI storage. Providers are authoritative about what is installed; SQLite is authoritative about what this manager intended and owns. Disagreement requires reconciliation.

## Runtime decomposition

```mermaid
flowchart TB
  subgraph Desktop[One desktop process and system WebView]
    N[Tauri native shell: window, picker, drops]
    V[React + Inertia pages]
    G[Loopback guard + web middleware + desktop gate]
    H[Resource handlers and typed input]
    Q[Catalog and installed read models]
    A[Plan, confirm, cancel, reconcile actions]
    W[Single operation executor]
    L[Library and desktop integration]
    P[Typed package adapters]
    C[Source refresh, selection and search]
    N -->|owned file handles| A
    N -->|fixed wake-up signal| V
    V -->|same origin| G --> H
    H --> Q
    H --> A
    A -->|durable intent then notify| W
    W --> L
    W --> P
    W --> C
  end
  Q --> DB[(SQLite)]
  A --> DB
  W --> DB
  L --> FS[App data, staging, XDG exports]
  P --> FP[System libflatpak, user scope]
  P --> OCI[Rootless OCI runtime]
  P --> FS
  C --> NET[Verified sources and HTTPS]
  C --> DB
```

The browser development entry point shares components and render handlers. It can render an empty or explicitly seeded development catalog from its own test data. It never gets the desktop executor, native intake, management routes with effects, desktop paths or live source coordinator. No `window.__TAURI__` flag, HTTP parameter or environment variable from the UI grants desktop access.

## Startup and shutdown

1. **Dispatch:** `src/bin/desktop.rs` accepts the normal UI invocation and, from S05, a narrowly typed `--launch <installationKey>` fast path. The latter validates a receipt and launches that exact installed app without a server, migrations or new manager window. Management is desktop UI-only through the first release. [Phase 2 CLI](18-cli.md#execution-and-locks) and [Open With](19-open-with.md#native-activation-and-intake) add native Rust entry points with the same user boundary.
2. **Before migrations:** resolve the per-user data directory once; pass the same absolute root through `Desktop::data_dir`. Acquire the nonblocking UI lock, verify storage and take the required consistent backup before `.auto_migrate(true)` runs. The small launcher uses the per-install lock, not the UI lock. See [layout](03-storage.md#paths).
3. **Bind services:** keep `Desktop::new(app::configure)` and `TauriServiceProvider`. Use `.configure_laravel` and builder `with_services` for shared desktop runtime state. Install native event handling via `.configure_tauri`. Do not replace the vendored `.setup` or patch the vendor just to add an event listener.
4. **Serve:** the vendored runner prepares paths, binds the ephemeral address, boots Laravel, applies the desktop SQLite URL, runs migrations and opens `main` through its guarded bootstrap. Preserve the guard and Laravel web session/CSRF checks. Return a response CSP for loopback pages. Packaged mode must load only built local content.
5. **Become ready:** `.on_ready` is asynchronous and may follow the first GET. Start `initializing`; serve the read shell immediately, gate changes, reconcile pending rows and then signal `ready`. A stop or failure during recovery leaves a visible problem, not an apparently empty library. Run database work in `Application::scope` when entering from the native runtime.
6. **Interact:** handlers accept short requests. The journal owns the queue; a single in-process task drains it. A native drop and the picker converge before classification. Source refresh never blocks a UI thread or runs on every search. Start the Podman or Flatpak work only when that feature is used.
7. **Exit:** no reliance on a tray for recovery. Route window close and menu/tray quit through the same decision: allow idle exit, offer to wait during a non-cancellable provider commit, cancel safe stages on request. A forced session exit is handled by the journal. The vendored server's short shutdown timeout is not a durability guarantee.

## End-to-end sequences

```mermaid
sequenceDiagram
  actor User
  participant Shell as Tauri or Inertia
  participant Action as Domain action
  participant DB as SQLite journal
  participant Worker as Executor
  participant Provider
  participant Library as XDG library
  User->>Shell: Drop file or click Install
  Shell->>Action: Native file handle or catalog IDs
  Action->>DB: Deduplicate and persist queued_plan
  Action-->>Shell: Operation key
  Worker->>DB: Claim planning
  Worker->>Provider: Inspect or resolve without installing
  Worker->>DB: Persist reviewed plan, digest, expiry
  Shell-->>User: Source, target, sizes, trust, effects
  User->>Shell: Confirm this revision
  Shell->>Action: Operation key and plan stamp
  Action->>DB: Compare and set queued_apply
  Worker->>DB: Claim; journal intent before external effect
  Worker->>Provider: Revalidate; apply exact plan
  Worker->>Provider: Observe actual installed identity
  alt Matching observation
    Worker->>Library: Publish receipt and launcher
    Worker->>DB: Commit installed record and success together
    Shell-->>User: Open or Show in folder
  else Absent, changed or uncertain
    Worker->>DB: Record verified failure or needs_repair
    Shell-->>User: Explain and offer bounded recovery
  end
```

**Removal is symmetric but not a generic recursive delete.** Look up one installation → compare the receipt and current provider → show the impact → lock the copy → stop if in use → withdraw owned exports → remove that exact ref, image or private payload → verify absence → retain history and separate user data. Recheck ownership before every destructive step. [Removal details](04-operations.md#remove).

**Discovery is independent of the install loop.** A refresh builds an invisible generation, verifies it and switches one pointer in a short transaction. Searches read the latest good generation without making network calls. An Install click freezes one measured offer into a plan. A source edit invalidates dependent uncommitted plans, not existing apps.

## Code map

Names below are proposed paths relative to the repository. Create modules only on the owning card. Prefer a single cohesive file first. Export new module roots from `src/lib.rs` and existing `mod.rs` files as needed.

| Layer | Destination and responsibility | Forbidden dependency |
|---|---|---|
| Native composition | `src/bin/desktop.rs`, `src/services/desktop.rs`: roots, locking, event registration, executor lifetime and `--launch` dispatch | Business rules in callbacks or scripts built from user input |
| Request boundary | `src/routes/web.rs`, `src/http/middleware/desktop.rs`, `src/http/handlers/{catalog,installations,operations,...}.rs` as listed in [contracts](06-contracts.md#routes) | Blocking I/O, arbitrary commands, package solving |
| Use cases | `src/actions/{intake,operations,installations,repositories,catalog}.rs`: typed data, state changes, transactions | UI framework types below the handler |
| Durable records | `database/migrations/*.rs`, `src/models/{operation,installation,source,offer}.rs`, `src/models/mod.rs` | Process spawning, serializing raw models into props |
| Pure rules | `src/support/{package,plan,failure}.rs`: keys, discriminated plans, outcome types and validation; keep single-use types with their feature | Environment lookups, network, mutable global state |
| Execution | `src/services/{executor,library,launch,runner}.rs`: locks, disk I/O, supervision, receipt projection and integration | Route handlers and raw request fields |
| Providers | `src/services/packages/`: `appimage`, `archive`, `flatpak`, `guest`, `apt`, `dnf`, `pacman`, `aur`, `apk`, `xbps`, `slackware`; `snap` only after S24. Match a closed enum; share guest code. | Executable feed definitions, an extensibility framework or second dependency solver |
| Sources and index | `src/services/{sources,directory,catalog,selection}.rs`: typed endpoints, signatures, last-good snapshots, normalized keys and measurements | Unbounded network fan-out, mutating the library |
| UI | `resources/js/{pages,layouts,components,types}/`, `resources/css/app.css`, `resources/views/app.html` | Paths, shell commands, private manifests, provider-specific business rules |
| Tests | `tests/*.rs`, `tests/support/`, `tests/fixtures/`, `tests/e2e/` as needed. Match [test layers](12-testing.md#layers). | Developer home, ordinary host package database, unconditional internet |

### Dependency budget

At this baseline `Cargo.lock` already resolves `rusqlite` 0.43, `sha2` 0.11, `rustix` 1.1, `url` 2.5, `image` 0.25, `ring` 0.17 and `tempfile` 3.27 transitively. Prefer existing framework facilities and compatible locked versions when they meet the requirement. A transitive dependency is **not** a public application API: declare a direct dependency and its minimum features only on the card that uses it. Check for multiple SQLite `links` crates and incompatible GLib versions before changing native features. Keep test-only dependencies out of release builds.

| First use | Decision guidance for the implementing agent |
|---|---|
| S02 | OS randomness for IDs, SHA-256 for pins, standard file locks where adequate, directory-handle operations for containment. Use the same SQLite library family for consistent online backup and read-only fast launch. |
| S03–S05 | Use existing Tokio/runtime and Tauri hooks. Add a parser for a specific binary format only after demonstrating bounded non-executing reads. Avoid a desktop scripting bridge. |
| S07 | Use maintained streaming tar and compression decoders, enabling only the supported codecs. Measure the binary delta; a general archive extractor with command hooks is not necessary. |
| S08–S10 | Reuse the existing HTTP client where it can enforce limits; use a maintained Ed25519 verifier, URL parser, restricted raster decoder and system Flatpak binding. Keep trust policy in application code. |
| S11–S17.b | Prefer the installed rootless runtime and distro-native tools within pinned guest profiles. No bundled engine or daemon. A compatibility failure is a reason to disable a profile, not download a different tool at runtime. |
| S19–S21 | Add Unicode normalization only when search needs it; test compact local matching and HTTP timing before accepting any external indexing or diagnostics service. |
| S24–S26 | Measure the optional local `snapd` client, bounded SquashFS reader and assertion verifier separately. No bundled daemon, daemon installation or startup dependency for other formats. |

## Decision record

These are **proposed** decisions unless explicitly marked existing. A future agent appends a dated revision if evidence changes one. Keep the original rationale and link superseding IDs; the current handoff lists only active deltas.

| ID | Decision and rationale | Cost / validation trigger |
|---|---|---|
| D01 | Retain the existing single Rust/Tauri application, Inertia and system WebView. The starter already shares routes and typed services. | GTK-based host needs real Qt interoperability tests, not a second UI toolkit. |
| D02 | Guard all management in the embedded desktop. Development web is preview-only. Use existing web middleware and native injection. | Test both entry points, including direct requests. Reconsider only with a separately specified remote product. |
| D03 | One per-user SQLite journal and one executor; commit intent before external work. Wake by notification, recover by scanning durable rows. | Less parallel throughput; prevents conflicting package transactions and eliminates a separate queue worker. Revisit only if measured queue latency fails. |
| D04 | Common real app directory and receipt; provider-specific physical storage. No relocation of a Flatpak deployment or OCI graph. | Users see both managed path and provider location. Q2 is the interpretation checkpoint. |
| D05 | Match [APX](https://github.com/Vanilla-OS/apx) behavior with typed profiles and rootless Podman. Per-app derived images isolate uninstall and share base layers. [Distrobox](https://distrobox.it/) deliberately integrates host resources, including home, so it is not the AUR build boundary. | Optional runtime and image disk cost; prove real sockets, launch, idle cleanup, storage and supported guest versions at S11. |
| D06 | Use system libflatpak transactions in full Linux builds, scoped to the current user. Keep remote and runtime ownership with Flatpak. | Full packages need the correct shared library. Validate GLib compatibility and runtime transaction previews before enabling. |
| D07 | File-picker and drop paths stay in Rust. The page receives opaque keys and a fixed wake-up signal. | Must test native Linux drag event routing and the portal path lifetime; DOM file inputs alone cannot prove it. |
| D08 | Keep catalog and search local. Combine offers only through verified mappings. Rank on demand with bounded measurements. | Some unrelated-looking duplicate rows are better than installing the wrong app. Require search and network vectors. |
| D09 | Signed, versioned popular directory; user-edited sources remain local. Never ingest executable manager definitions. | Needs a publisher and key rotation plan. Offline cache remains useful. |
| D10 | XDG standard directories and desktop entries; system theme, local icons, optional tray. | Requires desktop-specific certification and correct filename/Exec encoding. |
| D11 | Use installed framework docs and fakes for request tests, isolated real files for actual file semantics, and real Linux sessions for native behavior. | A headless green check alone cannot certify an OS integration. |
| D12 | **Proposed (S00), resolved by S01 measurement.** The starter Welcome page measured ≈346 MiB PSS. The replacement shell measures **≈219.4 MiB** settled, meeting the provisional ≤220 MiB empty target. Keep the target; no budget change. | The S00 reading was a temporary starter page, not the product shell. Re-measure when the shell gains supported pages or a provider process; gate on the measured baseline + growth cap. |
| D13 | **Proposed (S02), superseded by D14.** The settled empty shell measured 221.2 MiB; an interim 224 MiB ceiling was proposed. | Kept for history; S03 added the journal/activity pages and moved past this ceiling. |
| D14 | **Proposed (S03 measurement).** Active idle median **227.3 MiB**, p95 241.4 MiB (WebKit suspension lowers the tree to ~134 MiB). Use a **232 MiB median / 248 MiB p95** interim ceiling for the active multi-page shell, keep the `B0 + 40 MiB` growth cap, and re-measure at S05/S23. | The WebView dominates memory and the high/low spread is large. Do not call 220 MiB met; if growth passes the new ceiling, optimize or record another decision. Owner confirmation requested. |
| D15 | **Proposed (S05 recheck).** Same-session 12-sample idle A/B: S04 checkpoint **331.5 MiB** median/p95 vs S05 **286.6 MiB**; S05 adds **~1.16 MB** binary and **6.7 KiB** gzip assets with no new dependency. The earlier 227.3/228.7 MiB series is not directly comparable to this session state. Keep D14's ceiling open, require a fresh-login-session series at S23, and report the A/B alongside the absolute value. | The WebKit process (not the manager) dominates the spread; changing sessions moves the absolute by tens of MiB. A regression claim needs a same-session baseline, but the 220 MiB aim still cannot be claimed. Affects S05/S23 and X05; owner confirmation requested. [Evidence](evidence.md#s05-01--appimage-install-launch-and-safe-removal). |
| D16 | **2026-12-12 · proposed · R13/R25/R26.** `.tgz` and `.txz` describe compression shared with Slackware; XBPS also uses tar. [S07.a](work/02-library.md#s07a) reserves package metadata before portable entry selection instead of routing by suffix. | E07.a must keep ordinary bundles working and refuse mixed/incomplete packages. Reuse existing decoders. Do not reinterpret prior receipts. |
| D17 | **2026-12-12 · proposed · extends D05 · R25/R26.** Add independent Void XBPS and Slackware pkgtools guests after Alpine. XBPS solves dependencies; Slackware needs a tested base with prerequisites already present. | S17.a/E17.a and S17.b/E17.b prove signed offers, guest-only hooks, native read-back and removal by image ID. Retire a bad profile for new installs; preserve receipts and app homes. |
| D18 | **2026-12-12 · proposed, Q11 open · R27.** A Snap needs `snapd` and system-wide ownership rules. Schedule an optional native provider after S23 rather than assuming an Ubuntu container can run it or treating a mounted image as an installed snap. | [S24–S26](work/05-snap.md) and E24–E26 require explicit scope approval, OS authorization, exact ownership and durable data recovery. If any proof fails, block the extension. Existing per-user providers acquire no system permissions. |
| D19 | **2026-12-14 · implemented · R12/R14–R17 · extends D05/D17.** Alpine apk is one more typed guest profile, not a second router or solver. Alpine signs the raw compressed control stream of each `.apk` and every byte of the index after its signature member; the index `C:` checksum covers that control stream and `.PKGINFO` `datahash` binds the data stream. The parser reads these as bounded data, the pinned RSA key verifies both signatures, and the native `apk` resolver runs only inside the musl guest. Android ZIP/`.apk`, foreign ABI, malformed triplets, changed index/pins, missing dependencies and conflicts stop before apply. | S17/E17 must prove signed local and repository paths, native `apk` database read-back, GTK/Qt/noarch launch on a glibc host and removal by image ID. No host musl execution, no host package privilege and no key auto-import. |
| D20 | **2026-12-14 · implemented · R12/R14–R17 · extends D05/D17.** Void XBPS is a glibc guest adapter with a pinned architecture repodata SHA-256, the advertised RSA key matched by its OpenSSH MD5 fingerprint, and a native `.sig2` SHA-256 package signature. A local `.xbps` is staged under its validated native basename in a private one-package `xbps-rindex` repository; the guest resolver produces the exact install set. The plan uses the catalog offer snapshot digest and the guest re-checks its synced repodata before apply, so no host `xbps` or portable extraction is involved. | S17.a/E17.a must prove local `_3` and signed remote `_4`, native installed-database read-back, GTK/Qt/noarch launch on a glibc host, the hook marker only after confirmation, changed revision/signer/repodata, missing library and removal. No interactive key import. |
| D21 | **2026-12-14 · implemented · R12–R17/R26 · extends D05/D17.** Slackware is a pinned glibc pkgtools guest with no dependency solver. The adapter verifies the signed release tree (`CHECKSUMS.md5.asc`), exact package basename tuple and detached package signature; it checks declared `install/slack-required` names, the ELF interpreter and base-file collisions before apply, keeps `install/doinst.sh` inert until confirmation, then installs the single reviewed package with guest `installpkg` and reads the native package log back. Portable `.tgz`/`.txz` remain a separate route. | S17.b/E17.b must prove `.tgz` and `.txz` packages, a hook marker absent in preview/cancel/host and present only in the installed guest, native log/entry read-back, GTK/Qt launch, missing prerequisite/base collision, changed build/signature/release and removal. No solver, implicit dependency install or portable fallback. |
| D22 | **2026-12-14 · implemented; publisher deferred to the final card after S36 · R17/R18 · extends D05.** Owner decision 2026-12-15: the project owner will be the publisher (Option 1) when S18 resumes. The client implementation is retained but unconfigured by default; S19–S36 use manually configured sources. R18 is excluded from the current and Phase 2 release scopes until S18 passes. The Popular directory is a release-configured HTTPS endpoint with an Ed25519 envelope in the `aio-pac/directory/v1` namespace. Trust roots ship in the release; a next root may overlap explicitly and a revoked root is refused. The verifier reuses the signed-envelope parser, rejects duplicate JSON keys, validates each typed source definition exactly as a manual add, binds `presetDigest` to the canonical entry, keeps the highest accepted sequence and last-good envelope, and treats a 304 as a check only. One-click add sends only preset id, entry digest and sequence; it re-reads the cached envelope, expiry, compatibility and duplicate state, auto-confirms the validated source add and schedules one catalog sync. Local edits set `locally_edited` and an explicit preset update cannot replace them. | S18/E18 must prove duplicate ids, wrong purpose key, expiry, rollback, equal sequence with changed bytes, revoked/next root, 304, HTTP failure, duplicate endpoint, one-click add, Edit first, Update available, local-edit precedence and M1–M3 desktop behavior. A local signed fixture is not production acceptance: a real owner-supplied endpoint, key and publish/fetch/edit cycle must remain the blocking gate. |

### Phase 2 proposals

| ID | Decision and rationale | Cost / validation trigger |
|---|---|---|
| D23 | **2026-12-15 · proposed · R28–R34.** Append a Phase 2 track after verified S23. Preserve the original release checkpoints and optional Snap scope decision. Choose one documented post-S23 track so the open Snap decision need not become a prerequisite to per-user Phase 2. | [Entry and ordering](README.md#phase-2). An already active blocked card remains blocked unless the owner records a plan change. S18/Q8 and existing evidence stand. |
| D24 | **2026-12-15 · proposed · R28–R30 · extends D03/D04/D08.** Key updates by exact installed copy and authenticated provider stream; catalog grouping and network ranking remain install-only. Use one journaled replacement, a stable key/home, verified pointer change and narrow per-copy automatic consent. | [Provider and recovery contract](16-updates.md). Prove side-by-side isolation, provider-specific ordering, slot collisions, stop boundaries, no-effect cancellation and manual default. Strict pinning makes some local/unknown and rolling cases explicitly unupdatable. |
| D25 | **2026-12-15 · proposed · R31 · Q13 open.** Match lifecycle and vulnerability information from separately authenticated, normalized data to exact native identity/build. Distinguish unknown/stale coverage and attach material findings to review. | [Advisory contract](17-advisories.md). Needs real public authority/coverage, expiry/withdrawal proof and scope-specific matching. Automatic work requires fresh complete evidence for the intended build. |
| D26 | **2026-12-15 · proposed · R32/R33 · extends D02/D03.** Add local headless CLI over the existing domain, single writer and per-user journal. Read access can coexist with the GUI; a second writer reports busy. Keep browser preview as before. | [CLI contract](18-cli.md). Test real processes, output/exit compatibility, unconfirmed-review handoff and actual provider effects without WebView or a network listener. |
| D27 | **2026-12-15 · proposed · R34 · extends D07/D10.** Add an opt-in desktop file handler that converges with native picker/drop before classification. A short-lived native process may hand open descriptors to the primary, preserving portal access and the single writer. | [Activation/registration](19-open-with.md). Prove chooser behavior and default preservation on real desktops; test cold/warm races, rejected descriptors, bounded handoff and zero package effects. |
| D28 | **2026-12-15 · implemented · R20 · extends D08/D22.** Cross-source grouping uses a small reviewed identity registry (version 1) keyed by the pinned source endpoint identity, profile, native id, architecture and native channel. Reviewed Debian/Ubuntu stable pairs map to a canonical id, edition, release line and a separate group channel; unproven names, custom sources, beta channels and foreign architectures stay single-source. Grouped offers use `H("group-v1", canonicalId, edition, arch, groupChannel)`; everything else keeps `H("single-v1", sourceKey, profile, provider, nativeId, arch, channel)`. The catalog groups in SQL before pagination, stores forward group columns on offers, rebuilds bounded batches when the registry version changes, and exposes exact per-source rows and actions only when expanded. Installed associations come from `installations` and survive source disable/retire. | S19/E19 must prove a reviewed pair groups while a same-name custom source, beta channel and foreign architecture stay separate; expansion preserves query, row, scroll and focus; each exact offer pins its own source; disabling or retiring a source never switches an old selection to another provider or deletes an installed copy. No name-only merge. |
| D29 | **2026-12-15 · implemented · R05/R19/R20/R24 · extends D08/D28.** Catalog search is local, deterministic Rust in `services/search.rs`: names and queries undergo Unicode NFKC, Unicode lowercase, whitespace collapse and word splitting while retaining literal forms such as `C++`, `a.b` and non-Latin text. Queries are bounded to 128 Unicode scalars and 8 non-empty tokens; verified aliases are bounded to 8 per group. Exact whole-name/id, exact alias, token word/prefix/substring, one-edit typo and bounded subsequence scores follow the ranking table with field penalties; grouping and sorting happen before pagination and details are fetched only for the current page. A compact immutable normalized index is cached per `catalog_state.revision` and normalization version, rebuilt in 500-offer chunks and swapped once; no search daemon, network request, persistent projection or migration is introduced. `unicode-normalization 0.1.26` supplies NFKC only. `SearchBox` debounces 150 ms after composition, cancels superseded responses, uses replacement history while typing, supports `Ctrl+F`/Escape, keeps query/source on Back and shows loading, empty, no-match, disabled-source and fallback-icon states. | S20/E20 must prove the ranking vectors, Unicode/punctuation/caps, 100k-offer/50k-group seeded fixture, bounded page/details, stale-response cancellation, IME composition, keyboard/history, offline zero-request search, revision restart and measured backend/UI/PSS budgets. Repository icon ingestion/`GET /icons` remains open from S09; rows currently use the local fallback glyph. |
| D30 | **2026-12-15 · implemented · R20/R21 · extends D08.** S21 default selection runs only on an automatic Install action, never on render/search/keys. Eligibility re-checks current enabled/revoked/generation state, the reviewed registry identity and auto flag, pinned key fingerprint, provider/profile/target/revision viability, artifact pin and trusted HTTPS delivery origin; AUR/system-scope, installed conflicts and unreviewed/custom identities are excluded with reason codes. Probes are bounded to 6 origins, 3 concurrent, 64 KiB per origin, 1.2 s per probe and 2.5 s total; they range-read an approved artifact over HTTPS, reject redirects/captive HTML and measure first-byte latency plus throughput with a monotonic clock. Samples are in-memory only (up to 3, median, 30 s cache keyed by origin/network epoch/catalog revision); production takes a fresh action epoch because the runtime has no reliable connection-change detector. Scoring uses `sum(t_ms + ceil(1000*bytes/v))`, equal-data comparison when sizes are unknown and every candidate has one measured origin, zero cost for complete cache, tie window `max(50ms,5%)`, then fewer known bytes and stable identity; offline permits only complete cache and metered measurement-disabled requires fresh cache or manual choice. Evidence (chosen exact identity, measurement time, candidate count/reasons, estimates, cache flag, explanation) is frozen in the plan JSON and digest without URLs or response bodies; apply rechecks the selected source revision/offer/pin and fails instead of switching provider. | S21/E21 must reproduce every vector, live reversed F07 origins, disabled/revoked/unsigned alternatives, shared origin, cached base, ignored Range, missing size, captive/outage, metered, ties, 7-origin/deadline bounds, expired review fresh evidence and manual slower pinned install/remove. Registry version 2 adds the fixed test-only portable fixture pair; no schema migration. |
| D31 | **2026-12-15 · implemented · R15/R16/R24 · extends D12/D30.** S22 keeps version `0.1.0` aligned in `Cargo.toml`, `Cargo.lock` and `tauri.conf.json`. Native packages install a stable command symlink `/usr/bin/aio-pac-manager` to `/usr/lib/aio-pac-manager/aio-pac-manager` with immutable runtime files beside it (`public/build`, `public/favicon.ico`, `resources/views`). Before Laravel boot the desktop binary resolves that resource base canonically from its own executable, ignores `.env`, filters `TAURI_*` development overrides, and forces `APP_ENV=production`, `APP_DEBUG=false`, the explicit `APP_BASE_PATH`, persisted per-user `APP_KEY` (0600), stderr logging, cookie sessions and bounded memory/sync defaults; mutable log/session paths are configured under the per-user XDG data root (0700). The full candidate build enables the `flatpak` feature; bzip2 and xz are linked statically to avoid host soname mismatch while libflatpak/GTK3/libsoup3/WebKitGTK 4.1 remain declared distribution libraries. Packaging produces a Debian reference `.deb`, Fedora 43 `.rpm`, and Arch zstd package from one deterministic root tarball, with CycloneDX SBOM, build provenance, detached OpenPGP signatures from a candidate rehearsal key (public key `packaging/candidate-release-public.asc`, fingerprint `47EE9E07C183E1BFFAF57979FBE09D7D6B14F7E1`) and SHA-256 checksums; final production channel/key custody remains the S23 release-owner handoff. Repositories lists optional Podman guest profiles with pinned version ranges and base download costs. The library refuses databases with more migrations than the nine compiled names, cleans incomplete backup directories, and `services/recovery.rs` verifies and restores the latest/named backup with writers locked, retains the displaced database, reconciles manifests/exports by marking `needs_repair` without deleting unmatched copies, and reports untracked copies and unresolved operations. | S22/E22 must prove packaged layout from an arbitrary cwd/offline, clean VM first migration and lifecycle, uninstall/reinstall retention and reconciliation, Fedora/Arch package installation, signed/checksum metadata, Podman version/disk visibility, starter/prior-fixture migration, failed-migration rollback, newer-schema refusal, corrupted/partial backups, tampered backup rejection and restore reconciliation. No schema migration or production signing key is added. |
| D32 | **2026-12-15 · blocked · S23/E23 · R24 · extends D14/D15/D31.** The per-user release decision for candidate `fc42d3f` is **NO-GO / blocked**. Candidate-level checks in the audit passed (M1/M2/M3 packaged lifecycle/offline/menu/retention, M2 network reversal, Fedora/Arch package installs, 8 restore/migration tests, CI `49437227178`), but S23 cannot certify release: the full R01–R26/E23 and X01–X08 matrix was not rerun on the frozen candidate (many provider/desktop cells remain pre-candidate evidence or open, including E07.a native picker/drop, M4 and foreign-family journeys); X05 fresh-session 20 cold/20 warm/5-minute idle/50-cycle soak is missing; X07 remains owner-waived; a second operator has not walked the runbook; and no production release channel, authorized signing key/custody, support owner or pilot results exist (candidate uses rehearsal signer `47EE9E07…`). R18/Popular stays deferred to after S36 and excluded. | Do not publish/release or start Phase 2/S24–S26. Provision maintained M1–M4/foreign-family images and fixtures, complete candidate reruns and X05 series/soak, have the second operator walk the handoff, and supply owner channel/key/support/pilot inputs. Any code change produces a new frozen artifact hash and repeats affected checks. |
| D33 | **2026-12-15 · blocked · S23 follow-up · R24 · extends D14/D15/D32.** Blocker-reduction checks on frozen `fc42d3f` passed M2 F07 live selection reversal (`SELECTION_LIVE_PASS`), candidate search journey (`SEARCH_JOURNEY_PASS`, 100k offers/50k groups), cold/warm launch absolute gates (20 cold p95 `0.957 s`, median `0.930 s`; 20 warm p95 `0.938 s`, median `0.910 s`; first-migration `0.853 s`), and independent clean-context X08 audit; they exposed required failures: fresh-session 5-minute idle PSS median `362,007 kB`/p95 `362,157 kB` (353.5/353.7 MiB, CPU `0.0203%`) exceeds 220 MiB and proposed D14 232/248 MiB; loaded-catalog post-500-search PSS delta `70.32 MiB` exceeds 64 MiB; 50 portable-tar cycles leak 50 staging dirs/`13,233,750 B` because catalog offer staging is not removed after completion (PSS grows `9.01%`, sentinel/user docs/orphan rows clean); per-adapter soak and candidate provider/desktop matrix remain incomplete; X07 has no S23 waiver (the S10 waiver was pass-only); production channel/authorized signer/support owner/pilot/host-list inputs remain absent. Independent automated X08 audit fixed documentation/handoff defects; human/second-operator release approval remains open. | Release stays **NO-GO**. Remediate staging cleanup and X05 memory/search budgets in a new candidate (new hash, affected regressions plus S22 packaging/VM reruns), provision and rerun full matrix, complete per-adapter soak, obtain owner host list/channel/key/support/pilot/D14-D15/X07 decisions. No Phase 2/S24 start; R18 deferred. |

| D34 | **2026-12-15 · implemented · S23 · R13/R19/R24/R26 · extends D29/D31/D33.** Catalog downloads and publication scratch use the operation's staging key. The journal owns their lifetime: terminal outcomes release the stage; restart can retire positively identified terminal stages, including older keys recorded by catalog plans; uncertain work and shared intake previews keep their inputs. The catalog stops creating a second named copy of the artifact. The main Linux WebKit view uses non-accelerated compositing and the document-viewer cache model through the public API before navigation, after profiling showed the compositor dominated GNOME VM idle PSS. Search slices words from the normalized arena, matches subsequences without per-word allocation, and partitions by the existing rank before sorting the visible page. Busy updates and offscreen rendering avoid extra result-list work. Intake shows provider review whenever the inspected item has a supported installer. | No schema, receipt or ranking change. Keep the existing X05 gates. Recheck native startup, rendering/input, exact selection and recovery, and the signed corrective candidate's matrix. Unattributed old scratch is left in place. [S23-03](evidence.md#s23-03--corrective-candidate-and-native-reruns). |

| D35 | **2026-12-15 · implemented, candidate checks pending · S23 · R24 · extends D34.** A quiet rerun still exceeded the loaded-search limit. One observer instead of repeated WebDriver evaluation reduced measured churn and still failed. Using WebKitGTK's normal memory-pressure reclamation in a scoped probe brought the original workload to +29.48 MiB at 196 ms typed-search p95. The Linux Wry context now sets 150/201 MiB reclaim thresholds on the WebKit process's resident footprint, with a ten-second check and no memory-triggered termination. The setting is construct-only, so a narrow local patch to the already-linked Wry 0.58.2 sets it before creating the context. | A separately frozen artifact must pass the original search workload, idle CPU/PSS, launch and soak. Keep process-tree PSS as the release metric; do not treat the probe as a candidate pass or raise the limit. Drop the Wry patch when upstream exposes a context builder hook. |

**Decision change format:** `YYYY-MM-DD · Dnn replaces Dxx · status · observation / alternative considered / chosen trade-off / affected R, S, E IDs / migration or rollback / evidence link`. Do not silently convert a recommendation into a fact.

## Version-matched references

Run `node .agents/skills/writing-laravel-rust-apps/scripts/docs-path.mjs`. At planning time this resolved to the `laravel-rust-0.3.0/docs` directory. Read `documentation.md`, then only the relevant chapters: `handlers.md`, `requests.md`, `validation.md`, `csrf.md`, `inertia.md`, `tasks.md`, `processes.md`, `migrations.md`, `database.md`, `testing.md`, `configuration.md`, `deployment.md`. Use the actual sibling migration signature `&mut Transaction<'_>` for this version. The installed docs and source take precedence over examples for other Laravel versions.
| D19 | **2026-12-12 · implemented, E10 environment cells open · S10 · R06, R14–R17.** Flatpak uses an optional `flatpak` Cargo feature with `libflatpak 0.7.0` against system Flatpak **1.18.4**, GLib/GIO **0.21** for the binding while the shell keeps GLib/GIO **0.22**, and the user installation only. Planning resolves a `no_deploy` transaction before review; apply re-resolves and rejects operations outside the reviewed remote and app ref. Remotes are added from reviewed key material, never implicitly. | The default build stays dependency-free and reports the provider unavailable. The signed fixture uses a local `file://` repository; production review still shows the exact URL and key. Native GTK, bad signature, changed commit, branches, external ref and a simulated system copy pass. Real file-manager drops, cached-offline offers, mid-apply stop and X01/X07 remain before E10 can close. |
