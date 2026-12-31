# Verification ledger

[Plan](README.md) · [Current handoff](../../AGENT_CONTEXT.md) · [Gate rules](12-testing.md#card-gate) · [Scenarios](13-scenarios.md)

Use this as an append-only record of work, decisions and actual proof. The root handoff is the short current view. Link a durable sanitized CI run, artifact, review or compact result summary; do not commit large binaries, recordings or raw machine logs. An unavailable link is not proof. Copy the form, replace every placeholder and give the entry a unique heading such as `S05-01`. On a failed gate record the failure now and later append a correction referencing it.

## Initial state

**Historical S00 baseline; no implementation card was verified at that time.** The planning baseline was source inspection at `44f39cf`. No application, provider, native desktop, latency or release results are implied by the design. The first implementation record belongs to [S00](work/01-foundation.md#s00).

## Record template

```text
## Snn-attempt
Date/time UTC · actor · status (active / blocked / verified):
Card link · predecessor evidence · R IDs · affected E/X variants:
Starting revision + local changes · resulting revision/diff + artifact digest:
User-visible outcome observed:
Files/API/schema/dependency changes · decision IDs and confirmed assumptions:
Environment: distribution, CPU, session/compositor, toolkit, provider versions:
Fixture set, build recipe and SHA-256 · before-state and unrelated sentinels:

G0 ready: inputs and prior evidence:
G1 behavior: original observation / failing test name:
G2 implementation: scope, ownership and failure/recovery review; later cards affected by any decision change:
G3 automated: exact command → exit/result/count → sanitized evidence link:
G4 real use: cell IDs, artifacts and independent state observations below:
G5 handoff: review, context update, outstanding defects and next single action:

Metrics before → after, units, sample size, delta vs B0 and applicable limits:
Outstanding checks or non-applicability justification per layer:
Blocker/owner, reproduction, corrective step, or next verified card:
```

### Desktop and provider rows

Copy a row for every required cell, format, toolkit, intake path and negative variant. Record both session type and actual client backend. `pending`, `pass`, `fail` and `blocked` are distinct. Never fill a missing real result with a mock result.

| Case / cell | Host, compositor and client backend | Fixture / profile / input | Expected → observed UI, DB, provider and filesystem | Result / evidence |
|---|---|---|---|---|
| `E__/M_/…` | versions and scale | hash and interaction | include preserved sentinels and restart | status + reference |

### Performance rows

| Build, host and workload | Metric / sample count | Median / p95 or peak | B0 / delta / threshold | Result / evidence |
|---|---|---|---|---|
| revision + fixture | unit and method | measured values | comparison | status + reference |

### Defect row

```text
ID / severity / card / failing case / candidate:
Smallest reproduction using test data:
Expected vs actual, last durable checkpoint and affected ownership:
Owner + next step + stop/rollback decision:
Fix revision, regression test and independent retest evidence:
```

## Records

Append dated entries here. Keep the [root handoff](../../AGENT_CONTEXT.md) pointing at the most recent relevant record, including when blocked.

### Planning baseline

2026-12-12 · working tree based on `44f39cf` · documentation review complete. All 24 requirements correspond to substantive lines in the brief. Verified unique and ordered S00–S23, matching E00–E23, X01–X08, immediate predecessors, acceptance links and gates. Ran both documented one-section extraction commands for every pair. Checked local links and anchors, table structure, fenced examples, JSON parsing and example ID lengths. Compared the stack versions in the handoff against `Cargo.lock`. `git diff --check` passed.

Scope of this result: documentation consistency only. No application or VM result has been recorded. S00 remains the first unstarted implementation card.

### S00-01 · Reproducible baseline

2026-12-12 · actor: builder agent · status: **verified** · card: S00 · R22–R24 · E00, X05 baseline, X08.

**Environment.** PikaOS 4 (Debian sid base), x86-64. KDE Plasma 6.7.4 / KWin 6.7.4, native **Wayland** (M2). GTK 3.24.52, WebKitGTK 4.1 = 2.52.5, JavaScriptCore 4.1 = 2.52.5, Soup 3.6.6. Rust 1.100.1, Node 26.15.0, npm 11.21.3. `podman` present; `qemu`/`virt-install`/`distrobox` absent; Qt 5/6 development tools absent. Only a Plasma X11 session file is installed (not exercised); no GNOME/Nautilus session is installed.

**Baseline behavior observed.** `public/build` was generated, the release desktop binary opened a native window titled **AIO PAC Manager** with a native menu bar, and the styled Laravel welcome page rendered. Verified with screenshots **online** and inside `unshare -rn` with only `lo` up (offline). Desktop startup creates a per-user SQLite DB at `<XDG_DATA_HOME>/com.kp.aiopacmanager/aio-pac-manager.sqlite`; migrations `0001_...users`, `...cache`, `...jobs` ran; `PRAGMA journal_mode` = `wal`. Running from the repo root (host `.env` supplies `APP_KEY`) did not create `.app_key`; packaged first-run key creation is deferred to the S22 clean-install check.

**Observation, not a defect (confirmed).** Server request logs show `GET 200 /` followed by `GET 499` for each static asset. A direct `curl` against the web server received the stylesheet with `200` and `22895` bytes while the same request line logged `499`, and both online/offline screenshots show CSS and JS applied. Conclusion: the 499 line is a static-body logging artifact, not a delivery failure. Re-check when S01 changes the shell; do not "fix" a working asset path from the log alone.

**Checks (local, `44f39cf` + planning docs).**

| Check | Result |
|---|---|
| `cargo fmt --check` | pass |
| `cargo clippy --locked --all-targets -- -D warnings` | pass (1m10s) |
| `cargo test --locked` | pass: `tests/api.rs` 1, `tests/welcome.rs` 1; lib/bin/doc 0 each |
| `npm run types:check` | pass |
| `npm run check` | pass: 16 formatted, 6 linted |
| `npm run build` | pass; manifest 1.19 kB |
| `cargo build --locked --bin desktop` / `--release --bin desktop` | pass; release compile 7m29s |
| CI-equivalent run: `.env` absent, `DB_CONNECTION=sqlite`, `DATABASE_URL=sqlite://target/ci-test.sqlite?mode=rwc` | pass; no persistent test DB left |
| Web endpoints: `/up`, `/api/version`, `/`, `/build/assets/app-*.css` | `200`, `{"laravel":"0.3.0"}`, `200`, `200` 22,895 B |
| CI package list resolves on `ubuntu:24.04` (current `ubuntu-latest`) via `apt-get install -s` in Podman | pass |
| Clean Ubuntu 24.04 Rust job (fmt, clippy, test) in Podman | **pass**; Rust 1.100.1; fmt/clippy silent, tests 2 passed; `CLEAN_RUNNER_PASS` |

**Measured baseline (release unless noted).**

| Metric | Value |
|---|---|
| Cold start: port listening | median 232 ms, p95 319 ms, n=20 (debug: p95 325 ms) |
| Cold start: WebKit web process present | median 477 ms, p95 550 ms, n=20 (debug: p95 624 ms) |
| Warm start: web process present | p95 590 ms, n=20 |
| Idle PSS, process tree | median **354,323 kB**, p95 **354,372 kB**, min 288,470 / max 361,213 over 60 samples (app 124,665; WebKit network 42,226; WebKit web 187,406 at the first 8 s sample) |
| Idle CPU | mean **0.47%** of one core over 295 s after 60 s settle (140 ticks; ≤1% target) |
| Release binary | 62,038,792 bytes (59.2 MiB) |
| Initial JS + CSS | 352.9 KiB raw / **110.2 KiB gzip**, below 300 KiB |
| Database | SQLite, WAL, 3 migrations |

The empty PSS result exceeds the provisional 220 MiB target. Proposed reconciliation **D12** in [the decision record](02-architecture.md#decision-record): gate on measured baseline + growth cap until a WebKit-specific budget is agreed. No optimization is claimed.

**Changed for S00.** CI now uses SQLite (`target/ci-test.sqlite`), installs Linux Tauri prerequisites and does not start PostgreSQL; `DEV_ENV.md` now lists the actual gate commands and an isolated desktop launch; root `README.md` links the plan. No application code or schema changed.

**Outstanding.** (1) GitHub Actions has not executed the corrected workflow: this checkout has no git remote. A clean Ubuntu 24.04 container ran the same Rust commands and passed, and the workflow YAML parses; a hosted run remains an operational check when a remote exists. (2) M1/M3/M4 are not provisioned: no GNOME session and no VM tooling; the host's Plasma X11 entry is untested. S01's full X01 shell matrix remains blocked until those sessions exist; S01 may proceed on M2 with this gap recorded. (3) Idle PSS absolute target needs owner confirmation (D12); S00 records the measured baseline without claiming optimization.

**Native automation prerequisite (for S01).** `tauri-driver` 2.2.0 was installed and driven against the current release binary with the extracted `webkitgtk-webdriver` 2.52.5 binary. A stdlib-Python WebDriver session created successfully: document title `AIO-PAC-Manager`, first `h1` text `Let's get started`, and a 932,549-byte screenshot were captured. This proves the S01 native smoke can run without adding a Node WebDriver stack; the driver paths must be available through `PATH`/environment in CI and on each lab machine.

**S00 gate result: pass** for E00, X05 baseline and X08, with the hosted-CI and M1/M3/M4 gaps recorded above. **Next action:** start S01 on M2; keep the M1/M3/M4 X01 gap visible and do not claim that matrix.

### S01-01 · Offline shell and desktop boundary

2026-12-12 · actor: builder agent · status: **waived for progression** (implementation verified on M2; full matrix/Orca open) · card: S01 · R01–R05, R24 · E01, X01 (M2 only), X02, X05, X07 (partial), X08.

**Outcome.** The desktop app opens directly into a lightweight Applications shell with a Discover rail, an honest empty library, and no dead actions. Browser preview shows a clear Preview mode banner; the native app does not. The old Welcome page, artwork and remote font links were removed.

**Changed.** `src/http/handlers/catalog.rs`; `src/http/middleware/{desktop,handle_inertia_requests,security_headers}.rs`; `src/routes/web.rs`; `src/app.rs`; `src/http/{handlers,middleware}/mod.rs`; `resources/js/{types/manager.ts,layouts/ManagerLayout.tsx,pages/Catalog/Index.tsx,app.tsx}` (layout via page assignment); `resources/views/app.html`; `resources/css/app.css`; `capabilities/default.json` (`main` only); `tests/{catalog,desktop_access,security_headers}.rs`; `tests/e2e/desktop_smoke.py`; `package.json` (`test:desktop`). Removed `welcome` handler, page, artwork and test.

**Checks.**
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`: pass.
- `cargo test --locked`: 7 app tests pass (api 1, catalog 2, desktop_access 2, security_headers 2).
- `npm run types:check`, `npm run check`, `npm run build`: pass.
- Native WebDriver smoke (`npm run test:desktop`): heading **Applications**, desktop banner absent, screenshot [desktop-shell.png] captured; `DESKTOP_SMOKE_PASS`.
- Strict CSP: same smoke with `APP_DEBUG=false` passes; release CSP is emitted only outside debug (policy unit test + debug HTTP header absence).
- Offline: same smoke inside `unshare -rn` with only `lo` up passes.
- Preview: in-app Chromium opened `http://127.0.0.1:8899/`, saw the Preview mode banner and Applications heading, no console errors; server props reported `"mode":"preview"`; screenshot captured.
- Minimum window: WebDriver set rect to **800×560**; layout remains readable with reachable content; screenshot [desktop-shell-min.png].
- Accessibility: anchor computed role `link`, label `Discover`; h1 role `heading`, label `Applications`; programmatic focus shows the visible focus ring. Orca is not installed.
- Performance delta vs S00: cold WebKit-process p95 **596 ms** (B0 550 ms, +8%, within 20%); warm p95 589 ms (B0 590); assets **106.4 KiB gzip** (B0 110.2); release binary 62,064,024 B (+25,232 B); settled idle PSS **224,695 kB ≈ 219.4 MiB** with app 113,629 + network 28,950 + web 98,569 at the 5 s sample, CPU **0.02%** over 55 s.

**Budget note.** The S01 shell now meets the provisional ≤220 MiB empty PSS target, so [D12](02-architecture.md#decision-record) needs no budget change; the S00 346 MiB reading was the starter Welcome page. Keep the 220 MiB target.

**Gate gaps (why not `verified`).** M1/M3/M4 native sessions do not exist on this host (no GNOME, no VM tooling) and Orca is missing, so X01/X07 cannot be claimed. No desktop-only route exists yet, so E01's direct-request rejection is deferred to the first protected route in S02; the mode/boundary unit tests pass. Headless CI (`xvfb-run`) cannot be exercised locally because Xvfb is absent. Hosted CI still has no remote.

**Owner waiver (2026-12-12).** The owner chose to continue S02 with the M2-only evidence above. M1/M3/M4 and Orca remain open certification gaps in this ledger and the root handoff; S01 is not fully verified. **Next action:** S02.

### S02-01 · Library identity, private paths and installed registry

2026-12-12 · actor: builder agent · status: **verified on M2 under the S01 lab waiver** · card: S02 · R15, R24 · E02, X02, X03 (pre-boot effects), X05, X06 (backup side), X07 (shared shell), X08.

**Outcome.** The desktop now resolves one per-user XDG root, takes a nonblocking exclusive UI lock, verifies a pre-migration SQLite backup, and owns deterministic `apps/<installationKey>/` receipts. The Installed screen lists managed copies with a bounded, ordered paginator and hides itself in browser preview.

**Changed.** `Cargo.toml`/`Cargo.lock` direct `getrandom`, `rusqlite`, `rustix`, `sha2` (all already resolved) + `tempfile` dev-only; `src/services/{mod,library}.rs`; `src/lib.rs`; `database/migrations/2026_12_12_000000_create_installations_table.rs`; `src/models/{installation,mod}.rs`; `src/http/handlers/{installations,mod}.rs`; `src/routes/web.rs`; `src/bin/desktop.rs`; `resources/js/types/installation.ts`; `resources/js/pages/Installed/Index.tsx`; `resources/js/layouts/ManagerLayout.tsx`; `tests/{library,installed}.rs`; `tests/e2e/desktop_smoke.py`.

**Checks.**
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`: pass.
- `cargo test --locked`: **21 app tests** pass (api 1, catalog 2, desktop_access 2, installed 4, library 10, security_headers 2).
- `npm run types:check`, `npm run check`, `npm run build`: pass.
- Native smoke: Applications → Installed heading, empty state, screenshots `desktop-shell.png`/`desktop-installed.png`; `DESKTOP_SMOKE_PASS`.
- Preview boundary: `GET /installed` is `404` without the desktop handle and `200` with an injected fake.
- Real lock: a second desktop process exits `1` with **"another AIO PAC Manager window is already open"** before opening a window.
- Real backup: relaunch created `backups/schema-4-<stamp>/database.sqlite` with `summary.json` (`integrity: ok`, 135,168 bytes, SHA-256); old verified backups rotate to the two newest.
- Receipt: round-trip + no-replace, portable/Flatpak/guest locator shapes, malformed/unknown/traversal/uppercase rejection.
- Ownership slot: a partial unique index prevents a second live row for the same slot while a removed tombstone does not block a later copy.
- Budget delta: assets **107.8 KiB gzip** (S01 106.4); release binary 62,349,904 B (+285,880); cold web-process p95 **546 ms** (S01 596; within 20%); warm p95 582 ms.
- Idle, full series (60 samples over 295 s): PSS median **226,528 kB = 221.2 MiB**, p95 226,528 kB, min 226,464 / max 226,528; CPU **0.02%** of one core. The shorter 12-sample warm-up run showed a transient p95 of 240,979 kB; the settled series is stable.

**Budget observation.** The settled **221.2 MiB** is **1.2 MiB (0.5%) above** the provisional 220 MiB empty target. It is stable, not warm-up noise. Proposed [D13](02-architecture.md#decision-record): keep 220 MiB as the aim, use a 224 MiB interim ceiling, keep the `B0 + 40 MiB` growth cap, and re-measure at S05 and S23. No silent budget increase and no app regression is hidden.

**Known gaps.** M1/M3/M4 and Orca remain waived-open; true restore rehearsal and upgrade from a pre-S02 DB belong to X06/S22; no hosted CI (no remote). The S02 idle result is the budget observation above.

**Next action:** S03 durable operations protocol.

### S03-01 · Durable operations journal and executor

2026-12-12 · actor: builder agent · status: **verified on M2 with an open budget deviation** · card: S03 · R15, R16, R22 · E03, X03, X05, X07 (shared shell), X08.

**Outcome.** A durable `operations`/`operation_events` journal drives submit → plan → review → confirm → apply → verify → publish, with explicit choice, cancel, failure, repair and restart paths. A deterministic test provider proves the protocol without a package backend. The desktop starts recovery before serving changes, wakes the executor after commits, and exits cleanly. Activity/Index and Activity/Show expose state, review, choices, required acknowledgements, cancel/check-again and history.

**Changed.** `database/migrations/2026_12_12_010000_create_operations_tables.rs`; `src/models/{operation,mod}.rs`; `src/services/{operations,mod}.rs`; `src/testing.rs` (`TestProvider`); `src/http/handlers/{operations,operation_choice...}`; `src/routes/web.rs`; `src/http/middleware/handle_inertia_requests.rs` (readiness/counts, camelCase); `src/listeners/mod.rs` (`AppExiting`); `src/app.rs` (state registration); `src/bin/desktop.rs` (`on_ready` recovery/spawn); `resources/js/{types/operation.ts,layouts/ManagerLayout.tsx,pages/Activity/*}`; `tests/{operations,recovery}.rs`; `tests/e2e/desktop_smoke.py`.

**Checks.**
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`: pass.
- `cargo test --locked`: **35 app tests** pass (operations 12, recovery 2, plus prior 21).
- `npm run types:check`, `npm run check`, `npm run build`: pass.
- Native smoke: Applications → Installed → Activity headings and empty states; `DESKTOP_SMOKE_PASS`.
- Service coverage: idempotent submit/conflict; review→confirmed→verified success; cancel before effect leaves no marker; choice carried into the plan; known failure; ambiguous apply→`needs_repair`→reconcile success; stale confirmation; required acknowledgements; **two concurrent workers apply exactly once**; manager counts projected.
- Real restart: inserted an `applying` row into a real file DB, relaunched the release app, observed `needs_repair`, event `recovered_uncertain`, Activity badge **1**, and the row visible in the Activity page (screenshot `recovery-activity.png`). Planning and confirmed-without-intent rows return to `queued_plan` with approval cleared in the service tests.
- Graceful exit: SIGTERM → process gone in **54 ms** with the executor loop and `AppExiting` listener.
- Budget delta: assets **111.0 KiB gzip** (S02 107.8); release binary 65,532,920 B (+3,183,016); cold web-process p95 **486 ms** (S02 546; within budget); warm p95 488 ms.
- Idle full series (60 samples, 295 s): PSS median **232,716 kB = 227.3 MiB**, p95 **247,221 kB = 241.4 MiB**, min 136,914 (WebKit suspension) / max 253,837; CPU **0.07%** of one core.

**Budget observation.** Median active idle is **227.3 MiB**, 7.3 MiB over the 220 MiB aim and 3.3 MiB over D13's 224 interim; the high period reaches ~241 MiB, while WebKit suspension drops the tree to ~134 MiB. Proposed [D14](02-architecture.md#decision-record): 232 MiB median / 248 MiB p95 interim ceiling for the active multi-page shell, recheck at S05/S23, keep the growth cap. Do not silently treat the 220 aim as met.

**Known gaps.** A real upgrade from a pre-S03 DB is deferred to S22; the production executor uses `UnavailableProvider` and no submit route exists until S05, so no production operation can be created yet; M1/M3/M4 + Orca remain waived-open; hosted CI has no remote.

**Next action:** S04 native drop and picker intake.

### S04-01 · Native drop and picker intake

2026-12-12 · actor: builder agent + owner drag · status: **verified on M2 for native Drop; real picker dialog cell open** · card: S04 · R01–R04, R14 · E04, X01 (M2), X02, X03 (partial), X05, X07 (shared/preview), X08.

**Outcome.** Dropping a package on the desktop window or choosing one from the native picker runs one trusted intake action: the file is copied to private staging with a size limit, SHA-256 hashed, and classified from content. A batch preview lists recognized/unsupported items and states that no installation has started. No provider is invoked.

**Changed.** `src/services/intake.rs` (staging, classifier, bounded registry); `src/http/handlers/{intake,file_selections}.rs`; `src/routes/web.rs`; `src/app.rs` (registry); `src/bin/desktop.rs` (window DragDrop Enter/Leave/Drop, overlay signals, shared action, navigation); `resources/js/{types/intake.ts,pages/Intake/*,pages/Catalog/Index.tsx,layouts/ManagerLayout.tsx}`; `tests/intake.rs`; `tests/e2e/desktop_smoke.py`.

**Checks.**
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`: pass.
- `cargo test --locked`: **41 app tests** (intake 6, plus prior 35).
- `npm run types:check`, `npm run check`, `npm run build`: pass.
- Native smoke: Catalog exposes **Add a package** and the Open package action; prior pages still pass.
- **Real native Drop (M2/KDE Dolphin):** dragging `/tmp/aio-s04/Clock.AppImage` onto the window produced `GET /intake/fd09…` 200 and a 128-byte staged copy; under a WebDriver-attached session the page contained **Inspect files**, **Recognized**, `appimage · 128 B`, a SHA-256, and **“No operation has been started.”** Screenshot `target/e2e/native-drop-preview.png`.
- Picker: injected `TauriFake` selection reaches the same preview; cancel redirects with a status; preview mode returns `404` for both intake routes.
- Classifier tests cover AppImage, DEB, RPM, tar and unknown; batch >8 is rejected; the registry evicts old batches and removes their staging.
- Budget delta: assets **113.1 KiB gzip** (S03 111.0); release binary 66,516,064 B (+983,144); startup/idle series recorded below.

**Budget.** Cold WebKit-process p95 **484 ms** (S03 486), warm p95 491 ms; 12-sample idle PSS **234,161 kB = 228.7 MiB**, CPU **0.02%** over 55 s. This stays under the D14 interim median ceiling (232 MiB); the full-series caveat remains.

**Known gaps.** The real native picker dialog was not separately exercised (the handler after selection is covered by the injected fake); M1/M3/M4 + Orca remain waived-open; staging cleanup after a crash is deferred; no hosted CI. No provider exists yet by design.

**Next action:** S05 AppImage lifecycle (install, launch, remove).

**Checkpoint.** The S00–S04 implementation, tests and planning docs are committed together and tagged **`s00-s04`** (no git remote exists).

### S05-01 · AppImage install, launch and safe removal

2026-12-12 · actor: builder agent + owner desktop session · status: **verified on M2 for the real AppImage lifecycle; several cross-cutting cells remain partial** · card: S05 · R07, R14–R16 · E05, X01 (M2), X02, X03 (partial), X05, X07 (not signed), X08.

**Outcome.** A dropped/picked AppImage reaches the preview, shows a review with staged SHA-256 and native-execution warning, then installs one manager-owned copy under `apps/<key>/payload/app.AppImage` with an inventory, receipt and desktop entry. The receipt and digest are written before publication and the SQL row reaches `installed` only after an exact read-back. **Open** runs the copy directly (manager closed or open), **Show in folder** reveals `apps/<key>/`, and **Remove** reviews, withdraws the launcher and deletes only the owned copy while keeping the original and user data. The exported launcher starts the app with the manager closed.

**Changed.** `src/services/packages/{mod,appimage}.rs` (read-only ELF/AppImage validation, ISO metadata/icon fallback, FUSE/noexec checks); `src/services/installations.rs` (plan/apply I1–I6, receipt/inventory/desktop entry, observe/complete, removal); `src/services/launch.rs` (verify+spawn, filtered environment, reveal, `--launch` fast path); `src/services/{library,operations,intake}.rs`; `src/http/handlers/{installations,operations,intake_installations,installation_launches,installation_reveals,removal_plans}.rs`; `src/routes/web.rs`; `src/bin/desktop.rs`; `src/http/middleware/handle_inertia_requests.rs`; frontend preview/installed/activity pages and types; `tests/{appimage,installations,installations_http}.rs`; `tests/common/`, `tests/fixtures/launch-probe(.S)`; `examples/s05_lab_install.rs`; `tests/e2e/appimage_lifecycle.py`. No new crate dependency.

**G0 inputs.** Predecessor `s00-s04` (1254b89) verified. Fixtures: generated Type 2 probe image (ELF + bounded SquashFS superblock), Type 1 probe image (ELF + ISO 9660 with desktop metadata/icon), ordinary ELF, invalid layout, wrong CPU. Lab image: GTK3 `Clock Probe` built into an AppImage with appimagetool continuous and static `type2-runtime` (FUSE3), SHA-256 `2662f30a4ff3b896751bdb4824b532f7ce07e2e22baed2eb63d3a1eb2f0bbc54`; the probe fixture is `9e3c44a16a7f94e616b90d01e47866b25b0841df8589bbe20b9ec1bbf00f3f70`.

**G1 behavior / G2 implementation.** `UnavailableProvider` is replaced by `AppImageProvider` in the desktop executor. Planning inspects staged bytes without executing them, re-hashes at I2, copies into a private stage, writes inventory/receipt/launcher, publishes with no-replace rename, exports the desktop entry, and completes to `installed` only after read-back. Removal plans against the SQL revision, takes the exclusive per-app lock without waiting, checks receipt/inventory/export digests, records `removing`, moves the entry to `retired/<operationKey>`, proves absence, cleans and records `removed`. Launch/reveal and removal reject preview mode and unknown/stale revisions. Per-app locks are shared for launch and exclusive for install/removal.

**G3 automated checks.**
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`: pass.
- `cargo test --locked`: **57 app tests** pass (appimage 6, installations 8 + 1 ignored lab, installations_http 2, plus prior 41).
- `npm run types:check`, `npm run check`, `npm run build`: pass.
- Native smoke still passes: `DESKTOP_SMOKE_PASS` (Applications → Installed → Activity).
- Covered E05 rows: Type 2 layout and Type 1 ISO metadata/icon; missing metadata/icon fallback; ordinary ELF, invalid internal layout and wrong CPU produce distinct codes; FUSE absence produces `missing_runtime` instead of a substituted run; `noexec` mount detection is table-tested and blocks planning (a real noexec data filesystem was not mounted); original mode stays `0644`, installed copy is `0500` and executable; duplicate re-install fails `already_installed`; changed staged bytes fail `input_changed` before publication; changed installed payload fails `changed_payload`; an extra payload file fails `inventory_changed` for both launch and removal; removal while a shared launch lock is held fails `in_use`; pending published state reconciles to `installed`; desktop entry validates with `desktop-file-validate`; Type 1 and Type 2 install/launch/remove paths pass.
- HTTP tests: preview install/launch/reveal/removal routes return `404` in browser mode; desktop picker → preview → Install → review → confirm → installed → duplicate → removal operation flow passes.

**G4 real use (M2/KDE Wayland).**
- Lab install via the real provider wrote `apps/<key>/` with receipt, inventory, `launch.desktop` and export; original AppImage unchanged.
- **Menu launch without the manager:** ran the exported `Exec` directly with the manager closed; exit 0, `gtk-launch-ran.txt` reported `argv0=/tmp/.mount_app.ApmKkMgf/usr/bin/clock-probe version=1.2.3 backend=gtk3`, proving the AppImage runtime mounted and started the GTK app. Screenshot `target/e2e/appimage-menu-launch.png`.
- **Native UI lifecycle:** `tests/e2e/appimage_lifecycle.py` passed (`APPIMAGE_LIFECYCLE_PASS`): Installed showed the app with Open / Show in folder / Remove; Open launched the real image; Remove showed the review and then **Removed**; the owned app directory and exported entry were absent afterwards. Screenshots `target/e2e/appimage-installed.png`, `appimage-removal-review.png`, `appimage-removed.png`.
- Final clean lab postconditions: one installation row `removed`; exactly two operations (`install` and `remove`, both `succeeded`); `apps/` and `applications/` empty; original AppImage SHA-256 unchanged.

**X05 / budget.** S05 adds no crate dependency; parser work is on the executor thread and digesting is bounded by the staged file size. Binary **66,516,168 → 67,675,984 B (+1,159,816)**; frontend assets **113.1 → 119.8 KiB gzip (+6.7 KiB)**. Same-session 12-sample idle PSS after 60 s: **S04 checkpoint 331.5 MiB median/p95 → S05 286.6 MiB median/p95** (min 286.6, max 286.6, samples `293460–293472 kB`). The absolute value is above D14's proposed 232 MiB and differs from the historical 227.3/228.7 series, so it is session/WebKit-state dependent; the same-day A/B shows **no S05 idle regression**. Recheck with a fresh login session at S23. [D15](02-architecture.md#decision-record) records this.

**Known gaps / not signed.**
- Type 2 desktop metadata/icon is not parsed (no reviewed SquashFS reader); real Type 2 installs use the safe filename/generic-icon fallback. Type 1 metadata/icon is covered. The card permits fallback; do not claim Type 2 metadata.
- Removal while the app is actually running is covered only by the service-level shared-lock `in_use` test; the native **in use** dialog belongs to S06. Abrupt install/removal interruption is covered by pending-publication reconciliation and S03 recovery tests, not a full X03 stop-before/after matrix.
- X01 was exercised through the M2 desktop session and real menu launch, not the full four-cell matrix. X07 accessibility (Orca, keyboard-only destructive flow, scaling) is **not signed**. M1/M3/M4 and Orca remain waived-open from S01.
- The real native picker dialog remains a separate open S04 cell; its post-selection path is covered by `TauriFake`. Hosted CI still has no remote run.

**Next action:** S06 simple removal gesture, conflict and repair UX. Do not start S06 work before this record is reviewed; S05 remains the active card if any gap above is judged blocking for its gate.

### S06-01 · Removal gesture, checks and repair UX

2026-12-12 · actor: builder agent + owner desktop session · status: **verified on M2 for the two-copy removal gesture and Keep app; repair/interruption covered in service tests; X07 accessibility incomplete** · card: S06 · R16 · E06, X01 (M2), X02, X03 (partial), X07 (partial), X08.

**Outcome.** A managed row can be removed by its button or by dragging it to a distinct Remove target (6 px threshold, pointer cancel/blur/release-outside cancels, Escape cancels, focus returns to the row button). Both paths submit the same removal-plan action for the exact installation key. The review names the copy, shows provider/preserved data, keeps **Keep app** focused as the safe action, and Escape activates it without any effect. **Check** submits a real `check` operation: exact copies record a fresh observation, a provably missing export is recreated from the intact private launcher, drift/absence/provider-unavailable are recorded as `needs_repair` without touching files, and a proved absent copy offers a separate metadata-only **Remove missing entry** review. No destructive cleanup is offered for changed or unknown state. Removal now halts before mutation when the managed tree contains any unknown/extra file.

**Changed.** `src/services/installations.rs` (CheckPlan/`plan_check`/`apply_check`, removal modes, owned-tree verification, metadata-only removal, interrupted-removal complete/restore, missing-export repair); `src/services/operations.rs` (`check` kind, check planning, restore hook, unresolved-slot lookup); `src/http/handlers/{installation_checks,removal_plans,operation_cancellations,installations,operations}.rs`; `src/routes/web.rs`; `resources/js/pages/{Installed/Index,Activity/Show}.tsx`; `resources/js/types/{installation,operation}.ts`; `tests/{installations,installations_http,installed}.rs`; `tests/e2e/appimage_lifecycle.py`.

**G1/G2.** The gap was a button-only removal with no check/repair projection and no protection against extra files. The new check is read-only until confirmation; a missing export is the only projection it recreates, and only when the private launcher still matches the receipt digest. Absence must be proved by observation before `missing_entry` cleanup; stale keys and changed revisions are rejected. Unknown files are preserved and block normal removal rather than being deleted.

**G3 automated.**
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`: pass.
- `cargo test --locked`: **67 app tests** pass (installations 15 + 1 ignored lab, installations_http 4, installed 5, plus prior 43).
- `npm run types:check`, `npm run check`, `npm run build`: pass.
- Service coverage: two same-name owned slots plus an unowned lookalike — only the selected key is removed and the other copy, export, lookalike and user-data sentinel remain; old removal key cannot target a later reinstall; exact check; missing-export check/repair with digest match; mutated export records `changed_export` and refuses `missing_entry`; extra payload file fails `inventory_changed`/`extra_files`; shared-lock check fails `in_use`; foreign provider reports `provider_unavailable`; proved missing copy → `needs_repair`/`missing_entry` → metadata-only removal with user data preserved; interrupted removal restores (`interrupted_removal`) when the entry is intact or completes cleanup when absent.
- HTTP: desktop check route reaches review and redirects a second request to the unresolved operation; preview check route returns `404`; `missing_entry` is rejected for an installed copy; repair rows expose their safe action flags by key.

**G4 real use (M2/KDE Wayland).** Prepared two real AppImage copies with identical display name `ClockProbe-1.2.3` (different content) plus an unowned `apps/ffff…` lookalike. In the native UI: **Check** reviewed `exact` and completed; **Escape** on the removal review cancelled it and left the app installed; the second drag review completed removal of only the dragged key. Afterwards one installed row and its export remained, the removed key's directory/export were absent, the unowned lookalike sentinel was unchanged, post-removal focus landed on **Open library**, and Activity showed the cancelled and succeeded history. Screenshots `target/e2e/appimage-check-review.png`, `appimage-check-complete.png`, `appimage-removal-review.png`, `appimage-removed.png`, `appimage-activity-history.png`. `APPIMAGE_LIFECYCLE_PASS`.

**X05 delta.** Release desktop **67,675,984 → 67,827,336 B (+151,352)**; compressed assets **119.8 → 121.5 KiB (+1.7)**; no new dependency. Idle series not re-run for this UX-only card; S05's D15 A/B remains the current budget record.

**Known gaps / not signed.**
- Native repair of a missing export and native interrupted-removal recovery were exercised only in service tests; the native session covered exact check, gesture, Escape/Keep app and two-copy removal.
- X07: Keep app auto-focus, Escape, pointer cancellation and the button equivalent were exercised. Orca announcements, 200% zoom, high contrast/IME/RTL and the full keyboard matrix are **not signed**. M1/M3/M4 remain waived-open.
- X03 is partial: the two sides of removal interruption are reconstructed in service tests, not by stopping the real process at each boundary.
- Hosted CI still has no remote run.

**Next action:** S07 portable tar lifecycle (bounded inspection/extraction, entry selection, common publish/launcher).

### S07-01 · Portable tar lifecycle

2026-12-12 · actor: builder agent + owner desktop session · status: **verified on M2 for a real gzip tar common journey; all five decoders automated; several cross-cutting cells partial** · card: S07 · R13–R16 · E07, X01 (M2), X02, X03 (partial), X05, X07 (not signed), X08.

**Outcome.** A dropped/picked tar archive is inspected by content through a bounded streaming decoder (plain, gzip, xz, zstd, bzip2), one common wrapper directory is stripped, names are normalized once, unsafe/ambiguous paths fail before extraction, and a bounded inventory plus executable candidates are collected. A unique `AppRun`/desktop-mapped/top-level/binary entry is selected automatically; multiple plausible entries require an explicit revision-scoped choice, and an arbitrary typed path is rejected. Installation extracts only the inspected inventory into a private payload, verifies every byte/mode before publication, writes the receipt/inventory/launcher through the same portable publication path as AppImage, and supports launch (with the entry's working directory), check, drift detection and removal. Nested archives stay as data; no installer runs. Tar-as-pacman, tar-as-AUR and Alpine `.apk` are identified before generic tar and remain unavailable.

**Changed.** `src/services/packages/archive.rs` (new); `packages/mod.rs`; `src/services/installations.rs` (TarPlan, tar planning/extraction, common `publish_portable`, provider dispatch, inventory-relative verification, working-directory launch contract, tar removal); `src/services/operations.rs` (tar plans/choices); `src/services/launch.rs`; `src/services/intake.rs` (tar/pacman/aur/apk families, marker precedence); handlers/routes for tar installs; `Activity/Show`, `Intake/Preview`, types; `tests/{archive,installations,installations_http}.rs`, `tests/common/`, `tests/e2e/appimage_lifecycle.py`, `examples/s05_lab_install.rs`; `Cargo.toml`/lock add `tar`, `flate2`, `xz2`, `zstd`, `bzip2`. The launch fast path now derives the entry and working directory from the receipt locator instead of AppImage constants.

**G1/G2.** Before this card only AppImage had a provider and any tar was a generic recognized preview. Inspection and extraction now share one normalization path; extraction re-verifies the persisted inventory, rejects new/changed/early-ending entries, and publication re-verifies the staged tree before rename. Choice IDs are the candidate relative paths validated against the plan, never caller-supplied paths.

**G3 automated.**
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`: pass.
- `cargo test --locked`: **82 app tests** pass (archive 10, installations 19 + 1 ignored lab, installations_http 5, plus prior 48).
- `npm run types:check`, `npm run check`, `npm run build`, `npm run test:desktop`: pass.
- E07 coverage: all five decoders share one install/launch/remove journey; one common wrapper; unique AppRun, desktop `Exec`, top-level and `bin/` selection; two-candidate choice with stale/arbitrary choice rejection; data-only/script-only/invalid-ELF → `no_entrypoint`; duplicate/collision, symlink/hardlink/fifo, setuid mode, oversized depth/path, traversal/absolute raw and PAX paths normalized or rejected with no escape; GNU long names round-trip; truncated stream; expansion limit; changed bytes between inspection/extraction; changed staged archive between review/apply; source-only archive publishes nothing; pacman/AUR/APK markers take precedence.
- HTTP: picker preview reports `tar` ready; install reaches `awaiting_choice`; choice → review → confirm → installed `tar` row and payload entry.

**G4 real use (M2/KDE Wayland).** The ignored `lab_all_tar_decoders_install_launch_and_remove` test installed, launched and removed the real GTK3 fixture through **plain tar, gzip, xz, zstd and bzip2** (real provider + real native process launch, 40.7 s). Real GTK3 fixture packaged as `ClockProbe-2.0.tar.gz` (wrapper `ClockProbe-2.0`, SHA-256 `0870ccbce312b8b6c9e797ad32aeb5f79ebea36c132a8186605fb08af3d0da37`). Real provider install produced `apps/<key>/payload/` with `clock-probe` `0500`, data files `0600`, `icon.png`, inventory, receipt (`provider=tar`, entry `payload/clock-probe`, workingDir `payload`) and an exported launcher. Menu launch with the manager closed exited 0 and the app reported `argv0=…/apps/<key>/payload/clock-probe version=1.2.3 backend=gtk3`. Native UI then ran Check (exact), drag → removal review, Escape/Keep app (cancelled), drag → Remove, and the Removed result; only the selected copy was removed. Screenshots `target/e2e/tar-menu-launch.png`, `tar-installed.png`, `tar-check-review.png`, `tar-check-complete.png`, `tar-removal-review.png`, `tar-removed.png`, `tar-activity-history.png`. `APPIMAGE_LIFECYCLE_PASS`.

**X05 dependency/measurement.** Added `tar 0.4.46`, `flate2 1.1.11`, `xz2 0.1.7`, `zstd 0.13.6`, `bzip2 0.5.2` for streaming decoders; no archive shell command. Release desktop **67,827,336 → 68,550,128 B (+722,792)**; compressed assets **121.5 → 121.7 KiB (+0.2)**. Idle series not re-run for this provider-only card; S05/D15 remains the current budget record.

**Known gaps / not signed.**
- All five decoders now have a real GTK install/launch/remove provider run; only the native picker/drop UI path for these fixtures remains under S07.a.
- Low-disk extraction was not simulated; expansion/size limits and early truncation are tested.
- X03 is partial (changed/truncated inventory and staged-archive tests, not process-stop at every boundary). X07 accessibility/Orca, 200% zoom, IME/RTL remain **not signed**. M1/M3/M4 and hosted CI remain open.
- The shared provider type is still named `AppImageProvider` although it now dispatches both portable providers; rename in a later cleanup if warranted.
- XBPS/Slackware package metadata routing is **S07.a**, recorded separately below.

**Next action:** S07.a (archive routing).

### Format extension plan

2026-12-12 · working tree based on `1254b89` · **documentation review only** · R13, R25–R27 · [D16–D18](02-architecture.md#decision-record). The missing-document observation in S07-01 is resolved: [S07.a](work/02-library.md#s07a) and [E07.a](13-scenarios.md#e07a) are present. This updates the plan, not the implementation results above.

- [Delivery order](README.md#delivery-order): S07.a reserves package metadata before portable extraction. S17.a and S17.b add Void XBPS and Slackware to the planned per-user release. [S24–S26](work/05-snap.md) cover the separate Snap proposal. Q11 remains with the product owner; system-wide changes are not approved by this record.
- **Checks:** compared the 30 delivery rows with the ordered work-card headings, immediate predecessors, gates and matching E sections; all matched. Checked the 27 requirement rows, local section targets, worked package names and archive cases. The README extraction commands returned the S07.a/E07.a pair. `git diff --check -- docs/plan AGENT_CONTEXT.md` passed. No app, provider or desktop test result is claimed for this documentation change.
- **Handoff:** review [S07-01](#s07-01--portable-tar-lifecycle) against the required checks before advancing. The next planned work is the F09 archive comparison in S07.a. All six new cards remain planned.

### S07.a-01 · Archive routing and portable aliases

2026-12-12 · actor: builder agent · status: **verified for routing, aliases and guards; native picker/drop cell open** · card: S07.a · R13–R16, R25, R26 · E07.a, X01 (not re-run), X02, X03 (partial), X05, X07 (not signed), X08.

**Outcome.** `.tgz` and `.txz` portable bundles use the S07 lifecycle; identical bytes re-presented as `.tar.gz`/`.tar.xz` share the existing ownership slot. Slackware and Void XBPS packages are recognized from complete bounded content signals before wrapper stripping or portable entry selection and are shown as unavailable, never offered the portable extractor. Half plist pairs, orphan hooks, repeated or conflicting markers, Slackware-style names with system trees but missing identity, codec/alias mismatches, truncated/over-limit scans and scan failures are rejected. A stale preview or direct request cannot make the planner reserve a portable slot.

**Changed.** `src/services/packages/archive.rs` (complete bounded marker scan to `MAX_ENTRIES`, regular-file/root checks, Slackware name/description/system-tree validation, XBPS pair and nesting checks, `Incomplete` result); `src/services/intake.rs` (`.tgz`/`.txz` codec agreement, XBPS/Slackware/format-mismatch/ambiguous/unreadable families and messages); `src/services/installations.rs` (`tar_family_refusal` revalidation in plan and apply, so stale/direct package requests fail); `resources/js/pages/Intake/Preview.tsx` family labels; `tests/archive.rs`, `tests/intake.rs`, `tests/installations.rs`, `tests/installations_http.rs`; new `tests/fixtures/f09/`.

**G1/G2.** S07's marker scan stopped at 2,000 entries and returned the first match, and `refine_tar` turned scan errors into `tar`. S07.a turns the scan into a bounded full pass that collects every family signal, checks package roots before wrapper stripping, and treats partial/conflicting/corrupt metadata as non-portable. The planner repeats the family decision on the staged bytes, closing the stale-preview/direct-request path even when a missing provider would otherwise leave the archive looking like a generic tar.

**G3 automated.**
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`: pass.
- `cargo test --locked`: **87 app tests** pass (archive 12, installations 22 + 2 ignored lab, installations_http 6, plus prior 47); both ignored lab tests pass when run explicitly.
- `npm run types:check`, `npm run check`, `npm run build`, `npm run test:desktop`: pass.
- All five decoders have a real GTK install/launch/remove provider run (`lab_all_tar_decoders_install_launch_and_remove`, 40.7 s).
- F09 fixtures (`tests/fixtures/f09/`, SHAs in its README): portable `.tgz`/`.txz` install, launch and remove; identical bytes under `.tar.gz`/`.tar.xz` fail `already_installed` with one slot; Slackware `.txz`, XBPS `.xbps`, mixed markers, half plist pair, late `.PKGINFO` after entry 2,001, wrong codec and truncated stream produce the documented family/availability/reason; picker preview marks portable ready and XBPS/Slackware/ambiguous unavailable; install action on the XBPS item creates no operation.
- Direct planner tests cover XBPS, Slackware, late Arch marker, mixed and wrong-codec inputs under a stale portable name; all fail before a row, app directory or extraction is created.
- Existing Alpine, Arch and AUR intake cases still report unavailable; S07 receipts/inventory/locator format is unchanged.

**X05 delta.** Release desktop **68,550,128 → 68,605,712 B (+55,584)**; compressed assets **124,598 → 124,739 B (+141)**; no new dependency. Idle series not re-run for this routing-only card.

**Known gaps / not signed.**
- E07.a's native picker and file-manager drop cells were **not separately exercised**. The shared picker action and preview projection are covered with `TauriFake`; the S07 real native tar journey used the provider directly, not these F09 files. Do not mark those cells passed.
- X01/X07 remain M2-only/not signed; X03 scan cancellation/process-stop is partial; hosted CI has no remote run.
- No guest installation is implemented; S17.a/S17.b remain later cards.

**Next action:** obtain or explicitly waive the S07.a native picker/drop cell, then start S08 source management.

### S08-01 · Typed portable sources

2026-12-12 · actor: builder agent + owner desktop session · status: **verified for offline drafts, reviewed changes, signed fixture validation and native add/retire; live HTTPS and migration cells open** · card: S08 · R17 · E08, X01 (M2), X02, X03 (source, partial), X04 (not exercised), X06 (fresh migration only), X07 (partial), X08.

**Outcome.** A portable source is a closed typed definition `{kind, profile, label, enabled, base_url, verification, options}`. The base URL is canonicalized to HTTPS, IDNA/default-port/trailing-slash form; index paths and Ed25519 keys are bounded and normalized; the endpoint key excludes label/key/enabled and drives unique duplicate detection; the same endpoint with a different key is a trust conflict. Add/edit/disable/retire create `source_change` operations with a review diff; the executor applies revision-checked changes. Disabled drafts are stored offline as **Not verified**. Enabling fetches the signed index with a bounded timeout and origin check, verifies the Ed25519 envelope before parsing entries, checks schema/count/timestamps/entries, records `validated_sequence`/digest and only then publishes the enabled source. Invalid, expired, wrong-key, wrong-sequence and malformed indexes leave the previous row/config intact. Unmanaged sources reject edits. The repositories page lists sources with endpoint, fingerprint, state, revision and error; edit/enable/disable/retire reviews and installed app preservation are shown.

**Changed.** `database/migrations/2026_12_12_020000_create_sources_table.rs`; `src/models/source.rs`; `src/services/sources.rs` (normalization, canonical endpoint, Ed25519 envelope verification, signed-index fetch, source plans/apply/observe, revision/sequence guards); `src/services/operations.rs` (source_change kind/plan/provider hooks); `src/services/installations.rs` (provider source dispatch); `src/http/handlers/repositories.rs`; routes; `Repositories/Index.tsx`, `Activity/Show.tsx`, layout/types; `tests/repositories.rs`, `tests/e2e/repositories_ui.py`, `tests/e2e/desktop_smoke.py`. Added `base64`, `ed25519-dalek`, `url`.

**G1/G2.** There was no source table, typed definition or signed metadata path. The implementation keeps source changes in the existing review/journal machinery, canonicalizes before hashing or contacting the endpoint, verifies signatures before reading payload entries, and preserves the previous row when validation fails. No host package configuration or installed copy is touched.

**G3 automated.**
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`: pass.
- `cargo test --locked`: **97 app tests** pass (repositories 10, plus prior 87; 2 ignored lab tests remain).
- `npm run types:check`, `npm run check`, `npm run build`, `npm run test:desktop`: pass (desktop smoke now also checks the empty Repositories page).
- E08 coverage: canonical HTTPS endpoint and equivalent spelling produce one endpoint key; duplicate add is rejected, same endpoint/different key is `trust_conflict`; disabled draft saves offline; signed envelope via `client::fake` adds/validates an enabled source and records sequence/entry count; invalid signature and expired envelope create no row; malformed count and duplicate entry IDs fail verification; invalid scheme/kind, oversized public key, traversal index path and label issues fail normalization; edit revision conflict returns `stale`; unmanaged source returns `not_owned`; re-enable validation failure preserves the old label/state; sequence regression returns `sequence`; disable and retire work offline; HTTP POST/PATCH/DELETE start reviewed `source_change` operations; installed rows/receipts are untouched.
- Native M2 UI (`SOURCE_UI_PASS`): added a disabled portable draft through the real Repositories form, reviewed and applied it, saw **Not verified** on the row, opened the source details and retired it; the page returned to **No sources configured**. Screenshots `target/e2e/source-review.png`, `source-updated.png`, `source-repositories.png`, `source-retired.png`.

**X05 delta.** Release desktop **68,605,712 → 69,685,056 B (+1,079,344)**; compressed assets **124,739 → 127,168 B (+2,429)** for the Ed25519/URL/base64 dependencies. Idle series not re-run for this configuration-only card.

**Known gaps / not signed.**
- The signed-index validation used `client::fake`; a real HTTPS fixture origin and redirect/transport limits were not exercised. Native enable against a live fixture is open.
- X06: the new migration ran on fresh test databases and `migrate`; an upgrade from a pre-S08 database with retained data was not rehearsed.
- X03 source: stale revisions and failure preservation are tested; abrupt process-stop at each source boundary is not. X04 and X07 accessibility are not signed; M1/M3/M4 and hosted CI remain open.

**Next action:** review S08-01; resolve the live-HTTPS/native-enable and X06 upgrade cells or record a waiver, then S09 portable catalog.

### S09-01 · Portable catalog publication

2026-12-12 · actor: builder agent · status: **verified for signed catalog sync, generation swap, offline browse and exact AppImage/tar installs; icons/in-app drag/native catalog cell open** · card: S09 · R14, R17, R19 · E09, X01 (not signed), X02, X03 (partial), X04 (not exercised), X06 (fresh migration only), X07 (not signed), X08.

**Outcome.** `catalog_state` and `offers` are published from the signed portable index. A `catalog_sync` operation reads the enabled source revision, fetches/verifies the envelope, inserts the complete offer generation invisibly, then atomically swaps `sources.active_generation`, clears the source error, records validation sequence/digest, bumps `catalog_state.revision` and deletes obsolete generations. Disabled/retired sources disappear immediately and bump the catalog revision. A signed empty index is allowed; lower/equal-different sequences, failed verification, changed artifacts and package-shaped tar artifacts do not replace the last good generation. Exact offers download bounded bytes, verify the signed digest, classify the bytes against the declared provider, and hand a staged file to the existing AppImage/tar install plan with source/offer provenance in the installation row and receipt. Discover lists only current-generation offers and starts `install_plans::store` for an exact offer; Repositories exposes **Refresh catalog…**.

**Changed.** `database/migrations/2026_12_12_030000_create_catalog_tables.rs`; `src/models/offer.rs`; `src/services/catalog.rs` (sync plan/apply/observe, offer projection, exact offer download/classification); `src/services/sources.rs` (validated state/catalog revision; envelope entries exposed); `src/services/operations.rs` (catalog_sync, source/offer provenance); `src/services/installations.rs` (offer source fields, receipt origin, provider dispatch); handlers/routes (`catalog`, `install_plans`, repository refresh); `Catalog/Index.tsx`, `Repositories/Index.tsx`, types. No new dependency.

**G3 automated.**
- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`: pass.
- `cargo test --locked`: **103 app tests** pass (catalog_sync 5, catalog 3, plus prior 95; 2 ignored lab tests).
- `npm run types:check`, `npm run check`, `npm run build`, `npm run test:desktop`: pass.
- E09 coverage: signed generation A publishes one offer; generation B replaces it with exactly one pointer/catalog revision change; offline cached browse still lists A/B without the source; signed empty generation clears offers; lower sequence with different digest fails `stale_sequence` and preserves the current generation; disabling a source hides offers, bumps catalog revision, and blocks refresh with `source_disabled`; exact AppImage install downloads/verifies the artifact, records source/offer provenance, launches and can be removed; tar offer completes the common install/launch/remove journey; changed artifact bytes fail `artifact_changed`; a correctly hashed tar offer containing a Slackware package fails `provider_mismatch` before installation; catalog page renders current offers and the exact install-plan route is desktop-guarded.

**X05 delta.** Release desktop **69,685,056 → 70,172,976 B (+487,920)**; compressed assets **127,168 → 127,848 B (+680)**; no new dependency. No large-generation memory measurement yet.

**Known gaps / not signed.**
- In-app drag-to-install and the native Discover catalog interaction were not exercised; only the button/exact route and service/HTTP paths are covered.
- Icon ingestion/`GET /icons/{hash}` and malformed-icon fallback are not implemented; Discover uses the local text fallback only.
- ETag/Last-Modified conditional fetch, 304 handling, catalog search/pagination and cleanup timing are deferred. Generation B was swapped only in tests, not stopped mid-insert in a real process.
- X03/X04/X06 upgrade/X07 accessibility, M1/M3/M4 and hosted CI remain open.

**Next action:** review S09-01; resolve or waive the icon/in-app-drag/native catalog and X03 large-generation cells, then S10 Flatpak.

### S10-00 · Flatpak evidence gate blocked

2026-12-12 · actor: builder agent · status: **blocked before implementation** · card: S10 · R06, R14–R17 · E10.

**Blocked by required evidence, not by product code.** The S10 card requires a proven system `libflatpak` Rust binding with the pinned GTK/GLib graph and a signed F03 fixture remote with real app/runtime refs before the adapter is written. The current host has the Flatpak runtime and CLI but not the development binding or fixture environment.

Smallest reproducible observations:

```text
$ pkg-config --modversion flatpak
Package flatpak was not found in the pkg-config search path.
$ ls -d /usr/include/flatpak*        # no output
$ command -v flatpak-builder ostree  # no output
$ flatpak --version
Flatpak 1.18.4
$ flatpak remotes --user             # no output (no user remote)
$ flatpak remotes --system
flathub
$ flatpak list --system --runtime --columns=ref   # no runtimes installed
```

`libflatpak.so.0` exists at runtime, but there is no development header/`pkg-config` file or Rust binding cached in the project. `flatpak-builder` and the OSTree CLI are absent, and there is no signed fixture remote, runtime, app ref or bundle. `libflatpak-dev`/`flatpak-builder` would require package installation (no passwordless sudo) and a real signed fixture repository; the system `flathub` remote is not an acceptable test substitute.

Per the card and gate rules, a disabled-only build, CLI wrapper or fake transaction cannot pass. No Flatpak adapter, feature flag, remote change or fixture was added, and no installed/system Flatpak state was modified. S11 must not start while S10 is blocked.

**Recovery required:** provide (or authorize installation of) `libflatpak-dev` and a compatible GLib binding/toolchain, plus a disposable signed F03 user-remote fixture with a small GTK app, shared runtime, second branch, bundle and `.flatpakref`; or explicitly waive the S10 prerequisite and record the missing real evidence. Then start with the binding/version proof and transaction resolution/abort before any adapter code.

**Next action:** obtain the binding and signed F03 evidence, then resume S10.

### S10-01 · Flatpak prerequisites obtained

2026-12-12 · actor: builder agent + owner authorization · status: **binding and signed fixture prerequisites pass; adapter implementation not started** · card: S10 · R06, R14–R17 · E10.

**Environment obtained (no system-wide install needed).** `libflatpak-dev` 1.18.4 and its development dependency set were downloaded as `.deb` packages and extracted under `/tmp/aio-s10/root`; pkg-config was pointed at a rewritten `.pc` overlay, and the runtime `libflatpak.so.0`/`libostree-1.so.1` were linked from the system. The optional `flatpak` Cargo feature adds `libflatpak 0.7.0`; the default build remains dependency-free.

**Binding proof (real calls).** `tests/flatpak_binding.rs` (feature `flatpak`) passed against Flatpak 1.18.4:

- `Installation::new_user` opened the user installation.
- `list_remotes` and `list_installed_refs` returned successfully.
- `default_arch` returned `x86_64`.
- `Transaction::for_installation` constructed successfully.

The binding’s GLib/GIO 0.21 crates coexist with the application’s 0.22 stack; the adapter must keep GLib objects on its worker context.

**Signed F03-style fixture built.** Under `/tmp/aio-s10/fixture`:

- Generated a disposable OpenPGP key (fingerprint `DC7109D4F9279F735774EFF96FF5F3F8718C931D`) in an isolated `GNUPGHOME`.
- Built a minimal `org.example.Platform/x86_64/master` runtime and `org.example.Clock/x86_64/master` application with `flatpak build-init`/`build-finish`/`build-export`, both signed with `flatpak build-sign`; the repository summary is signed with `build-update-repo`.
- Added a signed **user** remote `fixture` pointing at `file:///tmp/aio-s10/fixture/repo` in isolated `XDG_DATA_HOME`/`XDG_CONFIG_HOME`.
- `flatpak --user install fixture org.example.Clock` resolved and installed the app plus its runtime; `flatpak --user run org.example.Clock` exited 0; both were uninstalled and the user ref lists were empty afterwards.
- Exported a `beta` branch, a `clock.flatpak` bundle and a bounded `clock.flatpakref` to cover the remaining input shapes.

The fixture app is a static launch probe, not a GTK/Qt GUI, and the same-name external/system copy, shared-runtime preservation across unrelated apps, bad-signature and stopped-transaction cases are not yet assembled. E10’s real GTK/Qt visual cell remains open.

**Adapter status.** No `packages/flatpak.rs` adapter, Flatpak source kind, transaction planner or launch/remove integration has been written yet. The only code changes so far are the optional feature, binding-proof test and lockfile.

**Next action:** implement S10 step 2 onward against this fixture: capability, ref/commit parser, `.flatpakrepo`/`.flatpakref`/bundle review, user-remote source schema, transaction plan/apply/observe, native export/launch/remove, then E10.

### S10-02 · Flatpak user-ref adapter (service level)

2026-12-12 · actor: builder agent + owner authorization · status: **real binding and user-ref install/launch/remove pass; app integration pending** · card: S10 · R06, R14–R17 · E10.

**Outcome.** The feature-gated `src/services/packages/flatpak.rs` adapter now provides capability, bounded full-ref parsing, `.flatpakref` parsing, user app-ref listing/observation, exact install from an already configured user remote through a `FlatpakTransaction`, exact app uninstall through a transaction, and user-scoped launch via `flatpak --user run <ref>`. It refuses runtime refs as app installs, already-installed refs, missing refs, invalid remotes and control characters. No system scope, global cleanup, runtime removal or user-data deletion is performed.

**Lab evidence.** With the signed `/tmp/aio-s10/fixture` user remote and isolated `XDG_DATA_HOME`/`XDG_CONFIG_HOME`, the ignored `flatpak_lab` test:

1. installed `app/org.example.Clock/x86_64/master`;
2. observed the exact ref/commit/origin `fixture`;
3. launched it through the user-scoped command, exit 0;
4. removed only the app ref and observed it absent.

The fixture runtime `org.example.Platform/x86_64/master` remained installed, and the user remote remained configured. Default build/test remains **103 passed**; feature clippy (`--features flatpak --all-targets`) passes with the extracted development environment. The optional feature is not in the default binary.

**Still open.** The adapter is not wired into the application source schema, reviewed `source_change`/install operations, receipts, launch/reveal/check/remove handlers or UI. `.flatpakrepo` source review, `.flatpakref` new-remote review, bundle install, resolved-operation-set authorization, running-instance checks, same-name external/system lookalikes, bad-signature and stopped-transaction cases, and a real GTK/Qt fixture remain. E10 is not satisfied.

**Next action:** integrate the adapter into the Flatpak source/operation lifecycle and finish E10.

### S10-03 · Flatpak lifecycle integrated into the application

2026-12-12 · actor: builder agent + owner authorization · status: **core lifecycle, source review, bundle/remote/HTTP paths and cancellation pass; E10 and native feature UI remain open** · card: S10 · R06, R14–R17 · E10.

**Implemented.** The optional `flatpak` feature now reaches the application lifecycle, not just the adapter:

- `Intent`/`Plan` carry Flatpak remote, ref and mode; install planning resolves a `no_deploy` transaction before review and records the app ref, commit, resolved refs and download/installed costs.
- Apply re-resolves and rejects operations outside the reviewed remote/app ref, verifies the installed commit, writes a `flatpak`/`flatpak-user` receipt with a user-scope locator, and observes the exact ref/commit.
- Launch verifies the receipt and current commit/origin, then uses the documented user-scoped `flatpak --user run` command. No second desktop entry is created; the native Flatpak export remains the only menu projection.
- Removal verifies the exact current commit/origin, rejects running instances, removes only the app ref through an uninstall transaction, preserves the shared runtime and other refs, and retires only the manager receipt directory.
- Check observes the ref/commit/origin and records exact, absent or drift without changing refs.
- A Flatpak user-remote source kind (`flatpak`/`user-remote`) normalizes a reviewed `.flatpakrepo`, adds only the reviewed remote/key, and rejects an existing remote as managed elsewhere. `.flatpakref` and `.flatpakrepo` parse through `intake`; bundle, known-remote and new-remote paths submit the appropriate operation.
- Catalog reads typed app-only offers and sizes from enabled Flatpak sources and shows them beside portable offers. Intake preview exposes a Flatpak review action; the Activity and Installed pages use the shared launch/reveal/remove/check actions.

**Real lab evidence (feature `flatpak`, isolated XDG roots, signed `/tmp/aio-s10` fixture):**

1. `a_signed_repo_source_adds_an_unmanaged_user_remote_and_lists_typed_offers` — reviewed source operation added the user remote, listed only `app/` offers, and cleaned up.
2. `a_flatpak_user_ref_completes_plan_apply_check_launch_and_exact_removal` — review → apply → exact receipt/commit/origin → launch exit 0 → check → exact app removal; the shared runtime remained.
3. `a_reviewed_local_bundle_installs_and_removes_only_its_user_ref` — bundle inspection/plan, install, exact removal, runtime commit unchanged.
4. `cancelling_a_flatpak_review_leaves_no_ref_or_remote_change` — before/after user ref inventory identical.
5. `the_native_intake_route_reviews_a_flatpak_bundle_before_install` — real `/file-selections` → `/intake/.../flatpak` route, review, confirm and install.
6. `flatpak_key_files_are_bounded_and_typed` — bounded `.flatpakrepo`/`.flatpakref` parsing.

**Checks.** Default gate: `fmt`, clippy `-D warnings`, **104 tests** (plus ignored lab tests), types, frontend check/build, desktop smoke. Feature gate: clippy `--features flatpak --all-targets -D warnings`, parser test and the five ignored lab tests above. A stripped default build reports `provider_unavailable` for a Flatpak source and check.

**Open / not proven.** No feature-enabled native desktop run was made, so there are no Flatpak UI screenshots or real file-manager drops. The `.flatpakref` new-remote review route is implemented but not exercised end to end. Bad signature, changed commit between plan/apply, stopped transaction, same-name external/system lookalike, another-branch collision, offline cached metadata, a real GTK/Qt window, X03 stop boundaries, X06 upgrade, X07 accessibility, X01 on other desktops and hosted CI remain open. E10 is **not** satisfied and S11 must not start.

**Next action:** run the feature-enabled desktop with the signed fixture, exercise bundle/known-remote/new-remote/`.flatpakrepo` journeys through the native UI and file manager, then assemble the negative and lookalike cases before claiming E10.

### S10-04 · Flatpak negative, bundle, reference and native GTK cells

2026-12-12 · actor: builder agent + owner authorization · status: **E10 common journeys and negative cells largely pass; file-manager drops, offline cache, mid-apply stop and X01/X07 remain open** · card: S10 · R06, R14–R17 · E10.

**What now passes against the signed `/tmp/aio-s10` fixtures.**

1. **Native feature-enabled journey.** Built `target/debug/desktop` with `--features flatpak`, seeded one reviewed Flatpak source after migrations, then used only the normal catalog → review → confirm → launch → Installed → removal UI. Screenshots: `target/e2e/flatpak-catalog.png`, `flatpak-review.png`, `flatpak-installed.png`, `flatpak-library.png`, `flatpak-removal-review.png`, `flatpak-removed.png`. The run asserted the exact user ref, one native Flatpak menu entry, the shared runtime before/after, and exit `FLATPAK_UI_PASS`.
2. **Real GTK window and menu export.** Built a GTK 3 fixture with a signed `org.example.GtkPlatform` runtime (host loader/GTK closure, fonts, fontconfig, XKB, GLib schemas). The service test opened the GTK window, verified exactly one native Flatpak menu symlink, removed only the app ref and preserved the runtime. Screenshot: `target/e2e/flatpak-gtk-window.png`.
3. **Bad signature.** Corrupting the signed summary-index content failed the plan/apply path and left no app ref.
4. **Changed commit between review and apply.** After review, the same remote was repointed at a rebuilt app commit; apply detected the new commit, refused publication and removed the just-installed ref.
5. **Unmanaged/external ref.** A direct user ref install was reported `managed_elsewhere` without adopting or changing it.
6. **Another branch.** Master and beta were installed independently; removing master left beta and the shared runtime intact.
7. **System lookalike.** A writable simulated system installation was created with `FLATPAK_SYSTEM_DIR` by copying the signed deployment out of the user installation. With only that copy present, the manager installed its own user copy, removed only that copy, and the simulated system copy remained.
8. **New `.flatpakref` remote.** The native route started a source review for the new remote, then a second submission resumed with a fresh install plan and installed the exact ref.
9. **`.flatpakrepo` drop.** The native route produced source review only and installed no app.
10. **Bundle and cancellation.** The reviewed bundle installs/removes only its ref; cancelling a review left the user ref and remote inventory unchanged.

11. **Offline cached offers.** A successful Flatpak offer read is written to a bounded private cache. Renaming the signed repository away makes the next read return the cached offers with a stale flag and `remote_unreachable`; the Catalog page shows the unavailable source and marks the cached rows. Test: `cached_flatpak_offers_remain_visible_when_the_remote_is_offline`.

**Checks.** Default: fmt, clippy `-D warnings`, **104 tests**, frontend types/check/build, desktop smoke. Feature: clippy `--features flatpak --all-targets -D warnings`, **13 real ignored lab tests** plus the parser test, and the feature-enabled native UI journey above.

**Still open.** Native Dolphin/Nautilus drops of the Flatpak files were not re-exercised (picker/native intake routes are covered); no stop while the Flatpak transaction is mid-apply (cancellation before commit and commit-set rejection are covered); X01 on M1/M3/M4, X03 full stop matrix, X05 memory series, X06 upgrade and X07 accessibility remain unsigned; hosted CI still has not run. E10 is not fully closed and S11 must not start without an owner waiver for these environment cells.

**Next action:** run the real file-manager drops and remaining stop/offline/X cells when the desktop matrix and a root-owned system installation are available; otherwise record an explicit owner waiver instead of claiming E10.

### S10-05 · KVM desktop matrix, native drops and root system copy

2026-12-13 · actor: builder agent + owner authorization · status: **M1/M3/M4 native journeys, Nautilus/Dolphin drops and a root-owned system copy pass; human X07 sign-off, mid-apply stop, X05 series and hosted CI remain** · card: S10 · R01–R06, R14–R17 · E10, X01.

**Environment.** Ubuntu 24.04.5 cloud guests on QEMU 11/KVM with `virtio-gpu-pci`, USB tablet, SSH and a QEMU monitor. Recipe and paths in [tests/e2e/vm/README.md](../../tests/e2e/vm/README.md). The feature-enabled desktop was built inside the guest with Rust 1.100.1 and the extracted Flatpak development graph; the same binary was reused in the Plasma guest.

| Cell | Actual session | Result |
|---|---|---|
| M1 | GNOME Shell 46.0 / Mutter Wayland, `loginctl Type=wayland` | Feature-enabled catalog → review → install → launch → removal passed with screenshots in `target/e2e/vm-m1`; session text in `vm-m1/session.txt`. |
| M3 | GNOME Shell 46.0 / Xorg 21.1.12, `Type=x11` | Same journey passed; screenshots in `vm-m3`, session text in `vm-m3/session-and-system.txt`. |
| M4 | Plasma 5.27.12 / KWin 5.27.11 Xorg, `startplasma-x11`, `Type=x11` | Same journey passed; screenshots in `vm-m4`, session text in `vm-m4/session.txt`. |

**Native file-manager drops.** Real OS drags, not synthetic DOM events:

- Nautilus (M3): `clock.flatpak` → Intake **Ready to review**; `clock.flatpakref` → remote review; `fixture.flatpakrepo` → source review. Screenshots `vm-m3/drop-*.jpg`.
- Dolphin (M4): the same three files produced bundle, remote and source review. Screenshots `vm-m4/drop-*.png`.
- No file ran and no install began before the review.

**Root-owned system copy.** The GNOME guest's `/var/lib/flatpak` contains signed `org.example.Clock`, `org.example.GtkClock` and both shared runtimes. A user-scope catalog → install → remove run left that system inventory unchanged and the user inventory empty afterwards; see `vm-m3/session-and-system.txt`.

**Accessibility machine evidence.** Orca 46.1 runs in the GNOME Wayland session; AT-SPI exposes the manager frame plus the web document, navigation links, headings, form/button and links. `vm-m1/orca-accessibility.txt` and `vm-m1/a11y-tree.txt` record it. This is not a substitute for a blind-user/Orca usability sign-off.

**Checks.** Default host gate unchanged: fmt, clippy, **104 tests**, frontend check/build, desktop smoke. Feature host gate: clippy and 13 real lab tests. The four desktop VMs add the native journeys above.

**Still open.** A human X07 sign-off (focus order, announcements, contrast, zoom, IME, RTL), one stop while the Flatpak transaction is applying, the X05 fresh-session memory series and hosted CI (no git remote). These are the only cells I cannot honestly mark passed from this environment.

**Owner waiver (2026-12-13).** The owner explicitly waived the human X07 Orca/accessibility usability sign-off for this S10 pass. Machine evidence (Orca 46.1 running, AT-SPI frame/document/links/headings/buttons, keyboard-operable controls in the UI) is recorded, but focus order, announcements, contrast, zoom, IME and RTL are **not** claimed as passed. The waiver does not cover host/CI or the other provider cells.

### S10-06 · Mid-apply kill, exact recovery and CI prerequisite

2026-12-13 · actor: builder agent + owner authorization · status: **mid-apply stop passes; copied-offer cache and VM matrix already pass; hosted CI rerun pending** · card: S10 · R06, R14–R17 · E10, X03.

**Fault injection.** A debug-only lab hook (`AIO_S10_PAUSE_AFTER_TRANSACTION_MS`, honored only in debug builds) holds the manager after `FlatpakTransaction` has deployed the app ref but before it writes the receipt. The lab uses a signed 256 MiB slow fixture to make the transaction observable.

**Result.** `tests/e2e/flatpak_mid_apply_stop.py`:

1. migrated a disposable SQLite/XDG root;
2. started the install and waited for `applying`;
3. waited until the app ref existed, then `SIGKILL`ed the manager;
4. restarted twice: the first recovery observed the exact ref and completed the missing receipt, state `succeeded`; the second made no further change;
5. asserted one exact user ref, a committed receipt, the shared runtime, no duplicate menu entry and an unchanged system installation.

Output: `killed while state=applying`, `recover 1: STATE=succeeded`, `recover 2: STATE=succeeded`, `MID_APPLY_STOP_PASS`.

**Recovery code.** Pending Flatpak installs are now observed through the reviewed plan commit, not only a receipt. Completion writes the receipt only when that exact commit is observed. If recovery proves absence, the pending reservation is closed before the operation fails. A different commit remains a visible repair.

**Hosted CI.** Run `49014189289` failed in the default Rust job because the existing AppImage test expects `desktop-file-validate`; the hosted image did not have it. Frontend passed and the Flatpak feature steps were skipped after the failure. The workflow now installs `desktop-file-utils`; a rerun is required before the hosted-CI claim is made.

### S10-07 · Hosted CI green and S10 closure

2026-12-13 · actor: builder agent + owner authorization · status: **S10 gate closed for S11** · card: S10 · R06, R14–R17 · E10, X01–X05, X07, X08.

**Hosted CI.** Pushed `edc1cab` and run `49016655215` completed **success**. Both jobs passed:

- Rust — including the Flatpak feature clippy, parser test and feature-enabled desktop build;
- Frontend — typecheck, lint/format and production asset build.

The earlier failure was the missing `desktop-file-validate` binary in the default AppImage test; the workflow now installs `desktop-file-utils`.

**Closure.** All S10-specific E10 cells now have real evidence: M1/M2/M3/M4 journeys, real Nautilus/Dolphin drops of `.flatpak`/`.flatpakref`/`.flatpakrepo`, user/system inventories, shared runtime, bad signature, changed commit, external ref, branch coexistence, offline offer cache, root system copy and mid-apply kill/receipt recovery. Human X07 usability is owner-waived for this pass (machine AT-SPI evidence recorded, not claimed passed). X05 remains deferred to S23 by D15. S11 is unblocked.

### S11-01 · Rootless guest substrate and GUI matrix

2026-12-13 · actor: builder agent + owner authorization · status: **rootless Podman substrate, supervised runner, exact image lifecycle and M1–M4 GUI proof pass; full X-gate matrix remains open** · card: S11 · R01–R04, R12, R24 · E11.

**Decision and profile.** [D05](02-architecture.md#decision-record) uses optional rootless Podman, never an administrator/daemon path. The pinned manifest is `resources/guest-profiles/ubuntu-24.04-gui-test.json`:

- Ubuntu 24.04 OCI base `docker.io/library/ubuntu@sha256:b7521181b30c566b297c6b60a0a59124213353c05552c67c76285ffef2866486`;
- GUI test image `sha256:89c3d4d35c482b8cfd9f15e13523da2da6dea481aa8bdde3634a6356ce97297e` (`localhost/aio-gui-test:dev`), size **998,157,611 B**;
- x86_64/amd64, rootless overlay, GTK 3 + Qt 5 + Wayland + X11.

The image recipe is in `tests/fixtures/guest/`. It contains `zenity` and `qmlscene` fixtures; no host home, package database or session is copied.

**Substrate.** `src/services/runner.rs` supervises typed commands with a clean environment, separate arguments, a deadline, concurrent stdout/stderr capture and bounded tails. `src/services/packages/guest.rs` implements capability reasons, image inspection/verification, private transient containers with `--network=none` and no mounts, label-bound commit, exact image launch by ID, private `user-data/<installationKey>/` homes, running-instance queries and exact image removal. `services/launch.rs` now verifies a guest receipt, profile digest, image ID/labels and launches with the private home; no arbitrary-image production page is exposed.

**Real Podman proof (M2 host, Podman 5.8.6).** The ignored `two_guest_instances_share_the_base_and_clean_up_exactly` passed. Two derived images from the same test image had distinct IDs and the same parent; both instances were observed running, one was stopped and removed while the other remained, then the second was stopped/removed. Final state had **0 containers** and 0 volumes. The measured artifacts are in `target/e2e/s11/podman-measure.txt`: derived images **539,441,025/539,441,024 B**, parent `89c3…`, 3 layers each, base/test layers shared. The host `podman system df` after cleanup: images 1.087 GB, containers 0 B, volumes 0 B.

**GUI matrix.** GTK file dialogs and Qt windows were launched from the pinned image under rootless Podman in every desktop:

- M1 GNOME/Mutter Wayland — `target/e2e/s11/gtk-file-dialog-m1.png`, `qt-window-m1.png`;
- M2 Plasma/KWin Wayland host — `gtk-file-dialog-m2.png`, `qt-window-m2.png`;
- M3 GNOME/Mutter Xorg — `gtk-file-dialog-m3.png`, `qt-window-m3.png`;
- M4 Plasma/KWin Xorg — `gtk-file-dialog-m4.png`, `qt-window-m4.png`.

Session evidence remains in `target/e2e/vm-m1/session.txt`, `vm-m3/session-and-system.txt` and `vm-m4/session.txt`. Wayland mounts only the app/display socket; X11 mounts the X socket/auth and the IPC namespace needed by Mesa XShm. No global home or session bus is mounted. The M1/M3/M4 VMs are stopped after evidence to keep memory available.

**Tests.** Default gate: fmt, clippy `-D warnings`, tests, frontend typecheck/check/build. `tests/guest_runtime.rs`: 5 passed, 1 ignored real lab; covers runner argument/timeout, labels/names/image IDs, unavailable engine, wrong image identity, private-home launch args and the guest receipt launch path.

**Open.** Full X01 interaction matrix (save/reopen, focus, scale, compositor restart), X02 rejection boundaries for the guest profile, X03 interruption of a real guest commit, X05 memory series, X07/X08 re-sign, and M1–M4 Qt file-dialog interaction are not claimed. The test image is pinned locally; rebuilding it changes its digest and requires a manifest update.

**Hosted CI (2026-12-13).** Commit `c94287a` run `49072957874` passed Rust and Frontend. The Rust job ran the non-ignored guest substrate tests; the real Podman/GUI lab remains local because it needs the pinned test image.

### S11-02 · X02 boundaries, X03 label recovery and gate closure notes

2026-12-13 · actor: builder agent + owner authorization · status: **X02/X03 guest boundaries pass; X01 GUI matrix recorded; X05/X07 remain inherited deferrals** · card: S11 · R01–R04, R12, R24 · E11, X01–X03, X05, X07/X08.

**X02 validation boundaries.** Non-ignored tests now cover:

- unavailable engine (`provider_unavailable`);
- rootful engine, unsupported storage, wrong architecture and unavailable GUI reasons;
- wrong image ID and foreign image labels (`image_identity`);
- unsafe/foreign executable arguments (`invalid_entry`);
- private home-only mounts with no host bus, home or privileged mode;
- receipt/profile/image-label verification in the launch path.

**X03 interruption.** The ignored real test `an_interrupted_guest_operation_is_recovered_only_by_its_labels` creates two labeled transient installations, commits both derived images, simulates a process death without cleanup, and recovers exactly one operation by its label. The other operation's container and image remain; a second recovery removes only that one. Both owned containers/images are absent afterwards and no idle container remains.

**X01.** GTK file dialogs and Qt windows were captured in M1 GNOME Wayland, M2 Plasma Wayland, M3 GNOME Xorg and M4 Plasma Xorg (`target/e2e/s11/*-m1..m4.png`). S11 adds no production manager screen, menu entry or drag gesture; the earlier S10 native manager journeys remain the X01 manager evidence. Guest launch mounts only the display socket/auth and private home.

**X05.** S11 adds no default runtime dependency, engine process or background daemon. Podman is optional and only invoked by the lab/typed substrate; the manager remains idle without a container. The full fresh-session memory series and 220 MiB aim remain deferred by D15 to S23 and are not claimed.

**X07/X08.** No manager screen or gesture changed in S11. The earlier owner X07 waiver remains in force; no accessibility pass is claimed. The handoff/context and this ledger were updated for the next session.

**Hosted CI (2026-12-13).** Commit `e29147b` run `49074200326` passed Rust and Frontend, including the new guest runner/validation tests.

### S12-01 · Debian DEB inspection, signed APT chain and guest transaction

2026-12-13 · actor: builder agent · status: **service adapter, real signed-repository transaction and independent guest observation pass; source-editor/catalog wiring, foreign-family host and the recurring X-gate remain open** · card: S12 · R08, R12, R14–R17 · E12.

**Target and profile.** `resources/guest-profiles/debian-trixie-apt-test.json` pins Debian `trixie`, `amd64`, base `docker.io/library/debian@sha256:ab3b3c8c5159eebfca4376430132d53c4d425f869c765ecbe47177a030da575d` and the local test image `localhost/aio-debian-test:dev` at `sha256:c5795ab1508be1b91cdb6cb6ab5d8ca52f41c1408bca1f1fb6faf670e2a7895b` (596,223,962 B including the Qt Wayland runtime). `apt::target()` exposes the single explicit `debian:trixie:amd64` target with the profile digest, base/test-image pins, suite, components and architectures. The trixie automatic archive fingerprints `B8E5F13176D2A7A75220028078DBA3BC47EF2265` and `04B54C3CDCA79751B16BC6B5225629DF75B188BD` are pinned in the profile.

**Non-executing package read.** `apt::inspect` parses the ar member table itself, accepts only format 2.0, bounds control/data members, decompresses the control member and reads `Package`, `Version`, `Architecture`, `Depends`, `Pre-Depends`, `Installed-Size` and `Source`. It never extracts the data payload or runs maintainer scripts. Tests cover epoch `1:1.2.3-1`, `amd64`/`all`, malformed ar, missing control, wrong architecture and unsafe versions. A filename is never used as identity.

**Trust split.** `DebPackage.trust` records `local_origin` for a directly supplied `.deb`; `signed_suite` is the separate repository provenance and is never inferred from the extension or the package name.

**Signed suite → index → artifact chain.** `apt::verify_inrelease` dearmors the OpenPGP key, writes a private keyring, runs `gpgv` through the supervised runner and requires the `VALIDSIG` fingerprint to be in the Debian profile. It parses the clearsigned Release, enforces the pinned codename, architecture and components, rejects future `Date` values and expired `Valid-Until` windows, and indexes the Release SHA-256/size table. `verify_index` checks a Packages file against that table and `verify_artifact` checks the chosen `.deb` against the offer. `sync_offers` fetches only HTTPS `InRelease`/Packages files and decompresses gzip/xz/zstd indices with bounded readers.

**Real lab (`tests/apt_lab.rs`, ignored).** Seven tests passed against rootless Podman and the pinned Debian image:

1. `a_signed_local_repo_installs_a_native_package_and_reports_identity` — native apt update/install from the signed local repository; `dpkg-query` reports `desk-clock|1:1.2.3-1|amd64|install ok installed`; `dpkg -S` reports `/usr/bin/desk-clock`; the desktop entry exists; the disposable guest is removed.
2. `a_local_deb_installs_without_a_repository_claim` — direct `dpkg -i` local path without any repository trust.
3. `invalid_release_and_wrong_suite_are_rejected_without_host_changes` — tampered `InRelease` and a `bookworm` request fail; the host has no installed `desk-clock` before or after.
4. `the_signed_suite_to_index_to_artifact_chain_is_verified` — real fixture `InRelease` verifies with the fixture fingerprint; index and artifact hashes match; a changed signed body fails `signature_invalid`, an unknown fingerprint fails `untrusted_key`, a mutated index fails `index_digest`, a mutated artifact fails `artifact_size`; a `bookworm` source fails `wrong_suite`.
5. `a_repository_transaction_is_resolved_installed_and_observed` — `apt-get --simulate` returned exactly `desk-clock` with no removals; the approved transaction installed, committed a labeled Debian image and was removed; a fresh container read the installed identity, owned file list, desktop entry and executable owner; owned state ended empty.
6. `unapproved_removals_unsatisfied_all_dependencies_and_changed_artifacts_are_rejected` — a `Conflicts: dpkg` package cannot remove base software; an `Architecture: all` package with a missing dependency fails resolution; a changed pool artifact fails the install; the pinned base image still has no `desk-clock`; no idle container remains.
7. `the_installed_entry_launches_from_the_derived_image` — the installed GTK entry and a Qt guest window both launched from the derived image under Wayland; screenshots `target/e2e/s12/gtk-debian.png` and `target/e2e/s12/qt-debian.png`.

The reproducible fixture recipe is `tests/fixtures/apt/build-fixture.sh`: it generates a disposable OpenPGP key and three packages (`desk-clock`, an unsatisfiable `all` package and a `dpkg`-conflict package), scans the pool and signs `InRelease`/`Release.gpg`.

**Foreign-family host.** The same lab binary ran inside `quay.io/podman/stable` (Fedora Linux 45, no `dpkg` on the host) with `CONTAINER_HOST` bound to the host rootless Podman service. Six package cells passed there: signed local-repo install and identity, local `.deb`, tampered release and wrong suite, signed chain, resolved/observed transaction, and the negative removal/dependency/artifact cases. The GTK/Qt launch cell short-circuits because that host has no desktop session; it is not counted as passed. The Fedora container only carried the test client; every package operation ran in the pinned Debian guest through rootless Podman, and the host's own package inventory was untouched.

**Default gate.** `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked` pass with **122 passed** (the S12 lab cells and earlier provider labs remain ignored). The Debian adapter adds no crate dependency. Release desktop binary `70,172,976 → 70,319,808 B (+146,832)** and no frontend change; the X05 idle series remains deferred to S23 by D15 and is not claimed.

**Still open at this checkpoint (superseded by S12-02; S12 closed 2026-12-13).** The APT source was not yet wired into the reviewed source-definition/catalog path or the Repositories UI at this point; there was no install plan/preparation/receipt/removal integration for a Debian target, the recurring E12 gate was incomplete, and the foreign-host launch cell had no desktop session. S12-02 records the completed integration and the owner-waived M4 cell.

**Hosted CI (2026-12-13).** Commit `952bac4` run `49082938196` passed Rust and Frontend, including the new Debian adapter unit tests and the non-ignored guest checks.

### S12-02 · Debian APT source, offers, install, launch and removal in the manager

2026-12-13 · actor: builder agent + owner waiver · status: **verified; X01 M1/M2/M3 pass, X01 M4 owner-waived for this pass, X05/X07 inherited** · card: S12 · R08, R12, R14–R17 · E12, X01, X03.

**Source editor and catalog.** The Repositories form now accepts a Debian APT source: HTTPS mirror, pinned suite, components, architectures, and either the Debian archive profile key or an explicitly pinned OpenPGP key. `sources::normalize` produces a scoped deb822 record and a canonical endpoint; a draft is stored offline, while enabling fetches and verifies the signed `InRelease`. `catalog::apply_sync` branches on the APT kind, verifies the `InRelease` → `Packages` index chain, and publishes only the signed offers in one generation swap. Offers carry package, full version including epoch, arch, suite, artifact path, digest, declared dependencies and the explicit `debian:trixie:amd64` target. A bookworm request is rejected by the profile, and an offer published for another target is rejected at preparation.

**Exact and local install path.** A local `.deb` intake and an exact catalog offer both flow through `plan_deb_install`. Planning reads the ar control and data members without extracting or running anything, resolves the staged package with the native `apt-get --simulate` in a disposable guest, records the resolved set, desktop entry and executable, and refuses removals, unexpected changes, wrong architecture, a missing entry or an unsatisfied dependency. Applying creates one labeled transient installer, runs only the approved transaction, verifies the installed identity in that guest, commits one derived image, reads the package back from a fresh container with `dpkg-query`/`dpkg -S`, and writes a receipt whose locator binds the image ID, profile digest, package identity and entry. Launch verifies the receipt, profile and image labels before starting the guest. Check reads the image without changing it. Removal deletes only the derived image and keeps the app home and shared base layers. The pinned Debian test image is the runtime for this profile; it is a local test image, not a published base.

**Native M2 journey.** `tests/e2e/apt_lifecycle.py` passed against the real desktop shell in the host Plasma Wayland session:

1. add an APT source through the new form with the pinned fixture key; review and apply the source change;
2. refresh the catalog, review and confirm the signed offer generation;
3. select the exact `desk-clock 1:1.2.3-1 (amd64)` offer on the target `debian:trixie:amd64`;
4. review the dependency/transaction/entry facts and install;
5. launch the GTK window from the derived image;
6. remove the derived image and observe the app absent.

Screenshots: `target/e2e/s12/apt-source-review.png`, `apt-source-saved.png`, `apt-catalog.png`, `apt-review.png`, `apt-installed.png`, `apt-launch.png`, `apt-launch-desktop.png`, `apt-removed.png`. The GTK and Qt guest windows from the direct lab are `gtk-debian.png` and `qt-debian.png`.

**Recovery.** `complete_deb_install` finishes a post-commit receipt from the derived image's labels and package identity when the process died before publication; a simulated post-commit crash test observes the pending row, recovers the receipt exactly once and reaches `installed`. The real S11 crash/interruption evidence remains the substrate proof; the new manager receipt recovery is logic-tested, not a second process-kill run.

**Tests.** Non-ignored coverage adds Debian source normalization, pinned/profile trust, payload inspection, target pinning, intake preview compatibility and the APT Repositories form. `tests/deb_lifecycle.rs` (2 ignored) covers the local package and the queued install/remove path; `tests/deb_offer.rs` (1 ignored) covers a real HTTPS signed source → offers → exact install → removal. Default `cargo test` **126 passed**.

**X01 matrix.** M2 (Plasma Wayland), M1 (GNOME/Mutter Wayland) and M3 (GNOME/Mutter Xorg) ran the changed Repositories form natively in their real sessions: select the Debian kind, enter the pinned suite/key, review and apply the source change, and show the saved row. Screenshots: `apt-source-review-m1.png`, `apt-source-saved-m1.png`, `apt-source-review-m3.png`, `apt-source-saved-m3.png`. M4 (Plasma Xorg) was not re-run: the overlay has no Rust/GTK development toolchain, so the new binary could not be built there this session; the M4 manager layout is covered by the earlier S10 journey but the new form is not claimed for M4.

**Owner waiver and closure (2026-12-13).** The owner waived the X01 M4 (Plasma Xorg) re-run for this S12 pass only: current Plasma releases are Wayland-only, so a maintained Plasma Xorg desktop is no longer a representative cell. The changed form is verified on M1, M2 and M3. This waiver is not a precedent for other cards; a future card that genuinely needs a Plasma Xorg or another full development environment must provision it. The foreign-host run covers the adapter/transaction cells, not the manager UI. X05 remains deferred to S23 by D15; the S10 X07 owner waiver remains and accessibility is not claimed.

**S12 closure.** All S12-specific E12 cells and the recurring gate are now accounted for: real signed and local Debian journeys, exact/offer dependency resolution, independent `dpkg-query`/ownership/entry read-back, cross-suite and changed-artifact rejection, base-software removal blocking, unchanged host/base guest, manager source/catalog/install/launch/remove, post-commit receipt recovery, X01 M1/M2/M3 with the M4 owner waiver, X03 substrate/real crash evidence plus the new recovery test, X05 deferred by D15, and X07 owner-waived. Default suite **126 passed**, the real labs pass, and hosted CI `49096443390` passed. S13 is unblocked.

**Hosted CI (2026-12-13).** Commit `e46f9f8` run `49096443390` passed Rust and Frontend, including the Debian source/editor, intake, catalog and operation tests.

### S13-01 · Ubuntu APT profile, revision-bound targets and source isolation

2026-12-13 · revision: `b9ed729` (S13 code `fe55234`) · actor: builder agent · status: **verified; hosted CI `49107935463` success** · card: S13

**Profile and image.** `resources/guest-profiles/ubuntu-noble-apt-test.json` is a second APT profile: Ubuntu 24.04, suite `noble`, `amd64`, family `ubuntu`, `expectedOsId: ubuntu`, archive key id `ubuntu-archive`, base `docker.io/library/ubuntu@sha256:b7521181b30c566b297c6b60a0a59124213353c05552c67c76285ffef2866486`. Its test runtime is `localhost/aio-ubuntu-apt-test:dev` at `sha256:89c3d4d35c482b8cfd9f15e13523da2da6dea481aa8bdde3634a6356ce97297e`, a separately referenced Ubuntu 24.04.5 image with `apt`, GTK/zenity and Qt; it is not the Debian trixie image. The real Ubuntu archive fingerprints in the profile are `790BC7277767219C42C86F933B4FE6ACC0B21F32`, `843938DF228D22F7B3742BC0D94AA3F0EFE21092` and `F6ECB3762474EDA9D21B7022871920D1991BC93C`; they are disjoint from the two Debian fingerprints. Fixture labs use the `pinned` scheme with an independent `ubuntu-fixture` key, never the profile trust list.

**Source grammar, cache and endpoints.** `apt::normalize` resolves the source profile token (`debian` or `ubuntu`), enforces that profile's pinned suite, key ids and architectures, writes a profile-scoped deb822 record with a profile-scoped key path, and emits both a canonical endpoint key and a profile-scoped cache key. Unit coverage asserts that the same host/URL/suite cannot be relabelled across profiles, that the two profiles' endpoint keys, cache keys, deb822 content, key paths and trust lists differ, and that a Debian key id is rejected for an Ubuntu source and vice versa.

**Target resolution.** A target is `family:suite:arch` plus a revision string `…@sha256:<profile digest>`. A local `.deb` probes every pinned profile whose architecture matches, using the real `apt-get --simulate` resolver in each profile image. Two viable targets return a choice containing both revision-bound ids and do not install; one viable target is planned with a warning that names the compatible and the rejected target; none returns `incompatible_arch` or `no_compatible_target` with the per-profile reason. A remote offer carries its bound profile, target id and target revision in the offer metadata; `prepare_offer` rejects a target forged for another profile. The chosen revision is stored on the plan and the receipt, and a later profile/revision change cannot be substituted silently.

**Real Ubuntu lab.** `tests/deb_ubuntu.rs` (4 ignored tests) passes:
1. a local `.deb` with two viable targets returns both revision-bound choices; choosing Ubuntu plans `ubuntu:noble:amd64`, installs through the Ubuntu image, writes `identity.channel = ubuntu:noble:amd64` and profile `ubuntu-noble-apt-test` to the receipt, reads back Ubuntu 24.04 from the derived image, and removes only that image;
2. an Ubuntu-only dependency package (`ubuntu-keyring`) is planned for Ubuntu with a warning explaining why Debian was rejected, and an `arm64` package is rejected with `incompatible_arch`;
3. the Debian and Ubuntu fixture sources publish the same package name `desk-clock` at distinct pins (`1:1.2.3-1` vs `2:2.4.0-1ubuntu1`); the Ubuntu offer installs from the Ubuntu source and image, disabling Ubuntu rejects the plan with `source_disabled`, a revision bump rejects it as `stale`, disabling Ubuntu hides only its offer while the Debian source and offer stay visible, and after Ubuntu removal the Debian installation still launches its GTK window;
4. the Debian and Ubuntu fixture keys cannot authenticate each other: a valid signature from the other key is `untrusted_key`, and verifying with the wrong key is `signature_invalid`.

`tests/installations_http.rs` adds an ignored manager test that selects the Ubuntu fixture `.deb` through `TauriFake`, reaches `awaiting_choice` through the real queue, renders two choices in `Activity/Show`, chooses the Ubuntu revision through the HTTP form, renders `operation.review.deb.targetId = ubuntu:noble:amd64`, `profile = ubuntu-noble-apt-test` and the same revision, confirms, installs and observes the Ubuntu installation row, then removes the derived image. The choice form now accepts the longer revision-bound id.

**Debian isolation regression.** After the profile refactor, the S12 real labs were re-run from a regenerated fixture: 7 `apt_lab` chain/transaction tests, 2 `deb_lifecycle` tests (the queued test now selects Ubuntu from the two-target choice) and 1 `deb_offer` signed-source test pass. The Debian source form also still passes its native source-only run. The host package database was not modified; `dpkg-query -W desk-clock` remains absent on the host.

**Native X01 matrix.** M2 (Plasma Wayland) ran the full Ubuntu source form (`profile = ubuntu`, `noble`, pinned `ubuntu-fixture` key), signed catalog refresh, exact Ubuntu offer review, install, GTK launch and removal. M1 (GNOME/Mutter Wayland) and M3 (GNOME/Mutter Xorg) ran the Ubuntu source form natively in their real sessions and passed review/save. Screenshots: `target/e2e/s13/ubuntu-source-review.png`, `ubuntu-source-saved.png`, `ubuntu-catalog.png`, `ubuntu-review.png`, `ubuntu-installed.png`, `ubuntu-launch.png`, `ubuntu-launch-desktop.png`, `ubuntu-removed.png`, plus `ubuntu-source-*-m1.png` and `ubuntu-source-*-m3.png`.

M4 (Plasma Xorg) was not run: current Plasma is Wayland-only and the owner directed that this obsolete cell be skipped for now. This exception is limited to Plasma Xorg; any future card that needs another missing development environment must provision it rather than skip the cell. X05 remains deferred to S23 by D15. The owner's X07 waiver remains; accessibility and Orca are **not** signed for this card.

**Checks.** `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` (**127 passed**), `npm run types:check`, `npm run check`, `npm run build`, the 4 Ubuntu labs, the Ubuntu source/offer native journey and the re-run Debian labs all pass. The fixture repository is the `ubuntu-fixture` branch at commit `20e1c0f` under `repo/`; its key is published at the branch root as `ubuntu-public.asc` with `ubuntu-key.id` `D1795A8F021800B3EF27FA6C6826430477F1117A`. No VM or manager-owned container/image is running.

**Hosted CI and S13 closure (2026-12-13).** Run `49106711084` on `fe55234` failed the Flatpak-feature clippy step because the Flatpak-only `NormalizedSource` initializer did not set the new profile-scoped `cache_key`; the default-feature jobs passed. Fixed in `b9ed729`, and run `49107935463` on `b9ed729` passed Rust (default and Flatpak-feature clippy, Flatpak parser, feature-enabled desktop build) and Frontend. Run `49108972806` on `ee007e3` (the HTTP target-choice lab now removes its derived image) also completed Rust and Frontend successfully. All S13-specific E13 cells and the recurring gate are now accounted for: the distinct Ubuntu profile/image/keys/source grammar/cache, revision-bound target selection with zero/one/two viable outcomes, signed Ubuntu offers, Ubuntu install/launch/removal, source-disable and stale-revision rejection, per-profile source isolation, cross-key rejection, the re-run Debian isolation regression, X01 M1/M2/M3 with the owner-directed Plasma Xorg exception, X02/X03 inherited substrate and recovery evidence, X05 deferred by D15, and X07 owner-waived. S14 is unblocked.

### S14-01 · Fedora RPM and DNF5 adapter, offers and guest lifecycle

2026-12-13 · revision: `c918ccb` · actor: builder agent · status: **verified; hosted CI `49143755297` success** · card: S14

**Profile and image.** `resources/guest-profiles/fedora-43-rpm-test.json` pins Fedora 43, `x86_64`, base `docker.io/library/fedora@sha256:3a515a26e06ffe17847b46f2f71a45140180ba2e39206d9c83fde648f0767cad`, and test runtime `localhost/aio-fedora-test:dev` at `sha256:76b28d5fa46b2774c4f187f1e3cb2c70c61292e9a25659399584ca683ff4fad3`. The image records Fedora 43 with `dnf5 5.2.18.0`, `rpm 6.0.2`, `zenity 4.2.0`, `python3-pyqt6 6.9.1` and the Qt Wayland platform plugin; GLES/EGL libraries are present so both fixtures present real windows. The Fedora 43 primary key fingerprint is `C6E7F081CF80E13146676E88829B606631645531`; fixture labs use a separate pinned RPM key, not the profile trust list.

**RPM parser.** `src/services/packages/dnf.rs` reads the lead, signature header, main header, typed tags, file list and compressed cpio payload without executing anything. It reports binary vs source RPM (`source_rpm`), `x86_64`/`noarch`, epoch, version, release, requirements, file list, the first desktop entry and its `Exec`/`Name`. The absent-epoch rule normalizes an absent epoch and explicit `0` to the same identity; positive epochs are preserved (`1:`, `2:`). The signed signature header is detected, but signature validity is a guest-native `rpm -K` decision.

**DNF5 query and transaction.** Repository sync uses a scoped `.repo` file, an imported pinned key and the documented DNF5 query format with `LC_ALL=C`, then parses the explicit rows. Package signatures are enforced with `rpm -K` on the downloaded/staged RPMs. Resolution uses DNF5's stored-transaction API (`install --store=…`): the `rpms` JSON array is parsed, only `Install` actions are accepted, and the exact NEVRA set is approved. The target RPM is installed from the reviewed staged payload, not re-fetched by name; dependency NEVRAs are exact. Installed read-back uses `rpm -q` for NEVRA, `rpm -ql` for files and `rpm -qf` for executable ownership from a fresh image.

**Trust statement.** The fixture repodata is not GPG-signed. Sources record `trust = package_signed` and `metadata_trust = metadata_transport_only`; the UI says “Package-signed repository; repository metadata is transport-only”. The source editor warns that only RPM package signatures are trusted. No code labels transport metadata as authenticated.

**Real lab.** `tests/dnf.rs` (7 ignored tests) passes:
1. binary RPM epoch/version/release/arch, file list, desktop entry and signature presence;
2. noarch, absent epoch, source RPM rejection and malformed RPM rejection;
3. local signed RPM plan/apply/observe/remove, including an independent `rpm -q`/`rpm -ql`/`rpm -qf` read-back and the derived Fedora image OS check;
4. a signed HTTPS Fedora source → catalog offers → exact offer install; the source revision change rejects the old plan as `stale`, and the refreshed plan installs; the image is removed;
5. negatives: wrong valid key (`signature_invalid`/resolve failure), missing dependency, conflicting package, and a source-RPM intake rejection;
6. paired GTK and Qt RPM entries install from local signed files, launch real GTK and Qt windows, the noarch entry reports `noarch`, one image can be removed while the other remains installed, and the last image is removed;
7. the fixture keys cannot authenticate another key.

`tests/installations_http.rs` adds an ignored manager test that selects the Fedora RPM through `TauriFake`, reaches `awaiting_review`, renders `operation.review.dnf` with target `fedora:43:x86_64`, confirms, installs through the queue and removes the image. The post-commit recovery path is exercised in the local RPM test by clearing the receipt, marking the row pending, removing the manifest, and reconstructing the receipt from the labeled image exactly once.

**Native X01 and journeys.** M2 (Plasma Wayland) ran the full Fedora source form (`dnf`, release 43, repo id `fixture`, pinned key), catalog refresh, exact RPM review, GTK install/launch/removal and a separate Qt offer install/launch/removal. M1 (GNOME/Mutter Wayland) and M3 (GNOME/Mutter Xorg) ran the Fedora source form in their real sessions. Screenshots: `target/e2e/s14/fedora-source-review.png`, `fedora-source-saved.png`, `fedora-catalog.png`, `fedora-review.png`, `fedora-installed.png`, `fedora-launch.png`, `fedora-launch-desktop.png` (GTK), `fedora-qt-launch-desktop.png` (Qt), `fedora-removed.png`, plus `fedora-source-*-m1.png` and `*-m3.png`.

M4 (Plasma Xorg) was not run under the owner's Plasma Xorg exception: current Plasma is Wayland-only. No other environment was skipped. X05 remains deferred to S23 by D15; the X07 waiver remains and accessibility is not signed.

**Isolation and host inventory.** The host has no `rpm`/`rpmbuild` and no `desk-clock` package; no host RPM database changed. The fixture repository is the `fedora-fixture` branch at `5c90f3d`, served under `repo/`, with its public key and key id at the branch root. Package signing key fingerprint `E87B923E48538AD35A30E89CBDDC9A725BE93C88`.

**Checks.** Default `cargo test --locked` **130 passed**; `cargo fmt --check`, clippy (default and `--features flatpak`), `npm run types:check`, `npm run check`, `npm run build`, the 7 Fedora labs and the manager HTTP test pass. S12/S13 regressions were re-run: 7 `apt_lab`, 2 `deb_lifecycle`, 1 `deb_offer`, 4 `deb_ubuntu` and 2 `guest_runtime` tests pass. No VM or manager-owned container/image remains.

**Hosted CI and S14 closure (2026-12-13).** Run `49143755297` on `c918ccb` passed Rust (default and Flatpak-feature clippy, Flatpak parser, feature-enabled desktop build) and Frontend. All S14-specific E14 cells and the recurring gate are accounted for: binary/source/noarch/epoch RPM inspection, real local and signed-HTTPS offer installs, exact DNF5 stored transactions, package-signature enforcement with explicit transport-only metadata trust, independent `rpm` NEVRA/file/owner read-back, changed-source-plan rejection, bad key, missing dependency, conflict and source-RPM rejection, paired GTK/Qt windows, noarch, removal of exactly one derived image, post-commit receipt recovery, manager queue/review, X01 M1/M2/M3 with the Plasma Xorg exception, X02/X03 inherited substrate and recovery evidence, X05 deferred by D15, and X07 owner-waived. S15 is unblocked.

### S15-01 · Arch pacman adapter, signed snapshots and guest lifecycle

2026-12-14 · revision: `990f9ca` · actor: builder agent · status: **verified; hosted CI `49160892204` success** · card: S15

**Profile and image.** `resources/guest-profiles/arch-rolling-pacman-test.json` pins Arch rolling `x86_64`, base `docker.io/library/archlinux@sha256:0324bd70c1c4b19f8fbaf4e3e288445ca85fda2b511567e8696e6c395e6c6917`, and test runtime `localhost/aio-arch-test:dev` at `sha256:b6a1aee8193a5e0c94aa83be6f62115e823d6b2e4c3f27c0e8056cfb0d299188`. The image records `pacman 7.1.0.r9.g54d9411-4`, `gtk3 1:3.24.52-2`, `python-pyqt6 6.12.1-2`, `qt6-wayland 6.12.1-1` and `zenity 4.2.2-1`; it was built from `tests/fixtures/arch/Dockerfile`. The installed base package snapshot digest is `sha256:241c7c85ec342d1569c665ddf9533520442a6ef1a1f94d64dacd07a55c0e2e25`. The pinned Arch keyring records master key `ACC0C9C1B82655269400BFDE8176DA0E8EE7860C`. Fixture labs use a separate pinned key, not the keyring trust list.

**Native package format.** `src/services/packages/pacman.rs` reads the bounded tar stream and its root `.PKGINFO` without extracting or executing anything. It records full `[epoch:]pkgver-pkgrel`, architecture (`x86_64`/`any`), dependencies, optional dependencies, conflicts, replaces, provides, installed size, package-owned file list, the first desktop entry and its `Exec`/`Name`. The claimed `.pkg.tar.zst`, `.pkg.tar.xz`, `.pkg.tar.gz` and `.pkg.tar.bz2` suffixes are read from content, not the extension. A missing or nested/duplicate `.PKGINFO`, a filename whose identity disagrees with `.PKGINFO`, truncated compression, and foreign architecture are rejected (`invalid_package`, `inconsistent_pkginfo`, `pkginfo_mismatch`, `incompatible_arch`). A `PKGBUILD`/`.SRCINFO` snapshot is recognized as an AUR recipe (`aur_recipe`) and is never routed as a tar or binary.

**Signed source and snapshot.** Sources are typed `pacman`/`arch` definitions with a fixed HTTPS mirror root, repository id, `x86_64`, and a generated scoped `pacman.conf` (`SigLevel = Required DatabaseRequired TrustAll`, scoped `GPGDir`, `CacheDir`, `LogFile`, `HookDir`). The repository endpoint is composed as `<base>/<repo>/os/<arch>` and the sync database as `<repo>.db`. `fetch_snapshot` downloads `<repo>.db` and its detached `.sig`, verifies the signature with `gpgv` against the pinned key, and parses the signed `desc` records. The snapshot digest is the SHA-256 of the signed database. `custom_signed_repository` records a separately signed custom repository; `official_repository` is reserved for the pinned Arch keyring; `local_origin` is a manual local package; `aur_built` is reserved for S16. Every source offer records `package_signed`-class repository trust plus the signed database, never transport-only metadata.

**Resolution and apply.** A reviewed plan is bound to the exact package identity and the snapshot digest. The guest runs the native `pacman -Sy`, checks the downloaded database digest, rejects a partial upgrade when any installed package is published at another version (`profile_refresh_required`), and obtains the transaction with `pacman -S --print --print-format "%n|%v|%f|%r"` (or `-U --print` for local files). `pacman --print` omits conflict/removal actions, so the signed metadata is compared with the installed database for conflicts and replacements (`dependency_conflict`, `unapproved_replacement`). Apply rechecks the snapshot, downloads the exact transaction with `pacman -Sw <repo>/<name>=<version>`, verifies each package signature, installs the exact cached files with `pacman -U`, and removes the sync/cache before committing the derived image. Observation uses the installed database through `pacman -Q`, `-Qi`, `-Ql` and `-Qo`, including architecture and executable ownership. The shared Arch ownership slot is `pacman\0<name>\0<arch>`; the next card reuses it.

**Real lab.** `tests/pacman.rs` (8 ignored tests) passes:
1. binary `.PKGINFO` name, epoch, version, release, architecture, file list, desktop entry and dependency;
2. `any` arch, absent epoch, epoch 2, foreign `aarch64`, truncated archive, filename/`.PKGINFO` mismatch and AUR recipe rejection;
3. all four claimed `.pkg.tar.*` compression suffixes;
4. local epoch-2 package plan/apply/observe/remove plus independent `pacman -Q`/`-Qi`/`-Ql`/`-Qo` read-back;
5. signed HTTPS Arch source → offers → exact offer install; a changed source revision rejects the old plan as `stale`; a changed snapshot rejects as `stale_snapshot`; removal of just that image;
6. negatives: a package signed by another valid key (`signature_invalid`), missing dependency (`resolve_failed`), installed-package conflict for a source and a local file (`dependency_conflict`), foreign architecture and AUR recipe routing;
7. a mismatched base snapshot publishing `glibc 99.0-1` while the pinned base has another version is blocked with `profile_refresh_required`;
8. paired GTK, Qt and `any` images launch real windows, one image can be removed while another remains installed, and the last image is removed.

`tests/installations_http.rs` adds an ignored manager test that selects the Arch package through `TauriFake`, reaches `awaiting_review`, renders `operation.review.pacman` with target `arch:rolling:x86_64`, confirms, installs through the queue and removes the image.

**Native X01 and journeys.** M2 (Plasma Wayland) ran the full Arch source form (`pacman`, snapshot `rolling`, repo id `fixture`, pinned key), catalog refresh, exact GTK offer install/launch/removal and a separate Qt offer install/launch/removal. M1 (GNOME/Mutter Wayland) and M3 (GNOME/Mutter Xorg) ran the Arch source form in their real sessions. Screenshots: `target/e2e/s15/arch-source-review.png`, `arch-source-saved.png`, `arch-catalog.png`, `arch-review.png`, `arch-installed.png`, `arch-launch.png`, `arch-launch-desktop.png` (GTK), `arch-qt-launch-desktop.png` (Qt), `arch-removed.png`, plus `arch-source-*-m1.png` and `*-m3.png`.

M4 (Plasma Xorg) was not run under the owner's Plasma Xorg exception: current Plasma is Wayland-only. No other environment was skipped. X05 remains deferred to S23 by D15; the X07 waiver remains and accessibility is not signed.

**Isolation and host inventory.** The host is non-Arch: no host `pacman`, no host Arch package database and no host package changes. The disposable fixture repository is the `arch-fixture` branch at `b03ed8e`, with `clean/`, `mismatch/` and `bad/` layouts under `fixture/os/x86_64/`. Fixture signing key `7BBA66A7ED673763AEEFAB287E7EFA38038B86B6`; the deliberately wrong key is `9146420A054892F35DEF08443225B3BDBFC9091C`.

**Checks.** Default `cargo test --locked` **135 passed**; `cargo fmt --check`, clippy (default and `--features flatpak`), `npm run types:check`, `npm run check`, `npm run build`, the 8 Arch labs and the manager HTTP test pass. S12–S14 regressions were re-run: 7 `dnf`, 7 `apt_lab`, 4 `deb_ubuntu`, 2 `deb_lifecycle`, 1 `deb_offer` and 2 `guest_runtime` tests pass. No VM, container or manager-owned image remains.

**Hosted CI and S15 closure (2026-12-14).** Run `49160892204` on `990f9ca` passed Rust (default and Flatpak-feature clippy, Flatpak parser, feature-enabled desktop build) and Frontend. All S15-specific E15 cells and the recurring gate are accounted for: native `.PKGINFO`/format inspection for zst/xz/gz/bz2, exact full `epoch:pkgver-pkgrel` and `x86_64`/`any`, signed snapshot and detached package signatures, exact `pacman -S --print` transaction, coherent snapshot apply, changed-snapshot and mismatched-base blocks, conflict/replacement rejection, foreign architecture, truncated and mismatched `.PKGINFO`, AUR recipe separation, independent installed-database read-back, GTK/Qt/`any` windows, manager queue/review, X01 M1/M2/M3 with the Plasma Xorg exception, X02/X03 inherited substrate and recovery evidence, X05 deferred by D15, and X07 owner-waived. S16 is unblocked.

### S16-01 · AUR recipe source, acknowledged disposable build and Arch install

2026-12-14 · revision: `bea2846` · actor: builder agent · status: **verified; hosted CI `49172929504` success** · card: S16

**Recipe source, not a binary mirror.** `src/services/packages/aur.rs` adds a typed `aur`/`arch` source with a bounded HTTPS metadata index and pinned snapshot paths. The index is schema-checked, package bases/outputs/versions/architectures are validated, snapshot sizes and SHA-256 pins are mandatory, and every recipe is recorded with `recipe` trust. `catalog::visible_offers` excludes `provider = aur`, so no recipe can be auto-selected or installed as a binary offer; the new Recipes page is the only source of a manual recipe review. Metadata sync only fetches and publishes metadata; it never invokes `makepkg`, a hook, or a builder.

**Snapshot inspection.** A dropped or fetched snapshot is read through a bounded tar decoder under archive containment rules. The reader accepts only regular files/directories, rejects absolute/`..`/special paths, duplicate paths, oversized files and expansion beyond the bound. It parses `.SRCINFO` as data and never sources `PKGBUILD`. It records the package base, full `[epoch:]pkgver-pkgrel`, split outputs, architectures, runtime/build/check dependencies, install file, local SHA-256-pinned sources, every reviewed file (path, size, SHA-256, readable text) and a graph digest over the complete recipe. Remote/VCS sources, `SKIP`, generated `pkgver()`, unsupported helpers, undeclared files, invalid checksums and incomplete recipes are rejected. `desk-clock-aur` has two outputs (`desk-clock-aur`, `desk-clock-aur-extra`), so review requires an explicit output choice.

**Review and acknowledgement.** The operation plan carries `RecipePlan` into Activity with every file rendered in a bounded viewer, the split-output choice, maintainer/status, dependency sets, snapshot digest, graph digest and builder limits. The plan requires `reviewed_recipe`; confirmation without that acknowledgement leaves the operation at `awaiting_review`. Revalidation reloads the catalog or staged snapshot and rejects changed bytes with `recipe_changed`; a changed snapshot pin is `snapshot_changed`. A metadata cycle is `dependency_cycle`, an AUR-only dependency that is not already installed is reported as `unsupported_dependency` (no silent recursive builds), and an existing pacman name/architecture slot is `slot_in_use`.

**Disposable builder.** `localhost/aio-arch-builder:dev` is pinned at `sha256:6eff6d66053df100242fec79046c05053bedcf3d6da7b017597dd2095c130b76` and contains Arch `pacman/makepkg 7.1.0`, `base-devel`, `fakeroot` and `git`, with no GUI runtime. The builder runs as UID/GID 1000 with `--userns=keep-id`, `--network=none`, `--read-only`, a 64 MiB `/tmp` tmpfs, only the private recipe scratch volume, no host home, no display/XAUTHORITY/Wayland socket, no container-engine socket, `no-new-privileges`, no added capabilities, 512 MiB memory, one CPU and a 128-process limit. Dependencies are checked against the target Arch image (runtime) and the builder image (build/check) before execution; missing dependencies are rejected rather than silently provisioned. `makepkg --nodeps --cleanbuild --clean` runs only after the acknowledgement.

**Output validation and install.** The builder produces both split packages. The selected package must exist, its name/version/architecture must match the reviewed output and its dependency set must equal the reviewed runtime dependencies. The checked output is copied to a fresh private intake and handed to the S15 Arch installer as a new local package; the S15 plan/apply/observe/remove path is reused. The receipt records `origin.kind = recipe`, the output SHA-256 as the artifact pin, and the recipe graph digest in the guest locator. The installation origin JSON records recipe/snapshot digests, output digest, builder image/digest, wall-clock build duration and the cgroup `memory.peak` value. The builder is removed before publication and is never launched.

**Real lab.** `tests/aur.rs` (7 ignored tests) passes:
1. local snapshot inspection, split outputs, dependencies and readable files without executing anything; bad remote source and undeclared extra input rejected;
2. AUR metadata sync publishes recipes, no `aur` row appears in binary offers, and no builder exists after review;
3. catalog and dropped-snapshot graph digests match; the reviewed split output builds, installs, launches and is removed through the shared Arch guest path; both build time and peak memory are positive;
4. changed bytes, extra inputs, unpinned sources, dependency cycles, failed builds with cleanup and an existing pacman slot are rejected;
5. cancellation before execution leaves no builder and no install;
6. an interrupted builder is removed and publishes nothing;
7. the builder configuration has no desktop, host-home, engine-socket or added-capability access, and the expected memory/CPU/pids limits.

`tests/installations_http.rs` adds an ignored manager test that drops an AUR snapshot through `TauriFake`, reaches split-output choice, selects `desk-clock-aur`, reaches recipe review, confirms that a missing `reviewed_recipe` acknowledgement does not start the build, builds and installs after the acknowledgement, checks the recipe receipt and removes the image.

**Native X01 and journeys.** M2 (Plasma Wayland) ran the full AUR source form, catalog refresh, Recipes page, first recipe review followed by cancellation, split-output choice, recipe acknowledgement, build/install, GTK launch and removal. M1 (GNOME/Mutter Wayland) and M3 (GNOME/Mutter Xorg) ran the AUR source form in their real sessions. Screenshots: `target/e2e/s16/aur-source-review.png`, `aur-source-saved.png`, `aur-recipes.png`, `aur-recipe-review.png`, `aur-cancelled.png`, `aur-recipe-confirm.png`, `aur-installed.png`, `aur-launch.png`, `aur-launch-desktop.png`, `aur-removed.png`, plus `aur-source-*-m1.png` and `*-m3.png`.

M4 (Plasma Xorg) was not run under the owner's Plasma Xorg exception: current Plasma is Wayland-only. No other environment was skipped. X05 remains deferred to S23 by D15; the X07 waiver remains and accessibility is not signed.

**Isolation and host inventory.** The host is non-Arch and has no host Arch package database, builder image run or AUR package. The recipe fixture is the `aur-fixture-v3` branch at `a9b8214`, with `index.json` and `snapshots/`. The builder is a pinned disposable image and no builder/container/image remained after the labs. The AUR metadata is not an authenticated publisher signature; trust is `recipe` with a pinned snapshot digest and full manual review.

**Checks.** Default `cargo test --locked` **137 passed**; `cargo fmt --check`, clippy (default and `--features flatpak`), the Flatpak parser/build, `npm run types:check`, `npm run check`, `npm run build`, the 7 AUR labs and the AUR manager HTTP test pass. S15/S14 regressions were re-run: 8 `pacman` labs and 7 `dnf` labs pass. No VM, container or manager-owned image remains.

**Hosted CI and S16 closure (2026-12-14).** Run `49172929504` on `bea2846` passed Rust (default and Flatpak-feature clippy, Flatpak parser, feature-enabled desktop build) and Frontend. All S16-specific E16 cells and the recurring gate are accounted for: AUR is a recipe source and never a binary offer, metadata sync never builds, split-output selection and the full file/source/dependency graph digest are bound to `reviewed_recipe`, changed bytes/pins/extra inputs/VCS sources/cycles are rejected, the pinned disposable builder is unprivileged with no desktop/home/engine access and bounded resources, outputs are re-inspected against selected name/version/arch/dependencies, the S15 Arch installer is reused, recipe/output/build-time/peak-memory provenance is retained, cancellation/interruption/failed-build cleanup and pacman-slot collision pass, manager HTTP acknowledgement is enforced, native M1/M2/M3 evidence is recorded with the Plasma Xorg exception, X05 is deferred by D15, and X07 is owner-waived. S17 is unblocked.

### S17-01 · Alpine apk source, signed index and musl guest install

2026-12-14 · revision: `18fac97` · actor: builder agent · status: **verified; hosted CI `49249858730` success** · card: S17

**Pinned target.** The new `alpine-322-apk-test` profile pins Alpine **3.22.8**, `apk-tools 2.14.13`, branch `v3.22`, x86_64 musl, base `docker.io/library/alpine@sha256:9db2934886712d877c932e07249c75a59e6ca27adfbccc05261987a17bef2d63` and test image `localhost/aio-alpine-test:dev` at `sha256:b8e84c69129ef59f9c78c788145d5251881444f46144fda96a2e0062134d450c` (GTK 3, zenity, `py3-qt6`, Qt Wayland, mesa/mesa-gles and DejaVu fonts). The profile digest is `sha256:8015436519320fbf213eeedac2729aa18a4c9bfacd504cc16e102dffcd2141ff`; the target id is `alpine:3.22:x86_64` and the ownership slot is `apk\0<name>\0<arch>`.

**Native package and index format.** `src/services/packages/apk.rs` splits the concatenated gzip members of an `.apk` with a bounded decompressor, treats the first member as the signature tar, the second as the signed control stream (`.PKGINFO` and install scripts) and the remaining members as data. It verifies the RSA signature over the raw compressed control stream, checks `.PKGINFO` name/version/architecture against the filename, verifies the `datahash` sha256 over the data stream, records the index checksum (`Q1` SHA-1 or `Q2` SHA-256) over the control stream, lists files and picks the desktop entry/executable. An Alpine index is verified over every compressed byte after its signature member. Android ZIPs named `.apk`, malformed/truncated triplets, duplicate signatures, unsafe paths, special files and foreign architectures are rejected before apply; a musl package is never executed on the host.

**Typed source and trust.** `apk`/`alpine` sources accept a clean HTTPS mirror root, the pinned `v3.22` branch, `main` or `community`, x86_64 musl, and a pinned PEM RSA key (or the exact Alpine 3.22 profile key fingerprint). Normalization records endpoint/cache keys, the scoped repository line and key path; the source verifier fetches and verifies the signed `APKINDEX.tar.gz`, records its SHA-256 and publishes exact package versions, architecture, component, download/installed sizes, dependencies, conflicts and index checksums. Catalog sync never installs. Repository offers carry `signed_repository` and `signed_index`; a local package keeps `local_origin` trust.

**Exact plan and install.** `plan_apk_install` inspects the staged package, checks the expected digest and ABI, confirms the pinned runtime image, verifies the package RSA signature and index checksum when a source is bound, and uses the native `apk add --simulate` transaction to capture the exact install set. Any upgrade, downgrade, removal or non-install action stops the plan. Apply re-fetches and compares the signed index digest, re-runs the exact pinned transaction inside the rootless musl guest, then reads the installed `apk` database (`apk list --installed`, `apk info -L`, `apk info -W`) from a fresh image and compares the full version and architecture (a `noarch` payload is accepted only on the guest architecture). The receipt keeps the package identity `apk:<name>-<version>-<arch>`, artifact SHA-256, profile digest and source provenance; removal uses the shared guest image path and leaves the base/user data intact.

**Real lab.** `tests/apk.rs` (7 ignored tests) passes:
1. signed package parsing, `.PKGINFO`, scripts, datahash, desktop entry, checksum and signature key;
2. signed index verification, exact offers, checksums and package signature;
3. noarch/foreign-ABI, truncated package and Android ZIP distinctions;
4. local plan → apply → native database observation → receipt → removal;
5. signed repository source sync, exact offer selection, source/snapshot staleness and install/launch/remove;
6. wrong signing key, missing dependency, conflict (repository and local), foreign ABI and Android negatives through intake;
7. paired GTK, Qt and noarch images launched and removed independently.

`tests/installations_http.rs` adds an ignored manager test that drops a local `.apk` through `TauriFake`, reaches review with `operation.review.apk.targetId = alpine:3.22:x86_64`, confirms, installs, checks the receipt and removes the image.

**Native X01 and journeys.** M2 (Plasma Wayland) ran the full Alpine source form, catalog refresh, exact offer review, install, real GTK window and removal. M1 (GNOME/Mutter Wayland) and M3 (GNOME/Mutter Xorg) ran the source form in their real sessions. Screenshots: `target/e2e/s17/alpine-source-review.png`, `alpine-source-saved.png`, `alpine-catalog.png`, `alpine-review.png`, `alpine-installed.png`, `alpine-launch.png`, `alpine-launch-desktop.png`, `alpine-removed.png`, plus `alpine-source-*-m1.png` and `*-m3.png`. M4 (Plasma Xorg) was not run under the owner's Plasma Xorg exception; no other environment was skipped. X05 remains deferred to S23 by D15; X07 remains owner-waived and accessibility is not signed.

**Family extension checklist and cross-cutting finding.** The card reused the existing source editor, catalog generation swap, operation journal, Activity review, guest runner, receipt/library and image removal; no new web command route, manager progress page, parallel router or dependency solver was added. Alpine contributes one typed adapter/profile and its own `apk` transaction. The new cross-cutting fact recorded as D19 is that Alpine's index checksum and package signature cover the compressed control stream, not the whole `.apk`; `datahash` binds the data stream.

**Isolation and host inventory.** The host is glibc and non-Alpine; no Alpine package was installed or run on it. Lab containers run as the profile guest or root only inside the installer image, with no host package privilege. The fixture is the `alpine-fixture` branch at `8fbe6c120e1cebd68d4406c98885b1bc96d9bbf5` with `clean/`, `mismatch/` and `bad/`; fixture keys are generated per build and never become production trust. No VM, container, builder or manager-owned image remained after the run; the Alpine test image is the pinned lab fixture.

**Checks.** Default `cargo test --locked` **139 passed** (52 ignored labs); `cargo fmt --check`, default clippy and `--features flatpak` clippy, the Flatpak parser test/build, `npm run types:check`, `npm run check` and `npm run build` pass; the 7 `apk` labs and the Alpine manager HTTP test pass. The S14/S15 fixture labs were not rerun in this pass because their `/tmp` fixtures had been cleared; their adapters were not changed and the shared `Plan` serialization/default suite passes. Hosted CI run `49249858730` on `18fac97` passed Rust (default and Flatpak-feature clippy, Flatpak parser, feature-enabled desktop build) and Frontend. The S17 gate is closed: E17 local and signed-repository paths, musl guest, correct branch, native `apk` database, GTK/Qt launch, Android/incompatible/wrong-key rejection without tar fall-through, and no new UI or host package privilege are recorded above. X05 remains deferred by D15 and X07 remains owner-waived.

**S17 closure and CI (2026-12-14).** Run `49249858730` on `18fac97` passed. The S17 gate is closed: signed local and repository inputs resolve to exact apk versions, the index and package RSA signatures are verified with the pinned key, `apk` never runs on the host, native installed-database identity and file ownership are read from the musl guest, GTK/Qt/noarch derived images launch and are removed independently, and Android ZIP/`.apk`, malformed triplets, foreign ABI, wrong keys, changed pins, missing dependencies and conflicts stop before apply. No parallel router or dependency solver was required; Alpine is additive to the existing router and reuses the guest resolver. The S14/S15 fixture labs were not rerun because their `/tmp` fixtures had been cleared; their adapters were untouched and the shared plan/default suites pass. S17.a is unblocked.

### S17.a-01 · Void XBPS source, pinned repodata and glibc guest install

2026-12-14 · revision: `723e520` · actor: builder agent · status: **verified; hosted CI `49279456300` success** · card: S17.a

**Pinned target.** The new `void-rolling-xbps-test` profile pins Void **rolling**, glibc x86_64, `xbps 0.60.7`, base `ghcr.io/void-linux/void-glibc@sha256:7eb55c4f61cd20f71945769737252f65a9b247bbbd66d899e7080bac5326f243` and test image `localhost/aio-xbps-test:dev` at `sha256:00d9180d2edcc35eca50ea9df080d64691a1a5222dd42fb9a4dcce26c594d481` (GTK 3, zenity, PyQt6 GUI/widgets, Qt Wayland, DejaVu fonts and mesa). The profile digest is `sha256:ae144e43b1d419b1a458688ebf530e90a588a1cd8d097e038d312e34eb7cff99`; target id `void:rolling:x86_64`; ownership slot `xbps\0<name>\0<arch>`. The real current repodata snapshot digest is recorded in the profile; the fixture source pins its own reviewed snapshot explicitly.

**Native package and repository format.** `src/services/packages/xbps.rs` reads the zstd tar as bounded data, parses `props.plist` and `files.plist` as plists (never executing package content), and compares `pkgname`, `version`, full `pkgver`, architecture, installed size, dependencies, files, script presence and the native basename (`desk-clock-1.2_3.x86_64.xbps` → `desk-clock`, `1.2_3`, `x86_64`). A renamed file cannot override the embedded identity; non-zstd/unsupported codecs, malformed plists, unsafe paths and truncated packages are rejected. Source templates are not installed as binary packages.

**Source and trust.** `xbps`/`void` sources accept a clean HTTPS mirror root, a release channel, x86_64 glibc and an explicit 64-hex repodata SHA-256. The verifier compares the exact architecture repodata bytes, parses `index.plist` and `index-meta.plist`, and requires the advertised RSA key to match the pinned key by both SHA-256 and the native OpenSSH MD5 fingerprint used as the XBPS key filename. Catalog offers keep the release, exact `pkgver`, architecture, package SHA-256 and dependency/shlib facts together; no interactive key import occurs. Each remote package is fetched with its `.sig2` and verified with RSA/SHA-256 before apply.

**Local input and staging.** A local `.xbps` remains `local_origin`. The validated package is copied under its native basename into a private one-package repository and indexed with native `xbps-rindex` inside the disposable guest. A newer `_4` on the mirror never replaces a selected local `_3`; the local repository is never configured as a source and its bytes are not treated as a signed remote offer.

**Exact transaction and observation.** `plan_xbps_install` checks the staged digest, ABI and pinned runtime, verifies the package signature when a source is bound, retains the catalog offer snapshot digest, and uses native `xbps-install --dry-run` to capture install actions and dependency origins. Any update, removal, downgrade or reinstall stops the plan. Apply checks the source revision/offer generation and catalog snapshot, re-syncs inside the guest, compares the synced repodata SHA-256 with the reviewed snapshot, installs the exact pinned set, and reads the installed `xbps-query` database (`pkgver`, architecture, files, owner) from a fresh image. The receipt keeps `xbps:<name>-<version>-<arch>`, artifact SHA-256, profile digest and source provenance; removal uses the shared guest image path.

**Real lab.** `tests/xbps.rs` (7 ignored tests) passes:
1. signed package `props.plist`/`files.plist`, desktop entry, dependencies and script presence;
2. pinned repodata identity, offer checks and native `.sig2` verification (including a wrong key);
3. noarch/foreign-ABI, truncated package and renamed-package distinctions;
4. local plan → apply → native database observation → receipt → removal;
5. signed source sync, exact `_4` offer, local `_3` preservation, source/snapshot staleness and install/launch/remove;
6. wrong signer, missing dependency, conflict (remote and local), foreign ABI and disabled source negatives;
7. paired GTK, Qt and noarch images launched and removed independently; the remaining app is still observable and launchable.

`tests/installations_http.rs` adds an ignored manager test that drops a local `.xbps` through `TauriFake`, reaches `operation.review.xbps.targetId = void:rolling:x86_64`, confirms, installs, checks the receipt and removes the image. The F09 routing tests now expect the real XBPS provider to reject the deliberately invalid `clock.xbps` fixture as `invalid_package` instead of `provider_unavailable`.

**Native X01 and journeys.** M2 (Plasma Wayland) ran the full Void source form, catalog refresh, exact `_4` offer review, install, real GTK window and removal. M1 (GNOME/Mutter Wayland) and M3 (GNOME/Mutter Xorg) ran the source form in their real sessions. Screenshots: `target/e2e/s17a/void-source-review.png`, `void-source-saved.png`, `void-catalog.png`, `void-review.png`, `void-installed.png`, `void-launch.png`, `void-launch-desktop.png`, `void-removed.png`, plus `void-source-*-m1.png` and `*-m3.png`. M4 (Plasma Xorg) was not run under the owner's Plasma Xorg exception; no other environment was skipped. X05 remains deferred to S23 by D15; X07 remains owner-waived and accessibility is not signed.

**Family extension checklist.** The card reused the existing source editor, catalog generation swap, operation journal, Activity review, guest runner, receipt/library and image removal. No new web route, progress page, parallel router or dependency solver was added. XBPS contributes one typed adapter/profile and its own native transaction. The plan's `apk`/`xbps` payloads are boxed so the shared `Plan` remains small enough for the ordinary 2 MiB worker stack; the full plan still serializes and round-trips.

**Isolation and host inventory.** The host is not Void; no Void package was installed or run on it. Only the pinned glibc guest executes `xbps`; the hook marker appears only inside the installed image after confirmation. The fixture is the `xbps-fixture` branch at `23d1f5eb3fb30be039f5f6d11c404789b780ecc1` with `clean/` and `bad/`; keys are generated per build and pasted into review, never imported from a prompt. No VM, container, builder or manager-owned image remained after the run.

**Checks.** Default `cargo test --locked` **141 passed** (60 ignored labs); `cargo fmt --check`, default and `--features flatpak` clippy, the Flatpak parser/test/build, `npm run types:check`, `npm run check` and `npm run build` pass; the 7 `xbps` labs and the Void manager HTTP test pass. The S14/S15/S16 fixture labs were not rerun because their `/tmp` fixtures had been cleared; their adapters and plan payloads were unchanged except the additive boxed field. Hosted CI run `49279456300` on `723e520` passed Rust (default and Flatpak-feature clippy, Flatpak parser, feature-enabled desktop build) and Frontend. The S17.a gate is closed: local `_3` and signed remote `_4` both install, the pinned repodata/key/fingerprint and `.sig2` signatures are enforced, the guest native database and hook marker match, GTK/Qt/noarch launch and removal pass, and the negative cases stop before apply.

**S17.a closure and CI (2026-12-14).** Run `49279456300` on `723e520` passed. The S17.a gate is closed: a local older `.xbps` stays local while a newer signed `_4` is on the mirror; the signed offer installs only its exact pinned dependencies and checks the guest's synced repodata digest; `xbps-query` read-back, hook marker, GTK/Qt/noarch launch and independent removal pass. Changed signer, package signature, repodata, source revision, missing dependency, conflict and foreign ABI are rejected, and no interactive key import or host `xbps` path exists. The S14–S16 fixture labs were not rerun because their `/tmp` fixtures had been cleared; their adapters were untouched except the shared boxed plan payload. S17.b is unblocked.

### S17.b-01 · Slackware pkgtools release tree and single-package guest install

2026-12-14 · revision: `293a278` · actor: builder agent · status: **verified; hosted CI `49346824799` success** · card: S17.b

**Pinned target.** `slackware-150-pkgtools-test` pins Slackware **15.0** x86_64, base `docker.io/vbatts/slackware@sha256:93515a709cf6f12ca093f728b3716afad40b9ed92198feb439e939e6859e0df7`, test image `localhost/aio-slackware-test:dev` at `sha256:bc396200bd4e662c2f1334aba4153ce32eb2c7cde47b647664ab63c88a1940b4`, release tree `slackware64-15.0`, target `slackware:15.0:x86_64`, ownership slot `slackware\0<name>\0<arch>` and profile digest `sha256:0c2c0e87a14441ee0a998c610f93cca8e55db758e72389b9a9d05d025a8dbe3c`. The test image installs a curated 99-package GTK3/PyGObject/PyQt5/Qt5/fonts/X runtime set; `pkgtools` remains the only installer.

**Package identity.** `packages/slackware.rs` accepts only gzip `.tgz` or xz `.txz`, requires the reserved `install/slack-desc` and a system payload, splits the **last three** hyphens of the original basename into name, version, architecture and full build tag, and rejects a filename whose tuple disagrees with `slack-desc`, architecture or compression. `install/doinst.sh` and `install/douninst.sh` are recorded with digests as inert data; `install/slack-required` is parsed as declared prerequisites. The parser reads a bounded ELF `PT_INTERP` for an ELF executable without running it and records the desktop entry/command. A raw `.SlackBuild` tree or script-only input never routes to pkgtools.

**Source and trust.** `slackware`/`slackware` sources pin the release name, architecture, `CHECKSUMS.md5` SHA-256 and `PACKAGES.TXT` SHA-256. Sync verifies the detached `CHECKSUMS.md5.asc` with the pinned release key, maps signed checksums to exact package paths, and records the release tree, package tuple, location, size and MD5. A catalog offer is fetched only with its detached `.asc`; the plan re-verifies the package signature and exact tuple before any installer runs. A local package remains `local_origin` and has no publisher trust. No interactive key import or host package execution exists.

**Prerequisites and install.** `installpkg` has no solver: the plan requires the exact single package on the pinned base, checks declared `install/slack-required` names in the native package log, checks the static ELF interpreter and rejects any existing base file collision. The guest installer has no network, home or display access; only after confirmation does it run `installpkg` on the validated basename, allowing `install/doinst.sh` to execute inside the private guest. A fresh container then reads the package log (`/var/lib/pkgtools/packages/<tuple>`, legacy `/var/log/packages`), matches the owned file list, executable and desktop entry, and publishes the receipt with `slackware:<name>-<version>-<arch>-<build>`, artifact SHA-256, release and script digests. Removal uses the shared guest image path.

**Real lab.** `tests/slackware.rs` (7 ignored tests) passes:
1. reserved layout, tuple, hook digest, desktop entry and no-hook package;
2. noarch/foreign-ABI, bad description, script-only and compression distinctions;
3. local `.txz` plan → apply → native log observation → receipt → removal with the hook marker present only in the installed image;
4. signed release-tree sync, exact offer, signature verification and install/removal;
5. wrong signer, missing prerequisite, base-file collision, non-pinned release and changed tuple negatives;
6. paired `.tgz`/GTK, Qt and noarch images launched and removed independently, with the remaining app still installed;
7. a direct wrong-package-signature rejection.

`tests/installations_http.rs` adds an ignored manager test that drops a local `.txz` through `TauriFake`, reaches `operation.review.slackware.targetId = slackware:15.0:x86_64`, confirms, installs, checks the receipt and removes the image. The existing F09 routing test now expects the deliberately incomplete Slackware fixture to be `no_entrypoint` rather than `provider_unavailable`.

**Native X01 and journeys.** M2 (Plasma Wayland) ran the full Slackware source form, release-tree refresh, exact offer review, install and removal; the paired lab exercised real GTK3 and PyQt5 windows and independent removal. M1 (GNOME/Mutter Wayland) and M3 (GNOME/Mutter Xorg) ran the source form. Screenshots: `target/e2e/s17b/slack-source-review.png`, `slack-source-saved.png`, `slack-catalog.png`, `slack-review.png`, `slack-installed.png`, `slack-launch.png`, `slack-removed.png`, plus `slack-source-*-m1.png` and `*-m3.png`. M4 (Plasma Xorg) was not run under the owner's Plasma Xorg exception; no other environment was skipped. X05 remains deferred to S23 by D15; X07 remains owner-waived and accessibility is not signed.

**Family extension checklist.** The card reused the source editor, catalog generation swap, operation journal, Activity review, guest runner, receipt/library and image removal. No new web route, progress page, parallel router or dependency solver was added. Slackware is a single-package pkgtools adapter; the existing S07 portable `.tgz`/`.txz` path is unchanged and is not used as a fallback. The actual supported prerequisite set is the declared `install/slack-required` names, the static ELF interpreter and base files present in the pinned 15.0 image.

**Isolation and host inventory.** The host is not Slackware; no package was installed or run on it. Hooks execute only in the private installer. The fixture is the `slackware-fixture` branch at `958ad6b3c7b1a04818d0ae4459cfe9b2c3aea971` with `clean/`, `bad/` and pinned checksum files; keys are generated per build and pasted into review. No VM, container, builder or manager-owned image remained after the run.

**Checks.** Default `cargo test --locked` **143 passed** (68 ignored labs); `cargo fmt --check`, default and `--features flatpak` clippy, the Flatpak parser/test/build, `npm run types:check`, `npm run check` and `npm run build` pass; the 7 `slackware` labs and the Slackware manager HTTP test pass. The S14–S17.a fixture labs were not rerun because their `/tmp` fixtures had been cleared; their adapters and shared plan payloads were unchanged. Hosted CI run `49346824799` on `293a278` passed Rust (default and Flatpak-feature clippy, Flatpak parser, feature-enabled desktop build) and Frontend. The S17.b gate is closed: signed `.tgz`/`.txz` release offers and local packages install through guest pkgtools, hooks are inert until confirmation, native package-log/entry read-back and GTK/Qt launch pass, and wrong signer/tuple/release, missing prerequisite, base-file collision and script-only inputs stop before apply. Portable `.tgz`/`.txz` routing remains separate.

**S17.b closure and CI (2026-12-14).** Run `49346824799` on `293a278` passed. The gate is closed: the pinned Slackware 15.0 release tree and local `.tgz`/`.txz` packages resolve exact tuples, the detached tree/package signatures and checksums are verified, `install/doinst.sh` never runs in preview or on the host and only runs in the installed guest, the native package log matches the owned files/entry, and GTK3/PyQt5/noarch images launch and remove independently. No dependency solver, implicit install or portable fallback was added. The S14–S17.a fixture labs were not rerun because their `/tmp` fixtures had been cleared; their adapters were untouched except the shared boxed plan payload.

### S18-01 · Signed Popular directory, one-click add and local-edit precedence

2026-12-14 · revision: `7413e28` · actor: builder agent · status: **implemented and locally verified; hosted CI `49362287654` success; production publisher gate blocked** · card: S18

**Scope.** Added the `directory_state` migration, `sources.preset_digest`, `services/directory.rs`, `tests/directory.rs`, the typed `directory_sync` operation, `POST /directory-refreshes` and `POST /popular-repositories/{preset}/additions`. The Popular section in `Repositories/Index.tsx` shows sequence, key id, last check, expiry, eligibility, Add, Edit first, Update available and withdrawn/unsupported reasons. A stale visible list requests one client-side conditional refresh per checked timestamp; the refresh itself is a typed POST, never a mutating GET.

**Envelope and trust.** The directory uses the same small signed-envelope parser as portable indexes with the distinct `aio-pac/directory/v1` namespace. The release config is `AIO_DIRECTORY_URL`, `AIO_DIRECTORY_KEY_ID`, `AIO_DIRECTORY_PUBLIC_KEY`, optional next-root variables and a revoked-key list; the page cannot supply an endpoint. The verifier rejects duplicate JSON keys, wrong purpose, unknown or revoked roots, malformed UTF-8/structure, duplicate preset ids, count mismatch, future issue times, invalid or over-30-day validity, expired replacements, rollback sequences and equal sequences with changed bytes. `presetDigest` is SHA-256 over the canonical validated entry.

**Cache and add.** `directory_state` stores the highest accepted sequence, exact verified envelope, payload digest, key id, issued/expiry/checked times, ETag and last error. A failed refresh keeps the last-good list. A 304 updates `checked_at` and ETag only after the cached envelope re-verifies and never extends `expires_at`. One-click add sends only preset id, directory sequence and entry digest; the plan re-reads the cached envelope, expiry, compatibility and duplicate state, then auto-confirms the validated source add and schedules exactly one catalog sync. A duplicate endpoint with a different key is a trust conflict. `Edit first` is a normal local draft. Local edits set `locally_edited`; explicit preset updates are reviewed and refuse a form that differs from the published entry, and never replace a locally edited source.

**Tests.** `tests/directory.rs` has **19 passing tests**: ordering/digest stability, wrong purpose, unknown/revoked/next roots, duplicate ids and JSON keys, count mismatch, unsafe text, unknown fields, disabled active entries, invalid/expired windows, rollback, equal-sequence conflict, 304 expiry preservation, invalid-cache rejection, HTTP 500 last-good retention, verified refresh, unconfigured state, one-click idempotence and one scheduled sync, stale digest, duplicate endpoint, withdrawn flag/clear, local-edit precedence, explicit update, withdrawn/unsupported additions and the independent Python fixture. The default suite is **162 passed, 68 ignored**. `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `npm run types:check`, `npm run check` and `npm run build` pass.

**Independent publisher fixture.** `tests/fixtures/directory/build-fixture.py` emits signed sequences 10 and 11 plus negative envelopes; `verify-fixture.py` verifies them with Python `cryptography` only, and `tests/directory.rs` verifies the same files with the Rust client. The published lab fixture is commit `58139cfb8d65566a62d9fe3238fd7aba00ec44ef` on `directory-fixture`, key id `directory-fixture`, test public key `Bm9NfJVn7YBA/d9s3rssT6nawbx47+TPzVxdy3mrQxU=`. This is test material only.

**Desktop evidence.** M2 (Plasma Wayland) ran the full journey on the local fixture: empty state, refresh to sequence 10, one-click Add, local rename to `My Clock`, restart with sequence 11, local edits retained and no Update available, then a bad-signature refresh retaining sequence 11 with `Directory state: invalid signature`. M1 (GNOME/Mutter Wayland) and M3 (GNOME/Mutter Xorg) ran the same journey. Screenshots: `target/e2e/s18/directory-empty.png`, `directory-refreshed.png`, `directory-list.png`, `directory-added.png`, `directory-local-edit.png`, `directory-resized.png`, `directory-sequence-11.png`, `directory-last-good.png`, plus `*-m1.png` and `*-m3.png`. M4 (Plasma Xorg) was not run under the owner's Plasma Xorg exception.

**Blocking gate.** No owner-supplied production HTTPS endpoint, publisher identity, verification root or rotation procedure exists in the repository. Q8 therefore still blocks production acceptance. The local signed fixture, its pinned commit and the lab ETag/304 tests do not satisfy the real publish → fetch → add → edit → republish round trip against the release publisher. S18 is not closed and S19 must not start until that publisher exists.

**CI.** Hosted run `49362287654` on `7413e28` passed the Rust (default and Flatpak-feature clippy, Flatpak parser, feature-enabled desktop build) and Frontend jobs. Docs-only closure `49363132177` on `18a7fdf` also passed.

**Other limits.** X05 remains deferred to S23 by D15; X07 remains owner-waived and accessibility is not claimed. X06 is covered by the fresh migration and the existing recovery suite; a prior-release upgrade rehearsal remains S22. No VM, container, builder or manager-owned image remained after the runs.

### Phase 2 planning extension

2026-12-15 · baseline inspected at `39f2b7a` with the expanded product brief in the working tree · **documentation only; S27–S36 planned** · [R28–R34](01-requirements.md#phase-2-traceability), [D23–D27](02-architecture.md#phase-2-proposals).

- Added [update](16-updates.md), [advisory](17-advisories.md), [CLI](18-cli.md) and [Open With](19-open-with.md) contracts; [ordered cards](README.md#phase-2), paired [scenarios](13-scenarios.md#e27), fixtures F11–F13 and candidate checks. No application, provider, desktop or release verification is claimed by this entry.
- S18/Q8 remains the current publisher gate; S19–S23 retain their prerequisites. At verified S23 record the single next track. Snap keeps Q11 and E24–E26; a future S32 requires its own advisory publisher and authority inputs (Q13).
- Documentation checks: all 18 Phase 2 cards resolve to a matching gated acceptance scenario, new local links and anchors resolve, and `git diff --check` passes.

### S18-02 · Owner decision: defer Popular to the final card

2026-12-15 · actor: owner decision recorded by builder agent · status: **S18 deferred; R18 excluded from the current and Phase 2 release scopes** · card: S18

The owner chose **Option 1** for the eventual publisher: the project owner will operate the production publisher, using a release-hosted signed list and a private key kept in release signing custody, not in the repository. S18 is moved to the final card after S36. The client implementation, migration and lab fixture remain in the tree but are unconfigured by default (`AIO_DIRECTORY_URL` absent), so the Popular section shows an explicit unconfigured state and manual source setup remains the supported path.

S19–S23 proceed with manually configured sources. S23 and S36 must record R18 as deferred and must not claim the Popular directory. When S18 resumes, it must re-run E18 against the real publisher and pass its own gate before any release claims R18. This decision does not alter the package adapters, catalog, search or install paths.

No code was removed. The S18 implementation remains [S18-01](evidence.md#s18-01--signed-popular-directory-one-click-add-and-local-edit-precedence).

### S19-01 · Reviewed cross-source grouping and exact-source disclosure

2026-12-15 · revision: `aa2993b` · actor: builder agent · status: **implemented and locally verified; hosted CI `49385630373` success** · card: S19

**Scope.** Added `services/catalog_identity.rs`, the `offers` group projection and `catalog_state.identity_version`, SQL grouping before pagination, source filters, a simple local name/native-id query, `show_sources` expansion, exact per-source actions, in-app offer drag and installed-copy associations. The Discover page now shows one reviewed group per canonical app; it does not read `directory_state` or require the deferred Popular publisher.

**Identity.** Registry version 1 keys on the pinned source endpoint key, profile, native id, native channel and architecture. Reviewed Debian/Ubuntu stable pairs share `H("group-v1", canonicalId, edition, arch, groupChannel)`; a separate group channel lets `trixie` and `noble` share a stable group while beta channels and foreign architectures remain single-source. Unproven offers keep `H("single-v1", sourceKey, profile, provider, nativeId, arch, channel)`. A custom source that copies the display name or native id cannot join the group. The registry contains the fixture `desk-clock` pair and the real Debian/Ubuntu `gedit` pair (Debian trixie main `48.1-4`, Ubuntu noble universe `46.2-2`; official endpoint keys `c6dc152…` and `e18530b…`).

**Projection.** `apply_*_sync` stores `group_name`, `group_summary`, `canonical_id`, `edition`, `release_line`, `auto_allowed` and `group_registry_version` on each offer. `visible_groups` groups in SQL before the page limit, joins only the current page’s exact offers and installed rows, and rebuilds in bounded batches when `catalog_state.identity_version` is older than the registry. A stale `catalog_revision` resets to page 1 with a notice. Disabling or retiring a source removes its offers from active reads but leaves `installations` untouched.

**Tests.** `tests/catalog_identity.rs` has **7 passing tests**: fixture and official pair keys, same-name custom source separation, beta/foreign-architecture separation, versioned idempotent rebuild, installed association survival across disable/retire, query/source-filter projection, and an old exact offer failing after its source is disabled without switching to the other copy. `tests/catalog.rs` still passes the exact install plan. The ignored `debian_and_ubuntu_fixture_offers_group_into_one_desktop_app` synced both real fixture branches and passed; the ignored S13 install test `two_sources_publish_one_name_and_ubuntu_installs_while_debian_stays_usable` also passed in **73.55 s**, proving the fixture pair is user-installable. Default suite: **169 passed, 69 ignored**. `cargo fmt --check`, clippy, frontend types/lint/build pass.

**Desktop evidence.** M2 (Plasma Wayland) ran the full grouping journey: add Debian and Ubuntu fixture sources, sync both, see one `Desk Clock` group with two sources, expand to exact Debian/Ubuntu offers, search, filter by Debian, clear, drag the Debian offer to an exact review, cancel, and use the Ubuntu button to an exact review, cancel. M1 (GNOME/Mutter Wayland) and M3 (GNOME/Mutter Xorg) ran the grouping, expansion, query and source-filter portion. Their guest image set lacks the Debian/Ubuntu test images, so the exact APT review was not run there; the exact drag/button path was verified on M2. Screenshots: `target/e2e/s19/catalog-grouped.png`, `catalog-expanded.png`, `catalog-query.png`, `catalog-source-filter.png`, `catalog-drag-review.png`, `catalog-exact-review.png`, `catalog-resized.png`, plus `*-m1.png` and `*-m3.png`. M4 was not run under the Plasma Xorg exception.

**Limits.** S19 uses manually configured sources; the deferred S18 Popular publisher is not involved. X05 remains deferred to S23 by D15; X07 remains owner-waived and accessibility is not claimed. Hosted CI run `49385630373` on `aa2993b` passed the Frontend and Rust jobs (formatting, clippy, tests, Flatpak-feature checks and feature-enabled desktop build).

### S20-01 · Local fuzzy search, bounded index and search interaction

2026-12-15 · revision: `5607bb3` · actor: builder agent · status: **implemented and locally verified; hosted CI `49408880538` success** · card: S20 · R05, R19, R20, R24 · E20, X01, X02, X04 offline, X05, X07 owner-waived, X08

**Scope.** Added `services/search.rs`, the compact indexed search path in `services/catalog.rs` behind the per-application `SearchIndexState`, `components/SearchBox.tsx`, `components/AppIcon.tsx`, `lib/catalog.ts`, and `tests/search.rs` with the reproducible seeded F06 fixture in `tests/fixtures/search/seed.py` plus native `tests/e2e/search_journey.py` and `tests/e2e/search_budget.py`. Search consumes active grouped `offers` and never contacts a source, reads `directory_state`, or requires the deferred Popular publisher. No projection migration or persistent search table was added.

**Algorithm.** Names and queries normalize with Unicode NFKC, Unicode lowercase, trimmed collapsed whitespace and a split-word form while retaining literal punctuation and non-Latin text (`C++`, `a.b`, `音乐播放器`, composed/decomposed `café`). Queries cap at 128 Unicode scalars and 8 non-empty tokens; verified aliases cap at 8 per group. Scoring implements the whole-name/id 1000, exact alias 950, token word 900, prefix 800, substring 700, one-edit typo 600, and bounded subsequence 500−10/skip rules with 0/10/20 field penalties. Every token must match; mean is integer-floored; ties use exact whole name, normalized display name, then `appKey`. The compact arena-backed immutable index stores only appKey, display name/summary, bounded normalized forms/words and source-offer counts; it is rebuilt from active offers in 500-row async batches when `catalog_state.revision` or `NORMALIZATION_VERSION` changes, swaps once, and calls `malloc_trim(0)` on glibc to return disposable build maps. Empty queries keep the stable normalized alphabetical page order; scoring/filtering happen before pagination and exact offers/installed associations are joined only for the current page. Source filters include disabled sources with `reasonCode`; an unavailable/disabled selected source returns empty results with a notice, and a stale `catalog_revision` resets to page 1 with a notice.

**Dependency.** Added `unicode-normalization 0.1.26` (`MIT OR Apache-2.0 AND Unicode-3.0`) purely for NFKC; it adds no new transitive dependency whose package was not already in `Cargo.lock` (depends on existing `tinyvec`). No search engine, daemon, trigram library or network path was added.

**UI and accessibility.** `SearchBox` is a controlled text input with `inputMode="search"` and 150 ms composition-aware debounce, cancels an in-flight visit on new input, guards stale callbacks by request sequence, replaces history while typing, pushes history on explicit Search, focuses/selects on `Ctrl+F`, clears on Escape when no dialog is open, and shows a live **Searching…** status plus no-match/empty/clear controls. Source chips expose disabled-source reasons and only enabled sources are actionable. The results region carries `aria-busy`, stable query/source/page data attributes, and the local fallback icon uses an empty alternative. Repository icon URLs are rendered through `AppIcon` with an error fallback; all current rows use the local fallback glyph (30/30 on the native page).

**Automated checks.** `cargo test --locked --test search` has **7 passing tests** (`normalization_and_query_caps_preserve_unicode_and_punctuation`, `ranking_vectors_match_the_specified_order_and_scores`, `aliases_ids_punctuation_short_queries_repeats_and_non_latin_are_bounded`, `catalog_ranking_uses_name_alias_and_id_with_stable_group_order`, `pagination_filters_invalid_input_and_revision_restart_are_coherent`, `cached_index_rebuilds_once_per_catalog_revision`, `search_route_accepts_lenient_filters_and_returns_page_props`) plus the ignored `search_budget_100k`. `cargo test --locked` default suite: **176 passed, 70 ignored**. `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `npm run types:check`, `npm run check`, `npm run build`, Flatpak-feature clippy/parser test/feature-enabled desktop build all pass.

**X05 / budgets.** Release fixture `cargo test --locked --release --test search search_budget_100k -- --ignored --nocapture` seeded 50,000 groups / 100,000 offers in two sources and measured `groups=50,000`, `offers=100,000`, `queries=500`, `cold_build_ms=846`, `p50_ms=24.71`, `p95_ms=49.48`. Backend tests include exact, typo (`clcok`, `clok`, `gmp`, `Aplication`, etc.) and non-Latin/CJK queries over 500 deterministic warm searches; p95 is below the 100 ms backend gate. Native release `tests/e2e/search_budget.py` measured empty **344,628 kB** median (12 samples; desktop 155,492, WebKit web 152,258, network 36,878), first native load **2.44 s**, steady loaded **371,312 kB** median (4 samples; desktop 174,612, web 160,208, network 36,414) = **26.06 MiB** extra, 500 typed searches **p50 210.50 ms / p95 231.00 ms** (min 169 / max 252 ms), post-series loaded **400,983 kB** median (12 samples; desktop 178,028, web 186,513, network 36,442) = **55.03 MiB** extra; both steady loaded and post-500-search deltas are below the 64 MiB gate. Release desktop binary **75,774,296 → 75,923,176 B (+148,880)** vs S19; compressed JS+CSS assets **129,819 → 131,262 B (+1,443; raw 477,900 → 482,605 B +4,705)** using the same sorted concatenated gzip method. The absolute 220 MiB idle aim remains deferred to S23 by D15 and is not claimed.

**Native evidence.** The seeded fixture journey ran against the native window on **M2 (Plasma Wayland, release binary, inside `unshare -rn` with only loopback up)** and on **M1 (GNOME/Mutter Wayland)** and **M3 (GNOME/Mutter Xorg)** VM guests. Each journey verified fresh 50,000-group browse, ` CLOCK ` exact/word/prefix order, `clcok`/`clok`/`gmp`/short-query typo boundaries, `c++`, composed/decomposed `café`, `paint qt`, alias/ID (`gedit`, `org.gnome.gedit`), non-Latin/CJK, repeated tokens, no-match/clear, `Ctrl+F` focus/select, Escape clear, IME composition deferral, loading state and delayed-old-response suppression, source toggle with query/Back preservation, page boundary, active generation replacement mid-paging with page-1 notice and new group visibility, and disabled-source reason; icon fallback counts were 30/30. Screenshots: `target/e2e/s20/search-home.png`, `search-clock.png`, `search-typo.png`, `search-multitoken.png`, `search-nonlatin.png`, `search-nomatch.png`, `search-ime.png`, `search-source-filter.png`, `search-page2.png`, `search-revision-notice.png`, `search-disabled-source.png`, `search-empty.png`, `search-loaded.png`, plus `m1-*.png` and `m3-*.png`. M4 was not run under the Plasma Xorg exception; no other environment was skipped.

**Limits.** X07 accessibility/Orca/zoom/contrast remains owner-waived and is not claimed; keyboard focus/selection, Escape, IME and machine-visible states were exercised. Repository icon ingestion/`GET /icons` remains the S09 open cell, so actual icon bytes/fallback-on-malformed-icon are not claimed; the local fallback glyph and URL error fallback are present. X02 is unchanged (no persistent search state); X04 offline search was exercised inside the isolated network namespace. Hosted CI run `49408880538` on `5607bb3` passed the Frontend and Rust jobs (formatting, clippy, tests, Flatpak-feature checks and feature-enabled desktop build).

### S21-01 · Current-network default selection and pinned manual override

2026-12-15 · revision: `4511ec4` · actor: builder agent · status: **verified; hosted CI `49420213789` success** · card: S21 · R20, R21 · E21, X01, X02, X04 offline, X05, X07 owner-waived, X08

**Scope.** Added `services/selection.rs`, registry version 2 with one fixed test-only portable pair in `services/catalog_identity.rs`, the `policy=auto` branch and mixed/stale/metered rejection in `http/handlers/install_plans.rs`, `Plan`/`Review` selection evidence and pre-apply recheck in `services/operations.rs`, the default **Install** button and busy label in `Catalog/Index.tsx`, the **Source selection** review section in `Activity/Show.tsx`, `SelectionEvidence` in `Intent`/plan JSON, `Manager.connection`, 19 tests in `tests/selection.rs`, and the F07 fixture/e2e scripts `tests/fixtures/network/{build-fixture.py,seed_selection.py}`, `tests/e2e/selection_live.py`. No new dependency, schema table or migration was introduced.

**Eligibility and measurement.** `load_candidates` re-reads the current app group and rejects disabled/revoked sources, stale generations, unmanaged/unverified sources, non-reviewed identity/auto flag, changed registry key fingerprint, installed conflicts, AUR/system-scope offers, unsupported providers/profiles, mismatched target revisions, invalid pin/origin and unavailable guest profiles with reason codes before any probe. Approved origins are derived only from the source base URL plus the artifact path and must remain HTTPS on the same host/port/path prefix. `HttpProbeTransport` sends `Range: bytes=0-65535`, streams at most 64 KiB, rejects redirects/captive HTML/non-2xx/short bodies, requires at least 16 KiB meaningful payload, and measures first-byte latency and throughput with a monotonic timer. `choose` bounds actions to 6 origins, 3 concurrent probes via `laravel::task::map`, 1.2 s per probe and 2.5 s overall via `laravel::task::timeout`; it uses an in-memory monotonic cache of up to 3 samples/30 s keyed by origin/network epoch/catalog revision, invalidates on errors and uses fresh action epochs in production because no reliable connection-change detector exists. The pure engine implements the full transfer formula, equal-data comparison for unknown sizes with one origin per candidate, zero-cost complete cache, `max(50 ms, 5%)` tie window, fewer-known-bytes then stable provider/profile/source/offer tie order, offline cached-only behavior, metered/measurement-disabled manual choice, ambiguity/manual choice and deadline failure without fabricated winners.

**Persistence, recheck and UI.** Chosen exact identity, measurement time, candidate/eligible counts, candidate reason codes/estimates, origin count, probe bytes, cache/recent flag, comparison mode, explanation and reason code are frozen in the plan JSON/digest; no URLs, raw bodies or network identifiers are stored. `install_plans::store` accepts only `{request_key, app_key, policy:"auto", catalog_revision}`, rejects mixed exact/auto fields and stale revision/installed conflicts, rechecks the exact offer/source/pin before apply (`selection_stale` on change, no provider switch), and expires with the normal 15-minute review. Approved group rows show **Install** with **Comparing available sources…** while measuring; exact source buttons/drag remain manual overrides and do not probe; the review page shows the chosen source, explanation, comparison, measurement details, candidate list and manual override note.

**Automated checks.** `cargo test --locked --test selection` has **19 passing tests**: all worked vectors, network reversal/epoch invalidation, base cost/cached base, missing/zero bytes, fully cached/offline, shared origin, cache age/error invalidation, invalid throughput, metered disabled, ambiguity, seven-origin limit, deadline, stable identity tie, exact no-probe handler path, mixed/stale/metered rejection, disabled/unapproved/revoked alternatives, missing-size equal-data explanation, auto plan evidence/apply/receipt, changed-source pre-apply failure and expired-review fresh evidence. `cargo test --locked` default suite: **195 passed, 70 ignored**. `cargo fmt --check`, default/Flatpak-feature clippy, Flatpak parser test, feature-enabled desktop build, frontend types/lint/build and desktop smoke pass. Hosted CI run `49420213789` on `4511ec4` passed the Frontend and Rust jobs (formatting, clippy, tests, Flatpak-feature checks and feature-enabled desktop build).

**Controlled live F07 evidence.** F07 uses two loopback HTTPS origins (test-only CA injected through `SSL_CERT_FILE`; production trust was not weakened) serving a 131,990-byte portable tar with mutable latency/throughput/Range/captive/outage controls. On **M2 (Plasma Wayland, release binary, inside `unshare -rn` with only loopback)** the native journey verified outage → `Connection required: no verified source is reachable.`, captive A + reachable B → `No reliable comparison—choose a source.`, then A fast/B slow: both origins contacted (fresh Range probes; **131,072 probe bytes** total), A selected with **Lowest estimated download time.**, busy label observed, wall **1.44 s**, ignored-Range server capped by the client, review cancelled. After reversing speeds (fresh epoch): A and B both re-probed, **131,072 probe bytes**, B selected, wall **1.41 s**; B's full artifact downloaded, review showed the same explanation, confirmed install succeeded with installation/receipt source key `b…`, provider `tar`, tar fixture staged SHA-256 `770c497…` and executable `apps/<key>/payload/AppRun`; UI removal removed the app directory and marked the row removed. Exact manual **Install from Origin B** while A was faster produced zero new probe requests (server probe counts unchanged), pinned B's full artifact, installed B and removed it. Source filter toggle changed the group to 1 source and back to 2; focusing the default Install button and sending WebDriver Enter opened the measured review and cancel worked. Final server counters: Origin A requests 7 / Range probes 3 / full artifacts 2 / 468,780 bytes; Origin B requests 7 / Range probes 4 / full artifacts 2 / 526,124 bytes. The same journey passed on **M1 (GNOME/Mutter Wayland)** and **M3 (GNOME/Mutter Xorg)** guests (debug build). Screenshots: `target/e2e/s21/selection-discover.png`, `selection-review-a.png`, `selection-review-b.png`, `selection-installed.png`, `selection-removed.png`, `selection-manual-review.png`, `selection-manual-removed.png`, `selection-source-filter.png`, `selection-keyboard-review.png`, plus `m1-*.png` and `m3-*.png`. M4 was not run under the Plasma Xorg exception.

**X05 / budget.** No crate dependency added. Release desktop **75,923,176 → 76,686,872 B (+763,696)** vs S20; compressed JS+CSS **131,262 → 131,890 B (+628; raw 482,605 → 485,652 B +3,047)** with the same sorted-concatenated gzip method. Selection adds no background/polling work and probes only on an automatic Install click (0 probes on search/render/exact manual action); full idle PSS was not re-run for this interactive-only change. The absolute 220 MiB aim remains deferred to S23 by D15 and is not claimed.

**Limits.** X07 accessibility/Orca/zoom/contrast remains owner-waived and is not claimed; keyboard focus+Enter, Escape/cancel and focus/source behavior were exercised. Production intentionally takes fresh probes per action rather than relying on uncertain network-change detection; cache reuse/invalidation is covered by the seam tests. The test CA/server key and fixture tar are test-only fixture material. S18 remains deferred to the final card after S36. The S21 gate is closed: E21 vectors, controlled live reversed F07 origins, disabled/revoked/unsigned alternatives, shared origin/cached base, ignored Range, missing size, captive/outage, metered, ties, seven-origin/deadline bounds, expired review and pinned slower manual install/remove are covered.

### S22-01 · Installable candidate, packaged runtime and restore rehearsal

2026-12-15 · revision: `fc42d3f` (candidate build) · actor: builder agent · status: **verified; hosted CI `49437227178` success** · card: S22 · R15, R16, R24 · E22, X01–X08 candidate cells, X05 deferred by D15, X07 owner-waived, X08

**Scope.** Added `src/services/runtime.rs` (canonical resource-base resolution from the executable before Laravel boot and filtered production environment), production wiring and `--version`/persistent key handling in `src/bin/desktop.rs`, 0700 storage directory creation in the vendored launcher, the optional Podman guest-runtime display in `services/packages/guest.rs` and `Repositories/Index`, the nine-migration schema guard and incomplete-backup cleanup in `services/library.rs`, verified restore/reconciliation in `services/recovery.rs`, packaging scripts/templates/public candidate key under `packaging/`, 5 runtime tests in `tests/packaging.rs`, 8 migration/recovery tests in `tests/upgrade.rs`, frozen fixtures under `tests/fixtures/upgrade/`, and `tests/e2e/packaged_lifecycle.py`. `Cargo.toml` links bzip2/xz statically for cross-distro soname independence; version `0.1.0` is aligned in `Cargo.toml`, `Cargo.lock` and `tauri.conf.json`. No schema migration, database table or dependency addition was introduced. `package` metadata validation is added to CI.

**Candidate build and signatures.** Clean revision `fc42d3f` with source-date epoch `1797296543`, Rust/Cargo `1.100.1`, Node `v26.15.0`, npm `11.21.3`, target `x86_64-unknown-linux-gnu`, release profile with `flatpak` feature. Unstripped desktop `77,187,536 B`; stripped installed binary `54,923,120 B` sha256 `5a31f271b2af948466e676b9f520837fef646395634eae3afd3566c1addb0793`; 16 generated JS/CSS assets `491,186 B`, manifest sha256 `00478a54443f5d5b458dc3c6b11cb57b2b1a62706d6e19aea4ad2674059cdb17`. Final artifacts in `dist/` (ignored by git; hashes recorded here for S23):

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| `aio-pac-manager_0.1.0-1_amd64.deb` | 14,334,872 | `966d1dae22c578b2781c6278aa98acc7af8fca2372849bbe0092344417538768` |
| `aio-pac-manager-0.1.0-1.fc43.x86_64.rpm` | 15,432,107 | `d5984b41de421bdd624160a08ad87d6f019cd87f58a123cf03b0fd0d3e2dc1b9` |
| `aio-pac-manager-0.1.0-1-x86_64.pkg.tar.zst` | 20,105,950 | `d7b61cae01dc05505078a9d5e96bc85998c7d8c2da530cf52cbe59c062e38bfe` |
| `SBOM.cdx.json` (981 components) | 478,526 | `ce7d6cf6e0c971016d80c8060ba9efee6a4ab95333f45bb4ca54d2a7f6e8a20c` |
| `provenance.json` | 2,137 | `1441803bb65aae33b01d6771731495c82aec45e63f0e5c29458c704788de4208` |
| `RELEASE-NOTES.md` | 7,081 | `bc387bfe178b36edeaa060ef2982a4681a1e594bfc500eeb64e3b4793420365c` |

Detached OpenPGP signatures cover every artifact, the SBOM, provenance, release notes and `SHA256SUMS`; all were verified with `gpgv` using public key `packaging/candidate-release-public.asc`, fingerprint `47EE9E07C183E1BFFAF57979FBE09D7D6B14F7E1` (candidate rehearsal signer; production key custody/channel ownership remains the S23 release handoff). `sha256sum -c SHA256SUMS` passed inside the clean VM for all six payloads. The package embeds `build-info.json`, `sbom.cdx.json`, read-only release notes/license, desktop entry, 64px icon and metainfo; `desktop-file-validate` and `appstreamcli validate --no-net` pass (two infos only).

**Runtime layout and isolation.** Packages install `/usr/lib/aio-pac-manager/aio-pac-manager`, sibling immutable `public/build`, `public/favicon.ico`, `resources/views`, and `/usr/bin/aio-pac-manager -> ../lib/aio-pac-manager/aio-pac-manager`. `resolve_resource_base` finds the resource tree canonically from `current_exe`, including through the symlink and from repository `target/<profile>/desktop`. The desktop shell uses `replace_env` with a filtered environment that drops every `TAURI_*` key and ignores `.env`, forces `APP_ENV=production`, `APP_DEBUG=false`, explicit `APP_BASE_PATH`, persisted `.app_key` (0600), stderr logging, cookie sessions, memory cache and sync queue, and routes configured log/session paths under the per-user XDG data root. In a clean VM with malicious `.env` (`TAURI_DEV_URL`, `TAURI_OPEN_DEVTOOLS`, `APP_DEBUG=true`, `APP_BASE_PATH=/tmp/aio-evil-base`, attacker `APP_KEY`) in an unrelated cwd, offline smoke and normal launch rendered Applications/Installed/Repositories/Activity while `/tmp/aio-evil-base` was never created. Menu activation via `gtk-launch com.kp.aiopacmanager` launched `/usr/lib/aio-pac-manager/aio-pac-manager` with cwd `/tmp/aio-evil-cwd`. First run created the database, 0700 manager/storage/apps/backups directories and 0600 `.app_key`; package runtime files are root-owned and non-writable.

**Automated checks.** `cargo test --locked` **208 passed, 70 ignored**; `cargo fmt --check`, default and `--features flatpak` clippy, and `cargo test --locked --features flatpak --test flatpak` pass. `tests/packaging.rs` covers installed/symlinked and repository resource layouts, missing-resource failures, production env filtering and guest runtime metadata. `tests/upgrade.rs` covers the frozen S00 starter DB (3 migrations) migrating to all 9 with a verified schema-3 backup and retained starter rows, the frozen `0.1.0` fixture (10 installations across every backend profile, active/retired sources, removed copy, unresolved operation, preserved document) keeping row/receipt digests, newer-schema refusal without mutation, corrupted DB and unavailable backup disk leaving no partial record, incomplete backup cleanup, an injected conflicting migration rolling back all transaction changes and recording no migration row, verified restore/displaced DB retention/untracked copy preservation/missing and changed copy `needs_repair` marking/unresolved operation reporting, writer-lock requirement and tampered-backup rejection. `npm run types:check`, `npm run check` and `npm run build` pass. Hosted CI run `49437227178` on `6160498` passed the Frontend and Rust jobs (formatting, clippy, tests, Flatpak-feature checks, feature-enabled desktop build and packaging metadata validation).

**Clean-host and package evidence.** The final `.deb` was installed in a cleaned Ubuntu 24.04.5 GNOME VM overlay (removed checkout, Rust/Cargo, Rustup, Node/npm, caches, prior fixture/state; no `.env` or dev asset server) with `apt-get install`; `dpkg-query` reported `0.1.0-1 install ok installed`, `aio-pac-manager --version` printed `AIO PAC Manager 0.1.0`, `dpkg-deb` metadata declared WebKitGTK 4.1/GTK3/Soup3/libflatpak/Flatpak/xdg-utils and `Recommends: podman`, and both metadata validators passed. Packaged lifecycle ran the full F07 controlled-origin install/receipt/Open launch/Check exact/removal flow on **M1 (GNOME/Mutter Wayland)** (final artifact, temp XDG root, key `29813d90…`) and **M3 (GNOME/Mutter Xorg)** (final artifact, temp XDG root, key `b8bf925c…`). On M1 the final package also passed offline `unshare -n` desktop smoke with malicious `.env`, menu launch, then clean `dpkg -r` (binary/resources/menu entry removed; user data, app copy, manifest and exported launcher retained), `apt-get install` reinstall (`0.1.0-1`), and retention lifecycle (`Check` exact, launch retained copy, remove; key `ba45047b…`). On **M2 (host Plasma Wayland)** the final staged package root passed offline `unshare -rn` desktop smoke from the malicious cwd; screenshots are in `target/e2e/s22/` (`m1-*`, `m2-*`, `m3-*`). M4 was not run under the existing Plasma Xorg exception; X07 accessibility remains owner-waived and X05 absolute idle remains deferred to S23 by D15.

**Distribution package variants.** The Arch package was installed with dependencies in a clean Arch rolling container, reporting `aio-pac-manager 0.1.0-1`, `--version`, `pacman -Qk` 47 files/0 missing, and expected symlink/layout. The Fedora 43 RPM was built in the Fedora container from the same root tarball; in a clean Fedora 43 container, `dnf install --setopt=install_weak_deps=False` installed `aio-pac-manager-0.1.0-1.fc43.x86_64` with its dependencies, `rpm -q`, `aio-pac-manager --version`, `rpm -V`, `desktop-file-validate`, symlink/resource presence and `appstreamcli validate --no-net` all passed. The RPM and Arch full desktop journeys were not claimed in this pass; the full packaged desktop lifecycle was exercised on Ubuntu 24.04 M1/M3 and host M2 as above. Optional Podman runtime visibility (eight profiles, version ranges and base download sizes) was verified in the native Repositories screenshot and `tests/packaging.rs`.

**Recovery / upgrade drill.** First-release version `0.1.0` has no published N−1; the frozen starter and `0.1.0` candidate fixtures are the exercised prior states. Forward migration is transactional (failed conflicting migration rolls back partial columns and rows); a newer database is refused before a backup is written; restore requires stopped writers, verifies checksum/integrity/schema, retains the displaced DB and sidecars, marks missing/changed manifests as `needs_repair` without deleting copies, leaves post-backup/untracked copies untouched and reports unresolved operations. Rehearsal time on the fixture suite is sub-second (8 tests in 0.19 s); no external provider inventory is altered by restore.

**X05 / budget.** Final package compressed size is 14.3 MB (Debian), 15.4 MB (Fedora), 20.1 MB (Arch) for 53.3 MiB installed root (`55,926,361 B` measured root before packaging; dpkg Installed-Size `54,616 KiB`); compressed JS+CSS `132,218 B` (raw `486,768 B`) vs S21 `131,890 B` (+328 B; raw +1,116 B). Release unstripped length `77,187,536 B` vs S21 `76,686,872 B` (+500,664 B) now includes the linked `flatpak` feature and static bzip2/xz; stripped candidate is `54,923,120 B`. No daemon, polling or new background work was added; S22 adds no Rust/npm dependency. The absolute 220 MiB idle aim and fresh-session series remain deferred to S23 by D15.

### S23-01 · Per-user release certification audit — release blocked

2026-12-15 · revision: frozen candidate `fc42d3f` (artifacts in `dist/`) · actor: builder agent · status: **blocked / release NO-GO** · card: S23 · R01–R26 (R18 deferred) · E23, X01–X08, X08 handoff

**Frozen candidate.** `fc42d3f` candidate hashes are unchanged from S22-01: `.deb` `966d1dae…` (14,334,872 B), Fedora RPM `d5984b41…` (15,432,107 B), Arch package `d7b61cae…` (20,105,950 B), SBOM `ce7d6cf6…`, provenance `1441803b…`, release notes `bc387bfe…`, binary stripped `5a31f271…` (54,923,120 B). Hosted CI `49437227178` on `6160498` passed Frontend and Rust; 208 default tests passed with 70 ignored. The candidate is signed only by the local rehearsal key `47EE9E07C183E1BFFAF57979FBE09D7D6B14F7E1`; no production release channel or owner signing key exists.

**Additional candidate checks completed in this audit.** On host **M2 (Plasma Wayland)** the staged candidate binary passed the complete controlled F07 network-reversal journey inside `unshare -rn` (`SELECTION_LIVE_PASS`): A-fast/B-slow selected Origin A (1.44 s, 131,072 probe bytes), reversed fresh-epoch selected B (1.41 s), receipt/launch/remove passed, exact manual B produced no new probes, source toggle and keyboard Enter passed, final counters Origin A 7 requests / 3 probes / 2 full / 468,780 B and Origin B 7 / 4 / 2 / 526,124 B. S22 already recorded clean Ubuntu 24.04 M1/M3 packaged lifecycle, M2 offline/malicious-env smoke, final M1/M3 offline/menu and uninstall/reinstall retention with `Check` exact, Arch/Fedora clean package installs, and 8 migration/recovery tests.

**Release record (blocked).**

```text
Version / revision / artifact SHA-256 / signer / channel / date:
  0.1.0 / candidate fc42d3f / hashes above / local rehearsal signer 47EE9E07… (not authorized production key) /
  candidate artifacts only, no authorized release channel / 2026-12-15
Host packages and supported CPU, distro, desktop, toolkit and profile versions:
  x86_64 Ubuntu 24.04.5 (M1 GNOME/Mutter Wayland, M3 GNOME/Mutter Xorg) and host PikaOS 4 Plasma/KWin Wayland (M2);
  .deb reference + Fedora 43 RPM + Arch rolling zstd package installed in clean distro containers;
  M4 Plasma Xorg not provisioned; no production support matrix signed by release owner.
Build toolchain, lockfiles, SBOM and provenance references:
  Rust 1.100.1, Node 26.15.0, npm 11.21.3; Cargo.lock/package-lock.json hashes in build-info.json;
  SBOM.cdx.json 981 components; provenance.json and build-info.json in dist/ and package.
E00–E23 including E07.a, E17.a, E17.b; X01–X08 evidence by candidate and environment:
  Per-card evidence exists for R01–R26 except R18 deferred; E07.a native picker/drop remains open from S07.a;
  candidate-level reruns are missing for Flatpak, AppImage, Debian/Ubuntu, Fedora, Arch, AUR, Alpine, Void XBPS,
  Slackware, cross-family/product journeys, and full desktop/drop/focus/scaling/IME matrix. X05 fresh-session
  series/soak not run; X07 owner waiver remains and accessibility is not signed.
Open issues and mitigations; stop/rollback triggers and responsible owner:
  Release is blocked; do not publish as GA. Required before a new gate: owner-authorized production channel/key/
  rotation and signer, support owner/contact, pilot results, second-operator handoff rehearsal, provisioned
  maintained M1–M4/foreign-family images and fixtures, full R01–R26/E23 candidate reruns, X01–X06/X08 candidate
  evidence and X05 20 cold/20 warm/5-min idle fresh-session plus 50-cycle reliability runs. Any code change
  creates a new artifact hash and reruns affected checks.
Release decision, pilot result, support contact and next review:
  NO-GO / blocked. No pilot users or support contact assigned. Re-audit after the blocking evidence and owner
  inputs are supplied.
```

**Requirement audit.** R01–R05: candidate desktop smoke/lifecycle on M1/M2/M3 and offline/menu checks pass, but Nautilus/Dolphin real drops on the candidate, focus/scale/IME matrix, X11-only-through-XWayland and M4 are not re-proven. R06 Flatpak: prior S10 evidence only (not candidate artifact); real file-manager drops and mid-apply candidate run absent. R07 AppImage: prior S05/S06 evidence only; no candidate rerun. R08/R09/R10 Debian/Ubuntu/Fedora/Arch: prior S12–S15 labs only; candidate package installs in Fedora/Arch containers passed, but full candidate manager install/launch/remove journeys and different-family host reruns are absent. R11 AUR: prior S16 evidence only. R12 cross-family: prior S11/S17 evidence only. R13/E07.a: portable tar candidate lifecycle passed; S07.a native picker/drop cell remains open. R14–R16: candidate tar path passed; all other formats/drag/picker/removal/recovery cells not rerun on candidate. R17 sources: prior S08–S17 evidence only (Popular excluded). **R18 is explicitly deferred to the final card after S36 and excluded from S23 claims.** R19–R21 search/group/selection: S19/S20 evidence is pre-candidate; candidate F07 selection reversal passed M2 host above, but the full search/loaded-catalog journey on the candidate is not rerun. R22/R23 process/context: maintained throughout; see this ledger and handoff. R24/X05: release binary/assets/package budgets are recorded in S21/S22 evidence, but the fresh-session X05 series, 220 MiB claim and soak are open. R25/R26 Void/Slackware: prior S17.a/S17.b evidence only; candidate reruns and guest images absent. No functional defect was found in the candidate checks run in this audit; the block is missing required certification evidence and release-owner inputs, not a green-by-assumption result.

**X-suite audit.** X01: M1/M2/M3 candidate smoke/lifecycle and screenshots exist; M4 and full drag/focus/scale/IME matrix do not. X02: automated state/restore tests and candidate uninstall/reinstall retention pass. X03: existing recovery/interruption tests and restore drill pass; candidate end-to-end interruption matrix across providers not rerun. X04: M1/M2 offline candidate smoke and malicious-`.env` isolation pass; candidate network reversal passes; stale Popular feed is excluded with R18 deferral and must not be claimed. X05: blocked — D14/D15 fresh-session idle series, 20 cold/warm starts and 50 sequential cycles per adapter not run; 220 MiB aim/fresh-session ceiling not claimed. X06: starter/0.1.0 fixture migration, failed-migration rollback, newer-schema refusal, corrupted/incomplete backup handling, verified restore/reconciliation and clean VM first migration/uninstall/reinstall pass. X07: owner waiver remains; not signed/passed. X08: context and ledger updated; second-operator handoff walkthrough not available and is a release blocker.

**Next action.** Keep S23 blocked (release NO-GO) and do not start Phase 2/S27 or Snap/S24 until the owner supplies the production channel/key/support inputs, a second operator performs the handoff/runbook walkthrough, and the candidate or a new frozen hash passes the full required matrix, X05 series/soak and X07 decision. If a code change is made, freeze its new hashes and repeat affected/regression checks.

### S23-02 · Blocker-reduction measurements, failures and handoff fixes — release remains blocked

2026-12-15 · revision: frozen candidate `fc42d3f` (artifacts unchanged in `dist/`) · actor: builder agent + independent clean-context audit session · status: **blocked / release NO-GO; required X05 defects found** · card: S23 · R01–R26 (R18 deferred) · E23, X01–X08

**New candidate checks and failures.**

- **X05 fresh-session idle (clean Ubuntu 24.04.5 GNOME/Mutter Wayland VM, fresh GDM login, candidate `.deb` 0.1.0-1 launched through its desktop entry, empty manager data, 60 s settle, 60 samples every 5 s over 5 min):** PSS median **362,007 kB = 353.52 MiB**, p95 **362,157 kB = 353.67 MiB**, min 361,995 / max 362,157 kB; components desktop `111,371 kB`, WebKitWebProcess `231,426 kB`, WebKitNetworkProcess `19,360 kB`; mean CPU **0.0203%** of one core; 107 open fds, 64 threads; manager tree `1,219,899 B`; SQLite main file `4,096 B`. **FAIL** against the 220 MiB aim and the proposed D14 232/248 MiB ceiling; idle stability over the 5-minute series is flat (no continuing work/leak), but the owner must decide D14/D15 rather than treat the ceiling as met.
- **X05 cold/warm launch (host M2 Plasma Wayland, frozen candidate staged root, offline `unshare -rn` with loopback, tauri-driver + WebKitGTK WebDriver; 20 clean fresh XDG-root launches and 20 relaunches with current schema/cache):** cold median **0.930 s**, p95 **0.957 s**, min 0.669 / max 0.957 s; first-migration launch **0.853 s**; warm median **0.910 s**, p95 **0.938 s**, min 0.648 / max 0.953 s. Absolute ≤3 s cold and ≤1.5 s warm thresholds pass; the timer includes tauri-driver/WebDriver startup, so the S00 web-process B0 20% comparison is not method-matched and is not claimed.
- **X05 50-cycle reliability soak (frozen candidate staged root on M2, portable-tar F07 auto-install/remove through the native UI, offline loopback origins, sentinel outside owned app dirs and preserved user document):** 50 cycles completed, median **4.983 s**, p95 **4.990 s**; sentinel and user document unchanged; no residual app dirs, desktop exports or active installation rows; warm PSS before `388,636 kB` → after `423,640 kB` = **+9.01%** (under 10%, high). **FAIL:** `staging/` grew by exactly one directory per cycle to **50 residual staging dirs / 13,233,750 B**, violating the zero-growing-orphan/residual requirement. Root cause is confirmed in source: `catalog::prepare_offer` stages the downloaded offer under a fresh `intake_key`, while `installations::complete_publication` removes `staging_root(operation_key)` and never removes the intake staging directory. Required remediation for a new candidate: remove the intake staging tree after verified completion (and safe failure/repair rules), add a regression test, rebuild/freeze new hashes and rerun affected packaging/VM/selection/search evidence. The remaining adapters were not soaked because their pinned test images/fixtures are not available in this cleanup state.
- **Candidate search and loaded-catalog budgets (host M2 candidate staged root):** `tests/e2e/search_journey.py` passed (`SEARCH_JOURNEY_PASS`) over the 100k-offer/50k-group fixture including ranking/Unicode/IME/stale-response/source/revision states. `tests/e2e/search_budget.py`: empty PSS median `377,613 kB` (12 samples), first native load **7.21 s**, steady loaded median `406,726 kB` = **+28.43 MiB** (<64 MiB), 500 typed searches median **209 ms** / p95 **232 ms** (<300 ms), post-series loaded median `449,617 kB` = **+70.32 MiB**, exceeding the 64 MiB gate (S20 was 55.03 MiB on the pre-candidate build). **FAIL:** post-500-search loaded PSS must be remediated/explained in a new candidate; search correctness itself passes.
- **Other blocker-reduction checks:** M2 candidate F07 network reversal repeated successfully (`SELECTION_LIVE_PASS`, 1.44 s / 1.41 s, 131,072 probe bytes, manual exact no probes, source toggle and keyboard pass). These tests plus the S22 candidate lifecycle/retention/offline/package checks are the only candidate-level passes; they do not close provider/desktop matrix gaps.

**Independent X08 handoff audit.** A fresh-context independent operator session (disclosed as automated, not a human release approver) read only the handoff-ledger path, verified all six `dist/` hashes and signatures/public-key identity, found the active blocked card/next action reproducible, and reported documentation defects. Fixed in this follow-up: stale “no VM/no remote CI” statements, duplicated current-check text, status ordering/wording, X07 waiver scope made explicit (S10 pass-only; no S23 waiver), M1/M2/M3 evidence claims split per environment, X05 protocol linked with new scripts/measurements, Q10 owner checklist completed including supported host list, complete release-record fields and per-cell matrix added, concrete release/incident runbook added to `14-delivery.md`, broken D05 link fixed, initial-ledger historical framing clarified. A human/second-operator release approval is still absent and is recorded as a blocker.

**Release-owner input checklist (must be supplied; not builder assumptions).** (1) authorized production distribution channel(s) and release signing key fingerprint/public key/custody/rotation procedure — candidate rehearsal key `47EE9E07…` is not authorized production trust; (2) signed supported host matrix (CPU/distro/desktop/toolkit/session/provider profile versions, including M4 disposition); (3) named release owner and support owner/contact/process; (4) pilot scope/users/results on the frozen candidate or new hash; (5) D14/D15 memory ceiling decision and X07 accessibility waiver/scope decision (or remediation); (6) explicit disposition/owner decision for any matrix cell that cannot be provisioned without changing scope. Production diagnostics redaction/user-facing summary has not been exercised on the candidate and remains a release support gap.

**Candidate cell matrix (frozen `fc42d3f`).**

| Area | Candidate result | Remaining evidence/defect |
|---|---|---|
| M1 GNOME/Mutter Wayland | Packaged lifecycle install/launch/check/remove, menu launch, offline smoke, uninstall/reinstall retention PASS (S22) | No fresh Nautilus/Dolphin drop on candidate; no full focus/scale/IME/XWayland matrix on candidate |
| M2 Plasma/KWin Wayland | Packaged offline malicious-env smoke, F07 reversal, cold/warm launches, search journey PASS | 50-cycle soak FAIL staging leak; post-500 search PSS FAIL; loaded-catalog steady pass; no Dolphin drop/focus/scale/IME matrix on candidate |
| M3 GNOME/Mutter Xorg | Packaged lifecycle install/launch/check/remove PASS (S22) | No Xorg picker/drop/focus/scale/IME matrix on candidate; no M4 waiver recorded for S23 |
| M4 Plasma/KWin Xorg | Not run | Plasma overlay was removed during disk cleanup; maintain a provisioned M4 image or record explicit owner decision (S12 waiver was pass-only) |
| Portable tar | F07 auto/manual candidate flows and S22 lifecycle PASS | 50-cycle leak defect and per-adapter soak incomplete |
| AppImage / Flatpak / Debian / Ubuntu / Fedora / Arch / AUR / Alpine / Void / Slackware | Prior card evidence only | Not rerun on candidate `fc42d3f`; exact pinned guest/test images and fixture availability must be provisioned for candidate reruns; E07.a native picker/drop open |
| Search / selection / offline | M2 candidate search journey, F07 reversal, M1/M2 offline smoke PASS | Loaded-catalog post-search PSS FAIL; stale Popular excluded with deferred R18 |
| Recovery / schema | X06 fixture migration/rollback/newer-refusal/tampered-backup/restore reconciliation tests and clean VM first migration/uninstall/reinstall PASS | Candidate-wide provider interruption matrix not rerun; support diagnostics gap above |

**Updated release record (blocked NO-GO).**

```text
Version / revision / artifact SHA-256 / signer / channel / date:
  0.1.0 / fc42d3f / S22-01 hashes / local rehearsal signer 47EE9E07… (not production-authorized) / candidate artifacts only / 2026-12-15
Host packages and supported CPU, distro, desktop, toolkit and profile versions:
  Ubuntu 24.04.5 x86_64 M1 GNOME Wayland + M3 GNOME Xorg; PikaOS 4 Plasma/KWin Wayland M2 host;
  Fedora 43 and Arch rolling package-install containers; no owner-signed host matrix; M4 absent
Build toolchain, lockfiles, SBOM and provenance references:
  Rust 1.100.1, Node 26.15.0, npm 11.21.3; lockfile hashes in build-info.json; SBOM 981 components;
  provenance.json + build-info.json; detached signatures verified with candidate public key
E00–E23 including E07.a, E17.a, E17.b; X01–X08 evidence by candidate and environment:
  S22/S23 candidate passes above; full provider/product/desktop matrix not rerun; E07.a picker/drop open;
  X05 fails idle ceiling, post-search PSS and staging-leak soak; cold/warm absolute pass; X07 no S23 waiver;
  X06 passes; independent automated X08 audit complete; human second operator unavailable
For a Snap candidate: Q11 decision, E24–E26, supported snapd range and retention proof:
  Not applicable — Q11 open; S24–S26 not started
For a Phase 2 candidate: E27–E36 incl. suffixes, update support and policy, advisory coverage/owner, CLI schema and packaged Open With evidence:
  Not started — Phase 2 entry gate requires verified S23
Performance vs B0 and previous release; disk cost of each provider:
  Candidate stripped binary 54,923,120 B; packages 14.3 MB deb / 15.4 MB rpm / 20.1 MB Arch; JS+CSS 132,218 B gzip;
  fresh-session idle 353.5 MiB median/353.7 MiB p95 (220 MiB aim and proposed 232/248 MiB fail);
  first load 7.21 s; steady loaded +28.43 MiB; post-500-search +70.32 MiB (64 MiB gate fail);
  50-cycle tar PSS +9.01% but 50 staging dirs/13,233,750 B leaked; provider images/storage not reprovisioned
Schema + receipt versions, oldest supported upgrade, recovery rehearsal:
  Schema 9 migrations; receipt version 1; frozen starter (3 migrations) and 0.1.0 candidate fixtures;
  transactional failed-migration rollback, newer-schema refusal, corrupt/partial backup handling,
  verified restore with displaced-state retention/manifest reconciliation all pass
Open issues and mitigations; stop/rollback triggers and responsible owner:
  NO-GO owner: release owner (unnamed/absent); stop triggers: staging leak, memory/search budgets, missing matrix,
  absent production key/channel/support/pilot/D14-D15/X07 decisions. Remediate in new candidate and rerun affected checks.
Release decision, pilot result, support contact and next review:
  BLOCKED / NO-GO; no pilot users, no support contact; re-audit only after remediation and owner inputs.
```

**Reproduction commands.** Candidate staged binary `dist/build/root/usr/bin/aio-pac-manager`, `WEBKIT_WEBDRIVER=/tmp/wkdriver/usr/bin/WebKitWebDriver`, `TAURI_DRIVER=$HOME/.cargo/bin/tauri-driver`, `AIO_DESKTOP_BIN` pointing at that candidate binary. Fresh-session idle: copy `tests/e2e/release_idle.py` to the clean VM, launch the installed package through `gtk-launch com.kp.aiopacmanager` from a fresh login with empty XDG data, then run `python3 /tmp/release_idle.py` (60 s settle, 300 s, 5 s interval). Cold/warm and cycle soak: run `tests/e2e/release_launch_budget.py` / `release_cycle_soak.py` inside `unshare -rn` with `ip link set lo up` for offline isolation (the cycle script starts the F07 loopback origins and now fails if staging residue remains). Search: `python3 tests/e2e/search_journey.py` and `python3 tests/e2e/search_budget.py` with the same candidate binary/environment. Candidate `dist/` checksums/signatures verify with `cd dist && sha256sum -c SHA256SUMS` and `gpg --dearmor < release-public.asc > /tmp/release.gpg && gpgv --keyring /tmp/release.gpg SHA256SUMS.asc SHA256SUMS`.

**Status.** S23 remains blocked; no candidate artifact was modified, rebuilt, released or claimed; no Phase 2/S24 work may start.

### S23-03 · Corrective candidate and native reruns

2026-12-15 · starting revision `152a807`; frozen comparison build `fc42d3f` · corrective revision `5499b182d98d0832bd06e85aebdc1d63b3f800b4` · **active / release NO-GO** · S23/E23, X01–X08, R18 deferred · [D34](02-architecture.md#decision-record).

**Corrected behavior.** Catalog downloads now share the journaled operation's staging key. Publication touches only its own entry, and safe terminal outcomes release catalog staging; recovery preserves uncertain or shared preview inputs and can remove older terminal stages when the saved plan proves ownership. Legacy scratch without a surviving owner record is intentionally preserved. No extra named download copy, receipt/schema change, provider switch or trust change. The Linux WebKit view uses the supported [acceleration policy](https://webkitgtk.org/reference/webkit2gtk/stable/property.Settings.hardware-acceleration-policy.html) and [document-viewer cache model](https://webkitgtk.org/reference/webkit2gtk/stable/enum.CacheModel.html) before navigation. Search uses borrowed word spans, allocation-free subsequence matching, selection before sorting one page, and [offscreen rendering containment](https://web.dev/articles/content-visibility). The intake UI exposes the backend's existing package review actions. `webkit2gtk` is now a direct Linux dependency at the same already-linked 3.1.0 version; no new crate was resolved.

**Frozen artifacts.** Local `~/.cache/aio-s23/5499b18/` contains the three 0.1.0 corrective packages, staged root, SBOM, provenance, detached OpenPGP signatures and `SHA256SUMS`; the original `dist/` passed its existing `sha256sum -c SHA256SUMS`. Corrective checksum and all detached signatures verified against local rehearsal fingerprint `08A12CDC2C1207D97FB6522B21BF0B6E5EF43430`; this is not the production signing root. The corrective stripped binary is **54,941,040 B** (+17,920 B), SHA-256 `faa862a3337cc9100a6056d50c9ad53cf9de344d503fa70303b46688a2a8df86`; matched per-file gzip totals for JS+CSS **138,993 → 139,037 B**. Packages:

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| `aio-pac-manager_0.1.0-1_amd64.deb` | 14,336,248 | `7c670c9bf4e48ecda682d403fcacd795d453d53a6c138e49b264ed2e7ec7b92b` |
| `aio-pac-manager-0.1.0-1.fc43.x86_64.rpm` | 15,447,492 | `745c5b9fc43f5446fcbfeca97ba01ee04bc969912295156866b8e30bbce32960` |
| `aio-pac-manager-0.1.0-1-x86_64.pkg.tar.zst` | 20,118,616 | `c07fec17b65e1cfafe053277c5d4002d701b9e516cc37f81d8e6a35fe94567da` |

**Automated gates.** `cargo fmt --all --check`; `cargo clippy --locked --all-targets -- -D warnings` with and without `--features flatpak`; `cargo test --locked` (**209 passed, 70 ignored**); `cargo test --locked --features flatpak --test flatpak` (1 passed, 13 ignored); `npm run types:check`, `npm run check`, `npm run build`; release build with `--features flatpak`. The selection tests verify success, stale confirmed failure, review cancellation, restart cleanup, an older staged offer retained through uncertainty and cleaned after verified reconciliation, and original/preview preservation. No hosted corrective CI run is claimed.

| Workload | Frozen comparison | Corrective result | Gate |
|---|---|---|---|
| M1 Ubuntu 24.04.5 GNOME/Mutter Wayland, WebKitGTK 2.52.6, installed `.deb`, fresh GDM login and empty XDG data; 60 s settle, 60 samples every 5 s | **366.69 MiB median / 366.83 MiB p95**; CPU 0.0438% | **219.11 / 219.25 MiB**, CPU **0.0169%**, 48 threads / 103 fds; last sample manager 118,898 kB, web 86,294 kB, network 19,324 kB | 220 MiB absolute aim met on this measured reference session; no ceiling change or method-matched early B0 comparison. The earlier frozen S23-02 series was 353.52/353.67 MiB in a separate login. |
| M2 PikaOS/Plasma Wayland staged root, WebKitGTK 2.52.5, 100k offers/50k groups, same search harness (software composition in both runs) | Loaded steady **+28.42 MiB**; 500-search **+85.10 MiB**, p95 **230 ms** (earlier S23-02 +70.32 MiB / 232 ms) | Initial run steady **+28.38 MiB**, post-500 **+2.18 MiB**, p95 **204 ms**; backend release 500-query p95 **26.06 ms** | Initial native pass against 64 MiB/300 ms; a large residency shift during concurrent lab work makes the first PSS delta provisional. Added file PSS and swap PSS logging for the quiet rerun. |
| M2 50-cycle portable tar F07 offline loopback soak | **50 staging dirs / 13,233,750 B**, warm PSS **+9.01%** | **0 dirs / 0 B**, no app dirs, exports or orphan rows; sentinel and document unchanged; **+7.70%** warm PSS, cycle median **4.986 s**, p95 **5.016 s** | `CYCLES_50_PASS` (≤10%, zero growing residue) |
| M2 staged offline startup, 20 cold / 20 warm, WebDriver inclusive | Cold p95 0.957 s, warm 0.938 s, first migration 0.853 s | Cold median **0.794 s**, p95 **1.009 s**; warm median **0.822 s**, p95 **0.978 s**; first migration **0.934 s** | Absolute cold/warm gates pass; p95 modestly up; historical web-process B0 timing is a different method. |

**Installed package evidence so far.** M1 `.deb` first migration, offline F07 install/launch, desktop-entry launch with manager closed, package purge and reinstall, document checksum and retained copy, Check exact, removal and retained manager DB all passed (`PACKAGED_INSTALL_PASS`, `MENU_WITHOUT_MANAGER_PASS`, `PACKAGED_VERIFY_PASS`). Clean rolling Arch container installed the corrective package, verified all 47 files and the installed binary hash, ran `--version` and removed the package. M4 was reprovisioned with Ubuntu 24.04.5, Plasma 5.27.12 / KWin 5.27.11 Xorg, Dolphin 23.08.5 and WebKitGTK 2.52.6; `loginctl` confirmed `Desktop=KDE`, `Type=x11` and `kwin_x11`; the installed `.deb` binary hash matches. Full provider/desktop sign-off and owner/human inputs remain open.

**Quiet M2 search retest supersedes the provisional PSS pass.** With the same 500-search workload and WebDriver polling, median process-tree PSS measured **377,245 kB empty → 402,600.5 kB steady (+24.76 MiB) → 485,319 kB post-search (+105.54 MiB)**. Swap PSS was zero in all series, file PSS grew only 8,586 kB; the WebKit web process grew from 162,434 to 247,720 kB. First native load **7.45 s**, typed median **177 ms**, p95 **198 ms**, max 276 ms. **FAIL** at 64 MiB despite passing speed and the steady-loaded limit. A single in-page observer per query is being tested to distinguish renderer growth from repeated WebDriver script-evaluation allocations; the 500 inputs, settle windows and gates stay the same.

**Additional verified cells.** M2 F07 reversal selected A in 1.40 s and B in 1.41 s (131,072 probe bytes per action); exact B issued no probe; source toggle, keyboard and receipt/removal passed. The native 100k/50k search journey passed (`SEARCH_JOURNEY_PASS`). Fedora 43 clean container installed/verified/removed the corrective RPM; Fedora's packaging strips the binary again (installed SHA-256 `f26a04729b1d74340e4adb3e8b1473b8223f83e6dd9f747f76fb8ebe111a69fe`). M4 used a freshly signed local Flatpak GTK fixture (app commit `2cd08188c43a25707183c02f772103f515c1e6b2156979cdc51bb6a54c4dc8f4`, runtime `c6714b23258483e1a3d3dae20c3e76e98ed7340cd024f67ad0d8f477f2cadc4b`). The corrective `.deb` installed the exact user ref and native export and opened the GTK window under Xorg. An early removal correctly returned `in_use`; after the window exited, a new removal succeeded with the shared runtime and system inventory preserved. This proves the M4 Flatpak user lifecycle; other toolkit, bundle/ref/drop, interruption and soak cells remain open.

### S23-04 · Memory-pressure corrective candidate `2114638` — X05 budgets pass; release remains blocked

2026-12-15 · predecessor `5499b18` · candidate revision `2114638288f845493dea8361267490df60ded40e` · status **active / release NO-GO** · S23/E23, X01–X08, R18 deferred · [D35](02-architecture.md#decision-record).

**Change.** A local copy of the already-used `wry` 0.58.2 adds one Linux-only change in `src/webkitgtk/web_context.rs`: WebKitGTK's documented construct-only memory-pressure settings now apply to the normal context (300 MiB limit, conservative 0.50, strict 0.67, ten-second poll, no memory-triggered kill). `Cargo.toml` selects it with `[patch.crates-io]`; no crate version, capability, trust or schema changed. The D34 desktop/search/staging fixes remain.

**Artifacts (local rehearsal).** `~/.cache/aio-s23/2114638/` holds the signed set. All detached signatures verify with local rehearsal fingerprint `08A12CDC2C1207D97FB6522B21BF0B6E5EF43430`; `sha256sum -c SHA256SUMS` passes. This is not a production key or channel.

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| `aio-pac-manager_0.1.0-1_amd64.deb` | 14,339,260 | `3215c3b5d95fa842253135e080d240fadbf35390db0d62bd6014dd14bcba42ca` |
| `aio-pac-manager-0.1.0-1.fc43.x86_64.rpm` | 15,450,708 | `a3605c72d7ff6df89da7602280e32c9ad138d9c9b9e493051dfdb8c6f72644b1` |
| `aio-pac-manager-0.1.0-1-x86_64.pkg.tar.zst` | 20,108,305 | `ff06768895d2593816fb6b253f3ddc1dcfcedf812242d61eca77f26ea64d424f` |
| `SBOM.cdx.json` | — | `a1822dff1e0eb131a65a97251e736debc2c2d07350702b9cc64503c6ca42dff5` |
| `provenance.json` | — | `b05133b9011f86e1383b160a2e3cbe86f2374e50efcb2df0318c4c0eba07cc7f` |

Stripped binary **54,944,624 B**, SHA-256 `1e84972419c610b2e8efa8054b0b8f694f6ffc1fe1671b6de51814dd33f8d643` (unstripped 77,190,336 B); built from a clean tree. Automated gate: `cargo fmt --all --check`, default and `--features flatpak` clippy with `-D warnings`, `cargo test --locked` (**209 passed, 0 failed, 70 ignored**), `cargo test --locked --features flatpak --test flatpak` (**1 passed, 0 failed, 13 ignored**), `npm run types:check`, `npm run check`, `npm run build`. No hosted CI run is claimed. Clean Arch rolling container installed the package, verified files and this exact binary hash, ran `--version`, and removed it (`V2_ARCH_PACKAGE_PASS`). Clean Fedora 43 container installed/verified/removed the RPM (`V2_FEDORA_PACKAGE_PASS`; Fedora repackaging strips again).

**Matched X05 results on this candidate.**

| Workload | Frozen `fc42d3f` | `5499b18` corrective | `2114638` | Gate |
|---|---|---|---|---|
| M1 Ubuntu 24.04.5 GNOME/Mutter Wayland, WebKitGTK 2.52.6, installed `.deb`, fresh GDM login, empty XDG data, 60 samples over 5 min | 366.69 / 366.83 MiB, CPU 0.0438% | 219.11 / 219.25 MiB, CPU 0.0169% | **217.13 / 217.33 MiB**, CPU **0.0203%**, 47 threads, 101 fds; manager 117,387 kB, web 85,732 kB, network 19,217 kB | ≤220 MiB aim met on this reference session; no ceiling change |
| M2 PikaOS/Plasma Wayland staged root, 100k offers/50k groups, original polling harness | steady +28.42; 500-search **+85.10** MiB, p95 230 ms | steady +24.76; **+105.54** MiB, p95 198 ms | steady **+21.52**; 500-search **+35.99** MiB, p95 **194 ms**, median 176 ms; WebKit web 159,621→174,366 kB; swap PSS 0 | ≤64 MiB and ≤300 ms pass; no swap used |
| M2 50-cycle portable tar F07 soak | 50 dirs / 13,233,750 B; +9.01% | 0 / 0 B; +7.70% | 0 / 0 B; **+5.28%**; median 4.994 s, p95 5.031 s; no app dirs, exports or orphan rows; sentinel/document unchanged | zero growing residue, ≤10% |
| M2 staged offline startup, 20 cold / 20 warm | cold p95 0.957 s, warm 0.938 s | cold p95 1.009 s, warm 0.978 s | cold median **0.734 s**, p95 **0.967 s**; warm median **0.742 s**, p95 **0.956 s**; first migration **0.635 s** | absolute gates pass |

**Native candidate cells.** M2 F07 live reversal (`SELECTION_LIVE_PASS`, A 1.40 s / B 1.41 s, 131,072 probe bytes, exact B no probes, toggle/keyboard/receipt/removal) and the 100k/50k search journey (`SEARCH_JOURNEY_PASS`) passed. On the real M4 guest (Ubuntu 24.04.5, Plasma 5.27.12/KWin 5.27.11 Xorg, Dolphin 23.08.5, WebKitGTK 2.52.6, `Type=x11`/`Desktop=KDE`) candidate `2114638` passed the real native file picker over all 15 F09 fixtures with correct family/availability (`NATIVE_PICKER_PASS 15`), then portable `.tgz`, `.txz` and AppImage review/install/launch/remove with original bytes unchanged (`LIFECYCLE_PASS`). The signed local Flatpak GTK fixture was exercised on `5499b18` (same desktop and staging code, before only the WebKit pressure setting): it installed the exact user ref, opened its GTK window under Xorg, retained the shared runtime and left the system inventory unchanged (`FLATPAK_GTK_XORG_WINDOW_PASS`, `FLATPAK_REMOVAL_PASS`). M1 packaged lifecycle on `2114638` passed: first migration, offline F07 install/launch, desktop-entry launch with the manager closed, purge/reinstall retention with the user document checksum unchanged, Check exact and removal (`PACKAGED_INSTALL_PASS`, `MENU_WITHOUT_MANAGER_PASS`, `PACKAGED_VERIFY_PASS`, `PACKAGE_RETENTION_AND_OFFLINE_PASS`).

**Still open.** E07.a real file-manager drops were attempted under Nautilus/Dolphin but the OS-level drag did not reach the manager (no preview, no install row); they are **not passed**. M3 packaged lifecycle and picker/drop on this candidate, other toolkit/branch/bundle/interruption cells, per-adapter soak, X07 accessibility, diagnostics redaction, owner channel/key/host-list/support/pilot and the human second-operator runbook walkthrough remain open. S23 stays **blocked / NO-GO**; do not publish or start Phase 2/S24.

### S23-05 · Redacted diagnostics, GL-free idle shell and native intake closure — release still blocked

2026-12-15 · predecessor `2114638` → `7588c84` → candidate `2a43477c0e5de7ef73624255a3c0a9e5d3611953` · status **active / release NO-GO** · S23/E23, X01–X08 · [D36](02-architecture.md#decision-record).

**Changes.** A user-initiated `--diagnostics` summary prints aggregate versions, capabilities, schema counts, anonymized installation keys, last operation phases, failure-code counts and storage totals. It never includes paths, URLs, display labels, search text, cookies, credentials or raw process output; a marker-string test proves redaction. The Linux shell now sets `GDK_GL=disable` and `GALLIUM_DRIVER=softpipe` before GTK initialises, removing Mesa/LLVM from the UI process; this saved about 20 MiB of idle PSS with the UI, picker, drops and search still working. The native harness now expands catalog offers, uses single-file picker selections, and drives real Nautilus/Dolphin drags with deterministic window placement and XDND motion. A provider-level Flatpak 50-cycle soak was added. No schema, receipt, trust or ranking change.

**Artifacts (local rehearsal).** `~/.cache/aio-s23/2a43477/` holds the signed set; `sha256sum -c SHA256SUMS` and every detached signature verify with local rehearsal fingerprint `08A12CDC2C1207D97FB6522B21BF0B6E5EF43430` (not production).

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| `aio-pac-manager_0.1.0-1_amd64.deb` | 14,369,644 | `4c9174ac0221c25e965a6e91572f79baca154e27f1a72e4a6ae6900d3e7087f9` |
| `aio-pac-manager-0.1.0-1.fc43.x86_64.rpm` | 15,479,424 | `8fb6aaa856da1db089aafa4a220f8c5e8f98ff8408df743bade4f22f8a63c969` |
| `aio-pac-manager-0.1.0-1-x86_64.pkg.tar.zst` | 20,158,793 | `e488072c313ab3f41ada35eb1a235252fc862d2de0f1b7fe942ee50a257d79b5` |
| `SBOM.cdx.json` | — | `f08be33d1d27d39a3ed2c94987279d294ebbed458ccf4b363a26108a91ead29a` |
| `provenance.json` | — | `2198159d05d66245d029a1701301450c8ec5827d89b07d8bdc00fa93546446d6` |

Stripped binary **55,048,304 B**, SHA-256 `3b2ae03bd70a7114821e6ba3cb3426775941eab27f030156457aef5e389758dd` (unstripped 77,333,536 B). Automated gate: `cargo fmt --all --check`, default and `--features flatpak` clippy with `-D warnings`, `cargo test --locked` (**210 passed, 0 failed, 70 ignored**), `cargo test --locked --features flatpak --test flatpak` (**1 passed, 13 ignored**), `npm run types:check`, `npm run check`, `npm run build`. No hosted CI run is claimed.

| Workload | Frozen `fc42d3f` | `2114638` | `2a43477` | Gate |
|---|---|---|---|---|
| M1 GNOME Wayland installed `.deb`, fresh login, empty data, 60 samples/5 min | 366.69 / 366.83 MiB | 217.13 / 217.33 MiB | **201.13 / 201.15 MiB**, CPU **0.0203%**, 40 threads; manager 98,050 kB, web 87,748 kB, network 20,124 kB | ≤220 MiB, ≤1% CPU |
| M2 loaded search, 100k offers/50k groups, 500 typed queries | steady +28.42; post **+85.10** MiB; p95 230 ms | steady +21.52; post +35.99 MiB; p95 194 ms | steady **+23.99**; post **+39.29 MiB**; median 176 ms, p95 **193 ms** | ≤64 MiB, ≤300 ms |
| M2 50-cycle portable tar soak | 50 dirs / 13,233,750 B; +9.01% | 0 / 0 B; +5.28% | 0 / 0 B; **+0.38%**; median 4.984 s, p95 5.031 s | zero residue, ≤10% |
| M2 offline startup, 20 cold / 20 warm | cold p95 0.957 s, warm 0.938 s | cold 1.009, warm 0.978 | cold median **0.749 s**, p95 **0.972 s**; warm median **0.750 s**, p95 **0.984 s**; first migration **0.863 s** | ≤3 s / ≤1.5 s |

**Native cells on the final candidate.** M3 GNOME/Mutter Xorg (Ubuntu 24.04.5, GNOME 46, WebKitGTK 2.52.6): real picker over all 15 F09 fixtures (`NATIVE_PICKER_PASS 15`), real Nautilus OS drag of two batches with correct family/action and no install row (`FILE_MANAGER_DROP_PASS nautilus 8` / `7`), and packaged lifecycle first migration, offline F07 install/launch, menu launch without the manager, purge/reinstall retention, Check exact and removal (`PACKAGED_INSTALL_PASS`, `MENU_WITHOUT_MANAGER_PASS`, `PACKAGED_VERIFY_PASS`, `PACKAGE_RETENTION_AND_OFFLINE_PASS`). M4 Plasma 5.27.12/KWin 5.27.11 Xorg with Dolphin 23.08.5: real picker 15 and real Dolphin drops 8/7 (`NATIVE_PICKER_PASS 15`, `FILE_MANAGER_DROP_PASS dolphin 8` / `7`). **E07.a native picker and both file-manager drops now pass on the candidate.** Fedora 43 GTK journey passed on `2a43477`; Fedora Qt and Arch GTK/Qt journeys passed on `2114638`; the M4 Flatpak GTK install/launch/removal passed on `5499b18`. A provider-level Flatpak 50-cycle soak passed with 0 residual app refs/exports/app dirs, runtime retained, system inventory unchanged (`FLATPAK_SOAK_PASS`).

**Remaining blockers.** X07 accessibility/Orca/zoom/contrast/IME/RTL still needs human sign-off or an owner decision; the human second-operator runbook walkthrough is absent; production channel, authorized signing key/custody/rotation, supported host list, release/support owners and pilot results are still owner inputs. Flatpak branch/bundle/ref and mid-apply interruption, AppImage and guest-adapter 50-cycle soaks, the M4 Flatpak rerun on `2a43477`, diagnostics UI export (the summary is CLI-only), and local log-size retention (production logs use stderr/journal) remain open. S23 stays **blocked / NO-GO**; do not publish or start Phase 2/S24.

### S23-06 · Owner waivers, Flatpak branch/M4 rerun and mid-apply recovery — release still blocked

2026-12-15 · candidate `2a43477` · status **active / release NO-GO** · S23/E23, X01–X08 · [D37](02-architecture.md#decision-record).

**Owner decisions.** The project is single-operator. The second-operator runbook walkthrough and independent human approval are **waived** for this release, not passed; the clean-context automated X08 audit remains the only independent check and the residual handoff/recovery risk is accepted. X07 accessibility/Orca/zoom/contrast/IME/RTL is **owner-accepted**, not passed. These are recorded as waivers/acceptances in the release record.

**New passes on `2a43477`.** Flatpak `beta` branch install/launch/removal passed through the native UI (`FLATPAK_UI_PASS`, host M2). The M4 Plasma/KWin Xorg Flatpak GTK journey was rerun on the final artifact and passed install, exact-ref window launch, shared-runtime retention and removal (`FLATPAK_UI_PASS`, `FLATPAK_GTK_XORG_WINDOW_PASS` from the same flow). The mid-apply kill/recovery drill passed: the manager was killed while `applying`, the first restart reconciled to `succeeded`, the second restart made no change, and the exact user ref and menu entry were present (`MID_APPLY_STOP_PASS`).

**Attempted but not passed.**
- **AppImage 50-cycle soak:** the native picker's `/file-selections` request timed out (HTTP 503) before the first cycle completed; no cycle ran. A single AppImage review/install/launch/remove cycle passed earlier on M3/M4. This is a harness/picker failure, not a recorded product failure, and the soak cell remains open.
- **Flatpak bundle and `.flatpakref`:** the same native-picker timeout prevented the intake review; no bundle/ref journey was completed. The scripts (`tests/e2e/flatpak_intake.py`, `tests/e2e/appimage_soak.py`) are added for the next attempt. Do not mark these cells passed.
- **Guest-adapter 50-cycle soaks:** not run. Fedora 43 and Arch images are present and their single journeys passed on `2114638`; Debian/Ubuntu/Alpine/Void/Slackware pinned test images are still absent. These cells remain open.

**Still blocking release.** Flatpak bundle/ref intake, AppImage and guest-adapter soaks, the owner's production channel/signing key/custody/rotation, supported host list, release/support owners and pilot results. The second-operator and X07 gates are waived/accepted under D37, not passed. S23 remains **blocked / NO-GO**; do not publish or start Phase 2/S24.

### S23-07 · Production release inputs, key and tag-only CI workflow — release still blocked

2026-12-15 · candidate `2a43477` · status **active / release NO-GO** · S23/E23 · [D38](02-architecture.md#decision-record)/[D39](02-architecture.md#decision-record).

**Owner inputs recorded.** GitHub Releases is the production channel. Signing is CI-only: an offline-generated Ed25519 release key is stored only in the protected `release` environment; the owner added `RELEASE_GPG_PRIVATE_KEY`, `RELEASE_GPG_PASSPHRASE` and `RELEASE_GPG_KEY_ID` on 2026-12-15. Public key `packaging/release-public.asc`, fingerprint `EF85C147DAE8E2DC0E176BE838BC4D7ED5716891`, expires 2105-11-26 (79 years, the longest finite GPG expiry; 80y+ overflows to the creation date, and `0` would mean never). Private key, passphrase and revocation certificate remain outside the repository in `~/aio-release-key/`. Supported hosts: Ubuntu 24.04/26.04 LTS, Fedora 43 and Arch rolling on x86_64, with GNOME/Mutter and KDE/KWin on Wayland and Xorg where offered. Release/support owner: `ksumesh431`, support through GitHub Issues. Pilot: owner and friends, including Ubuntu 26.04 LTS x86_64.

**Workflow.** `.github/workflows/release.yml` is tag-only (`v*`); manual dispatch was removed. It verifies, packages the `.deb`, Fedora RPM and Arch package from pinned base images, signs and verifies every artifact, and publishes the release assets. The `sign` and `publish` jobs use the protected `release` environment; environment secrets are not repository secrets. The operational guide is [docs/RELEASING.md](../RELEASING.md). The first production workflow run is pending; no artifact was published.

**Delegated decisions.** D39 keeps Flatpak bundle/ref and AppImage/guest soaks in scope (using the OS drop path instead of the flaky picker; guest soaks limited to Ubuntu/Fedora/Arch), adds a read-only `/diagnostics` page, and bounds local logs to five 2 MiB files with a startup trim. A new candidate hash and affected reruns are required for those code changes.

**Still blocking release.** Fedora/Arch/Ubuntu 26.04 desktop provisioning and matrix, Flatpak bundle/ref and AppImage/guest soak results, the diagnostics/log candidate, and the first CI release run. S23 remains **blocked / NO-GO**.

### S23-08 · Diagnostics page, bounded logs and Arch rolling lifecycle — release still blocked

2026-12-15 · predecessor `2a43477` · candidate `3597237` (code `9916247` plus formatting) · status **active / release NO-GO** · S23/E23 · [D39](02-architecture.md#decision-record).

**Changes.** Added a desktop-only read-only `/diagnostics` route and a Diagnostics link in the shell; the page renders the existing redacted summary for inspection/copy. Production keeps stderr and adds a daily local log with a startup trim to the newest five 2 MiB files (10 MiB cap). Tests cover the redacted summary, the route (text/plain, no paths), and the trim. No search, selection, ownership or trust change.

**Artifacts (local rehearsal).** `~/.cache/aio-s23/3597237/`: `.deb` 14,363,512 B `c5f83d76…`; Fedora RPM 15,475,711 B `ed264ea7…`; Arch 20,157,194 B `c5a07a1b…`; stripped binary 55,067,120 B `a73e284b…`; SBOM `1f34da04…`; provenance `ca14cce2…`. `sha256sum -c SHA256SUMS` and the local rehearsal signatures pass. Automated gate: fmt, default and `--features flatpak` clippy, `cargo test --locked` (**212 passed, 0 failed, 70 ignored**), Flatpak test, frontend typecheck/lint/build.

| Workload | Result |
|---|---|
| Arch rolling Plasma 6.8.4 Wayland, WebKitGTK 2.54.5, installed Arch package, fresh login, empty data, 60 samples/5 min | PSS **202.44 MiB median / 202.46 MiB p95**, CPU **0.0203%**, 38 threads |
| Host M2 loaded search, 100k offers/50k groups, 500 typed queries | steady **+20.71 MiB**, post-500 **+32.87 MiB**, median 176 ms, p95 **193 ms** |
| Host M2 50-cycle portable tar soak | **0 residue**, **+3.37%** warm PSS, median 4.986 s, p95 5.030 s |
| Host M2 offline startup, 20 cold / 20 warm | cold p95 **0.978 s**, warm p95 **0.963 s**, first migration **0.636 s** |

**Native checks.** Arch rolling (Plasma 6.8.4 Wayland, GNOME 51.2, WebKitGTK 2.54.5) installed the Arch package, passed the packaged install/launch, menu launch without the manager, and removal with the app directory/export gone and the DB state `removed`. The packaged `verify` Check/Open sequence hit a WebDriver navigation timeout after `Check complete` (the launch marker was not observed); this is recorded as a harness failure, not a product pass. The read-only `/diagnostics` page rendered the redacted JSON natively on Arch; the daily log file appeared at `storage/logs/laravel.2026-12-15.log`.

**Still open.** Fedora 43 desktop installation is still running (the group install is large); the Fedora package lifecycle and GNOME/KDE cells are pending. Ubuntu 26.04 LTS is downloaded but not provisioned. Flatpak bundle/`.flatpakref` and the AppImage/guest 50-cycle soaks remain to be run via the OS drop path (D39). S23 remains **blocked / NO-GO**.

### S23-09 · v5 native matrix, Flatpak bundle/ref and AppImage soak — release still blocked

2026-12-15/16 · candidate `3597237` (code `9916247` + formatting; harness commits `da7a4f8`/`f250ad5` do not change artifacts) · status **active / release NO-GO** · S23/E23 · [D39](02-architecture.md#decision-record).

**Harness changes.** Flatpak intake and the AppImage soak now drive real file-manager drops instead of the flaky GTK picker, stage the dropped file alone, wait for asynchronously planned review pages, retry WebDriver startup, and record an AppImage PSS series every 10 cycles so steady-state growth is separated from warm-up. The AppImage soak now allows the bounded intake-batch staging (16 × 2 MiB-ish, `MAX_BATCHES` = 16) instead of requiring zero.

| Host / session | Result |
|---|---|
| Ubuntu 24.04.5 LTS, GNOME/Mutter **Xorg**, WebKitGTK 2.52.6, installed v5 `.deb` | **Flatpak bundle** `clock.flatpak` dropped from real Nautilus: review → install → remove, DB `removed`, original bundle untouched (`FLATPAK_BUNDLE_PASS`, `FLATPAK_BUNDLE_REMOVAL_PASS`). **`.flatpakref`**: drop → remote review → `Apply source change` → catalog offer install → remove (`FLATPAK_REF_PASS`, `FLATPAK_REF_REMOVAL_PASS`). |
| Same host, **AppImage 50-cycle** drop soak | **50/50 passed**: 0 residual app dirs/exports, 0 orphan rows, unowned sentinel and user document unchanged; staging bounded at 16 batches / 15.18 MB; median cycle **14.873 s**, p95 not measured, max 16.487 s; warm PSS **+13.4 %** overall but **−1.91 % from cycle 10 to 50** (239.7 → 237.4 MB, plateau, no per-cycle leak). |
| Fedora 43, GNOME 49.10 **Wayland**, WebKitGTK 2.54.2, installed v5 RPM | Full packaged lifecycle: first migration, offline tar install/launch, desktop-entry launch with the manager closed, `rpm -e` / reinstall retention with the user document checksum unchanged, Check exact, removal (`PACKAGED_INSTALL_PASS`, `MENU_WITHOUT_MANAGER_PASS`, `PACKAGED_VERIFY_PASS`, `PACKAGE_RETENTION_AND_OFFLINE_PASS`). Idle 60 samples/5 min: **202.14 / 202.19 MiB**, CPU **0.0169 %**, 41 threads. |
| Fedora 43, KDE Plasma 6.7.6 **Wayland** | Same packaged lifecycle and retention/offline checks pass under KWin (`PACKAGED_INSTALL_PASS`, `MENU_WITHOUT_MANAGER_PASS`, `PACKAGED_VERIFY_PASS`, `PACKAGE_RETENTION_AND_OFFLINE_PASS`). |
| Arch rolling, KDE Plasma 6.8.4 **Wayland**, WebKitGTK 2.54.5, installed Arch package | Offline packaged lifecycle passes end to end: install/launch, menu launch without the manager, Check/Open, removal (`PACKAGED_INSTALL_PASS`, `MENU_WITHOUT_MANAGER_PASS`, `PACKAGED_VERIFY_PASS`, `ARCH_PACKAGED_VERIFY_PASS`). Idle **202.44 / 202.46 MiB**, CPU **0.0203 %**, 38 threads; `/diagnostics` redacted JSON and the daily log file verified natively. |
| Ubuntu 26.04.1 LTS, GNOME 50.1 **Wayland**, WebKitGTK 2.52.6, installed v5 `.deb` | Full packaged lifecycle and offline retention checks pass (`PACKAGED_INSTALL_PASS`, `MENU_WITHOUT_MANAGER_PASS`, `PACKAGED_VERIFY_PASS`, `PACKAGE_RETENTION_AND_OFFLINE_PASS`); native `/diagnostics` shows `sessionType=wayland`, `desktop=ubuntu:GNOME`, 9/9 migrations. Idle **234.68 / 234.74 MiB**, CPU **0.0203 %**, 41 threads. |

| Ubuntu 24.04.5 LTS, GNOME/Mutter **Xorg** (same host/session), idle 60 samples/5 min | **199.38 / 199.51 MiB** median/p95, CPU **0.0237 %**, 42 threads, 101 fds; the lab boot exposes QEMU VGA rather than virtio-gpu, so this run is X11 (M3), not the M1 Wayland reference. |
**Fixtures.** The AppImage is a Type 2 bundle built from the static `type2-runtime` (`runtime-x86_64`, AppImage/type2-runtime continuous) plus a gzip SquashFS whose `AppRun` is the static `tests/fixtures/launch-probe`; SHA-256 `43ea7ee5f8d5ac44e5d4f4e598da033aa6c9b547881f67cc515af66a18c24a27`, 948,728 B. It is a lab fixture, not a release artifact. The Flatpak journeys used the existing signed `clock.flatpak` fixture (2,580 B, SHA-256 `27bf65a126d932e3…`) and its `clock.flatpakref` against the local file remote.

**Failure and retest.** Arch packaged `verify` failed twice with `WebKitWebDriver` `IncompleteMessage`/timeouts before the app page appeared. The guest display had blanked (QEMU screendump average brightness ≈ 0.1/255) while KWin reported DPMS `on`; WebKit did not render. After a guest reboot and disabling display dim/off in `powerdevilrc`, the same Arch cell passed with the retained-data checksum intact. Harness waits now tolerate the async review pages that caused an earlier false timeout, and `packaged_lifecycle.start_driver` retries startup.

**Guest-adapter attempt and blocker.** M3 was given rootless Podman 4.9.3 and the base images were pre-pulled (`ubuntu` 80.7 MB, `fedora` 187 MB, `archlinux` 411 MB). The Ubuntu APT source journey reaches the reviewed source, applies it, refreshes the signed catalog and renders both offers. Selecting an offer returns **`profile_unavailable`** in the UI and creates no install operation. [selection.rs](../../src/services/selection.rs) makes a guest profile available only when `podman inspect` of the profile's test image returns exactly the pinned digest (`localhost/aio-ubuntu-apt-test:dev` = `sha256:89c3d4…`; Fedora/Arch equivalents are similarly pinned). Those lab-built images are absent from this Podman store and are not in the repository; rebuilding them produces new IDs, so the app correctly refuses the profile. The same prerequisite applies to the Fedora and Arch guest profiles. No guest-adapter soak result exists, and none may be claimed. To close these cells, the original pinned test images must be archived/restored, or the profiles moved to reproducible images with a new digest and a new candidate.

**Still open.** Guest-adapter 50-cycle soaks for Ubuntu/Fedora/Arch (blocked on the missing pinned test images above), the owner pilot (including Ubuntu 26.04) and the production go/no-go. No `v*` tag or CI release run has happened. S23 remains **blocked / NO-GO**; do not publish or start S24.

### S23-10 · Ubuntu guest image re-pin, guest cleanup fixes and 50-cycle adapter soaks — owner gates remain

2026-12-16 · candidate `0a5eb61` (repackaged at `e257adc` with the release-notes note; stripped binary `f02ac07b557bbb96b090ce79b90d828cdd15c6a99a7eac314ad0b68307a0baa9`) · status **active; Ubuntu/Fedora/Arch guest adapter soaks closed; owner pilot/go still pending** · S23/E23 · [D38](02-architecture.md#decision-record), [D39](02-architecture.md#decision-record).

**Image provisioning.** The pinned Arch (`sha256:b6a1aee8…`, 1.64 GB) and Fedora (`sha256:76b28d5f…`, 1.3 GB) runtime images were present in the M2 user Podman store and matched their profiles. The pinned Ubuntu image (`sha256:89c3d4…`, 998 MB) was absent from every store; it was rebuilt from `tests/fixtures/guest/Dockerfile` with rootless Podman 5.8.6 (`podman build -t localhost/aio-gui-test:dev tests/fixtures/guest`), tagged `localhost/aio-ubuntu-apt-test:dev`, and both Ubuntu profiles plus `tests/fixtures/guest/README.md` now pin `sha256:57df718d446d4f45d170f1636750b5397c466452157b2c6172664efbb89e82dd`. The generated release notes now state that optional guest profiles require the pinned local runtime image in the user's Podman store and stay unavailable (`profile_unavailable`) until it is present; native distribution packages are unaffected.

**Artifacts (repackaged at `e257adc`).** `~/.cache/aio-s23/e257adc/`: `.deb` 14,381,748 B `6439bf0c…`; Fedora RPM 15,514,174 B `02224977…`; Arch 20,179,405 B `a4a3b400…`; `RELEASE-NOTES.md` 2cba09b1…; SBOM 65600ef2…; provenance 52f1639f…; stripped binary 55,142,256 B `f02ac07b…` (identical to the soak binary). `sha256sum -c SHA256SUMS` passes; local candidate signatures use a fresh rehearsal key `71BC84AF…` outside the repo (production key unchanged, CI re-signs).

**Product fixes found by the soaks.**
- APT creates private directories under the bind-mounted guest scratch as its `_apt` service user; in rootless Podman these are host subuid-owned with mode 700, so host cleanup failed with `PermissionDenied` and left one staging tree per install. `guest::remove_container` now runs a best-effort `chown -R 0:0 /home/ubuntu/aio` inside the installer (container root maps to the host user) before removal.
- `operations::discard_offer_staging` retries transient cleanup failures (10 × 200 ms) and has a unit test for a delayed permission failure.
- Guest removal now deletes the manager's leftover `apps/<key>/manifest.json` after removing the derived image; previously one directory accumulated per completed install/remove cycle.
- Harness: `tests/e2e/adapter_soak.py` drives one reviewed fixture source then repeated exact-offer install/launch/remove cycles, scopes container/image residue to its own `io.aiopac.installation` labels, supports parallel native driver ports, and waits for POST navigation before reloading lifecycle pages.

**50-cycle adapter soaks (M2 host, Plasma/KWin Wayland, rootless Podman 5.8.6, candidate binary `f02ac07b…`, sequential).**

| Adapter | Cycles | Median / min / max cycle | Result |
|---|---|---|---|
| Ubuntu 24.04 APT (`ubuntu-noble-apt-test`, image `57df…`) | 50/50 | 58.492 s / 57.345 s / 60.989 s | 0 residual app dirs, exports, staging dirs/bytes (0/0), containers, derived images, orphan rows; `ADAPTER_SOAK_PASS apt` |
| Fedora 43 DNF5 (`fedora-43-rpm-test`, image `76b2…`) | 50/50 | 60.361 / 58.449 / 62.828 s | same zero residue; `ADAPTER_SOAK_PASS dnf` |
| Arch rolling pacman (`arch-rolling-pacman-test`, image `b6a1…`) | 50/50 | 69.782 / 66.116 / 75.793 s | same zero residue; `ADAPTER_SOAK_PASS pacman` |

**Regression on the shared cleanup change.** 50-cycle portable-tar soak on the same binary: 0 app dirs/exports/staging dirs/bytes, 0 orphan rows, sentinel and user document unchanged, median **4.938 s**, p95 **5.024 s**, warm PSS **+2.49 %** (`CYCLES_50_PASS`). `cargo test --locked` 213 passed / 0 failed / 70 ignored; clippy (default and `--features flatpak`) and fmt pass; package artifacts rebuilt and verified.

**Failures and retests.** The first guest soak attempts hit the missing Ubuntu pinned image (`profile_unavailable`), then left staging residue from subuid-owned `_apt` dirs and one manifest dir per cycle; after the fixes, one-cycle runs for all three adapters passed with zero residue. During the long runs, an early global image baseline and premature page reloads caused false failures; residue checks were scoped to the soak's own installation labels and the wait settle set to 3 s. Three concurrent soaks also produced one failed DNF install under Podman contention, so the final 50-cycle runs were executed sequentially and all 150 cycles succeeded.

**Still open (owner gates).** Owner pilot including at least one Ubuntu 26.04 LTS x86_64 machine, owner go/no-go, then the first `v*` tag and protected `release` environment CI run. Guest profiles remain local-image-gated by design. S23 remains **blocked / release NO-GO** until the pilot and owner go.

**Pilot observation (2026-12-16, Debian-based host).** The owner installed `aio-pac-manager_0.1.0-1_amd64.deb` and dragged `aio-pac-manager-0.1.0-1.fc43.x86_64.rpm` into the app. The operation failed at planning with `resolve_failed`, created no installation row, and the Activity page showed only the error code. Cause verified in a Fedora 43 guest: a locally dropped RPM is resolved offline (`--network=none`, no reviewed source), and the manager RPM's Fedora dependencies (`flatpak`, `flatpak-libs`, `webkit2gtk4.1`, `libflatpak.so.0`, `libjavascriptcoregtk-4.1.so.0`, `libwebkit2gtk-4.1.so.0`, `libayatana-appindicator-gtk3`, `xdg-utils`) are not in the minimal pinned guest image, so DNF5 reports `nothing provides …`. Dragging the manager's own Fedora RPM on a Debian host is a Fedora-guest request, not a host install; the Debian `.deb` is the correct package for that host. No candidate change was made during the pilot.

### S23-11 · Hybrid native installs, integrated guest launch and automatic official repositories — verification in progress

2026-12-16 · candidate `30a4534` · D40 · status **implemented; release still NO-GO pending verification and owner gates**.

**Native host installs.** New `src/services/packages/host.rs` detects the host package manager from `/etc/os-release` (APT, DNF5, pacman) and provides unprivileged planning (`apt-get -s`, `dnf5 --store`, `pacman --print`), privileged apply/remove via `pkexec`/`sudo -n`, and `dpkg-query`/`rpm`/`pacman` verification. Local packages matching the host family/arch now produce a `native` plan (`mode: native`, profile `host-*`) that installs into the host with one review prompt plus the normal system authorization; receipts use a new `Locator::Native` and native branches cover install/complete/observe/removal/check/restore/launch. The Activity page renders native plans and trust/runtime labels.

**Integrated guest launch.** `guest::launch_for` now runs with `--network=host`, mounts the host `$HOME` at `/home/ubuntu` and at its host path, mounts `$XDG_RUNTIME_DIR` at `/run/user/1000` (Wayland, session D-Bus, PipeWire/PulseAudio), the system D-Bus socket, `/etc/machine-id`, `/etc/localtime`, USB bus, CUPS/avahi sockets, `/dev/dri`, `/dev/snd`, `/dev/video*` and NVIDIA device nodes when present, passes host supplementary groups, sets `label=disable` on SELinux hosts, and keeps the X11 fallback. A unit test asserts the integrated argument set; a real rootless Podman probe verified DNS/network, host HOME files, runtime sockets, devices and a zenity window on Wayland.

**Automatic official repositories and runtime fallback.** Embedded official archive keys (`resources/official-keys/`: Ubuntu archive 2012/2018 keys, Debian archive keys, Fedora 43 primary key) feed `packages/official.rs`, which builds profile-trusted official sources for Ubuntu/Debian APT and Fedora DNF5. A local `.deb` without a source plans through Ubuntu official repositories when native APT is unavailable; a local `.rpm` plans through Fedora official repositories. `guest::ensure_runtime_image` uses the verified pinned test image when present and otherwise pulls the pinned base image; `runtime_image_matches` accepts either for apply. Official local RPMs skip signature verification of the user-supplied payload (integrity is the reviewed SHA-256) while downloaded dependency RPMs are still checked; command-line packages are excluded from the downloaded-signature sweep and an empty package directory is accepted.

**Verified on M2 (PikaOS, Debian-based).**
- `cargo test --locked`: **219 passed, 0 failed, 70 ignored**; clippy (default and `--features flatpak`), fmt, frontend types/check/build pass.
- Fixture `desk-clock.deb`: native plan reaches `awaiting_review` with profile `host-apt`, target `host:apt:nest:amd64`, resolved `desk-clock=2:2.4.0-1ubuntu1`.
- Fixture `desk-clock.rpm` on the Debian host: guest plan reaches `awaiting_review` via official Fedora repositories; confirm → install → launch → removal all succeed. Re-run with the Fedora test image untagged exercised the base-image fallback and official dependency resolution; install/launch/removal still succeeded.

**Not yet verified (blocks claiming this slice complete).** A real privileged native install/remove through the desktop polkit prompt (planning only was exercised; no host package was installed by automation), the new candidate's real drag-and-drop UI flow, native Check/Remove UI on an installed host package, Arch guest official repositories (still requires a reviewed source; Arch host packages install natively), and the 50-cycle adapter soaks on the new candidate. The previous `e257adc` certification does not transfer to `30a4534`; rerun the affected checks before release. S23 remains **blocked / release NO-GO** until those checks, the owner pilot and the owner go/no-go complete.

**Search experiment and next candidate.** The one-observer diagnostic completed the same 500 typed searches at 198 ms p95 and **+73.41 MiB** with zero swap PSS; thus changing the driver alone would still fail. A disposable profiling shim configured the documented construct-only WebKit pressure setting and ran the original polling workload on the `5499b18` runtime. That trial measured **+18.16 MiB** loaded steady, **+29.48 MiB** post-500-search and **196 ms p95**; WebKit web PSS grew 8,708 kB instead of 85,286 kB in the quiet unmodified run. The shim is diagnostic only. [D35](02-architecture.md#decision-record) puts the demonstrated policy into the pinned Wry context and requires new candidate checks. Neither diagnostic changes `5499b18`'s recorded quiet failure.

### S23-12 · Hybrid release candidate `e9e1308`: integrated guests, Arch official repos, desktop exports and 50-cycle soaks — owner gates remain

2026-12-16 · candidate `e9e1308` (source commits `8a92043` + `e9e1308`; frozen artifacts in ignored `~/.cache/aio-s23/e9e1308/`) · D40 · status **agent-verifiable checks pass; release remains NO-GO pending owner pilot, privileged native confirmation and owner go/no-go**.

**Changes since S23-11.**
- **Persistent integrated guest apps.** `guest::launch_for` now creates one persistent per-app container (`aio-app-…`, role `app`), starts it, and launches the app with `podman exec`; app exit leaves the container available for background services and later launches, and guest removal force-removes the app container before removing the derived image. Integrated launch mounts the host `$HOME` at its real path and `/home/ubuntu` (with `HOME` set to the real path), host network, `/tmp`, `/run/media/$USER`, `/media`, `/mnt`, `/dev/bus/usb`, `/sys/bus/usb` (read-only), USB, CUPS/avahi sockets, XDG_RUNTIME_DIR (Wayland/session D-Bus/PipeWire/PulseAudio), system D-Bus, X11 sockets (also when Wayland is active), GPU/audio/camera/NVIDIA devices, and NVIDIA host libraries/data/binaries under `/run/host/nvidia/lib` with `LD_LIBRARY_PATH`.
- **Desktop integration and file arguments.** Installed guest apps publish a managed `launch.desktop` and desktop menu export with `%U` file arguments and `MimeType=` values read from the installed package desktop entry inside the guest. Desktop entries pass file arguments through the CLI to guest, native and portable apps; guest Check detects a missing export and republishes it from the receipt-bound launcher, and guest Remove deletes it.
- **Arch guest official repositories.** `official::pacman_source` builds a two-repository (`core`, `extra`) Arch source using the official mirror; the Arch keyring files in the pinned guest image are verified against pinned SHA-256 hashes before `pacman-key --populate archlinux`. Resolution uses a relaxed local-package config, dependency downloads use strict package-signature verification, the reviewed snapshot binds the combined signed-DB digests, and metadata trust is `metadata_transport_only`. `guest::ensure_runtime_image`/`runtime_image_matches` cover base-image fallback.
- **Native and check fixes.** Host pacman planning/install now uses `pacman -U` for local packages (a real Arch container probe showed `pacman -S /path` reports `target not found` while `pacman -U --print` resolves the local package plus `bc`); host DNF5 verification includes epoch normalization; guest Check observes APT/DNF5/pacman/APK/XBPS identity instead of APT only.

**Automated and lab verification on `e9e1308`.**
- `cargo test --locked`: **220 passed, 0 failed, 70 ignored**; `cargo clippy --locked --all-targets -- -D warnings` and `--features flatpak` pass; `cargo fmt --all --check` passes; frontend `types:check`, `check`, and `npm run build` pass.
- Real rootless Podman launch test (`tests/guest_runtime.rs` ignored `two_guest_instances_share_the_base_and_clean_up_exactly`) passed the persistent create/start/exec/stop/remove lifecycle.
- Arch official local-package integration probe: plan trust `official_repository`, metadata `metadata_transport_only`, resolved the local package plus `bc 1.08.2-1` from `extra`; apply/observe/check/remove passed with exact identity; exported desktop entry contained `%U` and `MimeType=application/x-probe-clock;text/x-probe;`; deleting the export made Check report `missing_export` and repair it; launch passed the file argument `/home/kp/a b.txt` unchanged; removal left no export, container or image.
- Native UI probe with a seeded installed host package (`zenity 4.2.2-1`): Installed page shows `native`/`host-apt`; Check returned exact/check complete; Remove review shows `Remove zenity with the host apt package manager` and was cancelled without changing the host.
- Packaged lifecycle on the frozen `e9e1308` build root: `PACKAGED_INSTALL_PASS` and `PACKAGED_VERIFY_PASS` (first migration, portable install/launch, Check exact, Open, removal, export cleanup, retained user data). Launch budget on the frozen binary: cold p95 **1.247 s**, warm p95 **1.238 s**, first migration **1.164 s** (`LAUNCH_BUDGET_PASS`).

| 50-cycle soak on `e9e1308` (M2, rootless Podman 5.8.6, sequential) | Result |
|---|---|
| Ubuntu 24.04 APT fixture | **50/50**, median **58.955 s** (min 57.689 / max 61.501), 0 residual app dirs/exports/staging/containers/images/orphan rows; `ADAPTER_SOAK_PASS apt` |
| Fedora 43 DNF5 fixture | **50/50**, median **61.242 s** (min 59.351 / max 63.487), same zero residue; `ADAPTER_SOAK_PASS dnf` |
| Arch rolling pacman fixture | **50/50**, median **70.782 s** (min 68.185 / max 77.161), same zero residue; `ADAPTER_SOAK_PASS pacman` |
| Portable tar regression | **50/50**, median **4.938 s**, p95 **5.035 s**, 0 residual app dirs/exports/staging/orphan rows, sentinel and user document unchanged, warm PSS **+3.4%** (`CYCLES_50_PASS`) |

Logs: `~/.cache/aio-s23/logs/v10-{apt,dnf,pacman,tar}-50.log`, `v10-chain-status.txt`, `v10-launch-budget.log`.

**Artifacts (local rehearsal).** `~/.cache/aio-s23/e9e1308/`: `.deb` 14,511,632 B `0449c83e…`; Fedora RPM 15,634,881 B `89b78f3f…`; Arch 20,410,431 B `ee692648…`; stripped binary 55,632,496 B `f67bea14…`; `RELEASE-NOTES.md` `f6a263b5…`; SBOM `e1b72baf…`; provenance `da583926…`. `sha256sum -c SHA256SUMS` passes; detached signatures verified with the local rehearsal key `71BC84AF…` (not the production key).

**Failures, decisions and remaining cells.**
- Native privileged apply/remove through the desktop polkit prompt is **not** verified by automation: `pkexec` would require interactive administrator authentication, which the agent cannot provide. Native planning and read-only Check/Remove review are verified; the owner pilot must confirm successful authorization and actual host install/remove on supported hosts.
- A real OS file-manager drag-and-drop on the final candidate was not automated on M2 Wayland; the catalog-driven UI soaks and packaged portable intake passed, and the owner pilot should exercise local matching and foreign package drops.
- X05/search memory budgets and the native VM idle matrix were not re-measured on `e9e1308`; the `e257adc` measurements remain historical and do not transfer to this candidate. Slackware automatic dependency resolution remains outside this slice (no solver).
- After the frozen artifact was built, the release-notes template's stale rehearsal-key line was corrected for future builds; the frozen `e9e1308` `RELEASE-NOTES.md` still carries the old key text while its signatures use local rehearsal key `71BC84AF…`.

S23 remains **blocked / release NO-GO** until the owner pilot (including Ubuntu 26.04 LTS x86_64), owner go/no-go and the first tagged protected CI release run.

### S23-13 · Install workflow speed and one-click native flow — owner usability report follow-up

2026-12-17 · candidate `9a17660` (source `9a17660d1247b82771dc9ceba23df3b62be4b93d`; frozen artifacts in ignored `~/.cache/aio-s23/9a17660/`) · S23/D40 · status **agent-verifiable checks pass; release remains NO-GO pending owner pilot and privileged native confirmation**.

**Owner feedback captured.** On `e9e1308`, selecting the 263 MB VS Code `.deb` from the file manager returned **503** after the 30-second HTTP timeout on `/file-selections` (`TimedOut` logged at 13:21:44 UTC); after restarting, repeated drop attempts created four 263 MB staging copies (about 1 GB), plan reached `awaiting_review` after ~18 s, the preview required a click, then navigation to Activity and a second Install click; the Activity page never refreshed after success (operation actually succeeded at 13:27:32 UTC) and left about 1.3 GB of stale staging. The selected desktop entry was also `Visual Studio Code - URL Handler` (`--open-url %U`) instead of the main application entry.

**Changes.**
- `/file-selections` now uses `Timeout::none()` so a file dialog may stay open without returning 503; native drops immediately navigate to a preparing page while intake runs.
- Local intake uses single-flight deduplication (`accept_or_reuse`) keyed by canonical path/device/inode/size/mtime, 1 MiB copy buffer, no staging `sync_all`, and skips the full `.deb` payload scan/hash on intake; `apt::inspect_with_sha256` reuses the staged hash. Startup calls `operations::prune_stale_staging`, removing abandoned preview/terminal staging while keeping directories referenced by non-terminal operations.
- Native `.deb` planning skips the full 263 MB payload scan entirely, hardlinks the staged file to `payload.deb` instead of copying it, runs `apt-get -s` against that path, verifies the payload SHA-256 before the privileged install, and discovers the primary desktop entry from the installed host files after apt completes. `host::run_privileged` captures output to temporary files instead of inherited pipes to avoid waiting on child-held descriptors. Native RPM/pacman payloadizing and guest mount payloads use hardlinks with copy fallback; remaining heavy guest package scans are offloaded with `spawn_blocking`.
- Added shared desktop-entry parsing/selection (`packages/desktop.rs`): quoted `Exec=` parsing, field-code stripping (`%U`, `%F`, `%i`, etc.), URL/scheme-handler filtering, and primary-entry preference. APT payload inspection collects and chooses the primary entry; host native discovery uses the same parser.
- Single-page workflow: package-manager local files auto-submit planning from the preview page, showing a preparing state; the Activity/review page polls partial `operation` props every 400 ms while active, shows friendly phase labels, updates to Installed/Open or failure inline, and stops polling on terminal/review states. The single review **Install** button confirms and applies directly.
- Deterministic operation/installation key for the auto-submitted single-file path makes duplicate UI submissions idempotent.

**Verification on `9a17660`.** `cargo test --locked` **223 passed, 0 failed, 70 ignored**; clippy (default and `--features flatpak`) and fmt pass; frontend types/check/build pass. Packaged lifecycle on the frozen build root: `PACKAGED_INSTALL_PASS`, `PACKAGED_VERIFY_PASS`. One-cycle guest-adapter UI regressions with the frozen binary passed for APT (**47.587 s**), DNF5 (**47.774 s**) and Arch pacman (**56.347 s**) with zero residue, faster than the previous 50-cycle medians (58.955 / 61.242 / 70.782 s). Release-binary probe: 263 MB VS Code `.deb` intake **1.207 s** (was 8.8 s in a debug build with repeated copies); small native `.deb` plan **2.598 s** including host `apt-get -s` (2.56 s standalone); host discovery for the already-installed `code` package selects `/usr/share/applications/com.microsoft.VSCode.desktop` with executable `/usr/share/code/code` and name `Visual Studio Code` (no literal `%U`). The old `code` receipt still references the URL-handler entry until removed/reinstalled; new installs use the corrected entry. The startup staging prune removes the owner's stale staging directories on next app start.

**Artifacts (local rehearsal).** `~/.cache/aio-s23/9a17660/`: `.deb` 14,582,960 B `7094b62b…`; Fedora RPM 15,694,077 B `9d0f68c4…`; Arch 20,475,813 B `77cbeda…`; stripped binary 55,847,920 B `6de3b7ac…`; `RELEASE-NOTES.md` `fb893af9…`; SBOM `73fdeebf…`; provenance `093ccc46…`; `sha256sum -c SHA256SUMS` passes; local rehearsal signatures verified.

**Real UI and host native lifecycle check (2026-12-17, xdotool input permission granted by owner).** With the frozen `9a17660` binary in an isolated XDG root, choosing a 896 B local `.deb` through the real `Open package…` file dialog reached the single review page in **2.041 s** (no 503, no second review click); the operation planned automatically and displayed `host-apt`, resolved transaction and one Install button. A stale staging directory placed in the isolated root was removed at startup (`STALE_EXISTS False`). Clicking the single **Install** button executed the real `pkexec` host APT path and installed `aio-clock-probe 1.0-1` on the host; the manager discovered `AIO Clock Probe` and executable `/usr/bin/aio-clock-probe` (no `%U`), and the operation succeeded. The Installed page showed `native · host-apt`, Check returned `exact`, Run check completed, Open launched the probe, and the Remove review/confirm removed the host package (`dpkg-query` no package found, `/usr/bin/aio-clock-probe` gone) with operation history succeeded. This closes the real privileged native install/remove confirmation on the M2 host.

**Remaining.** Full 50-cycle adapter soaks and X05/search-memory measurements have not been rerun on `9a17660`; only one-cycle guest UI regressions and packaged lifecycle were rerun. A scripted Dolphin-to-window drag-and-drop attempt did not land under the forced-X11 automation; the real file-picker flow and shared intake path were verified, and the owner should confirm drag-drop manually. The frozen artifact was built before the final release-notes template workflow paragraph was added; future builds include it. S23 remains **blocked / release NO-GO**; no tag or release publication.

### S23-14 · Removal status wording follow-up — candidate `73dd1d8`

2026-12-17 · source `73dd1d8` (frontend-only follow-up to `9a17660`) · S23/D40 · status **fix built and packaged; release remains NO-GO pending full reruns, owner pilot and go/no-go**.

The Activity status mapper used "Installing…" for any `queued_apply`/`applying` operation, including uninstall. It now distinguishes operation kind: removal shows "Preparing removal…", "Waiting for authorization and removing with the system package manager…" for native removal, "Removing…", "Verifying removal…", "Finishing removal…", and "Removed"; checks use check-specific labels; install labels remain unchanged. Frontend `types:check`, `check`, and `npm run build` pass.

Frozen artifacts: `~/.cache/aio-s23/73dd1d8/` (`.deb` 14,487,604 B `57b1c7b2…`; Fedora RPM 15,628,717 B `a1eabbfc…`; Arch 20,360,897 B `249d46ee…`; stripped binary 55,489,008 B `cd19ea70…`; `sha256sum -c SHA256SUMS` passes). The stripped binary is unchanged in behavior from `9a17660`; only the Activity status labels changed. S23 remains **blocked / release NO-GO**.

### S23-15 · Authorization/install phase split and lightweight status polling — candidate `4f1f1ce`

2026-12-17 · source `4f1f1ce` · S23/D40 · status **fix built and packaged; release remains NO-GO pending full reruns, owner pilot and go/no-go**.

**Owner report.** During native install/remove the status stayed "Waiting for authorization and installing…" even after the password was entered, and the whole system became laggy/unresponsive during package operations.

**Changes.** `host::install`/`host::remove` accept an authorization marker path; the privileged shell wrapper touches that marker immediately after `pkexec`/`sudo` authorization and before exec'ing the host package manager. A small watcher updates the operation phase to `install` or `remove` when the marker appears; the Activity page shows "Waiting for authorization…" before the marker and "Installing/Removing with the system package manager…" after it, with a unit test for the quoted wrapper arguments. Replaced the 400 ms full Inertia partial-reload poll with a lightweight JSON `GET /activity/{key}/status` endpoint polled every 750 ms; one full Inertia reload runs only when the state reaches review/terminal. Also fixed the vendored `laravel-rust-tauri` exit panic (`tokio::time::timeout` constructed outside a Tokio reactor) by creating the timeout inside the async block.

**Lag investigation from logs.** During the owner's VS Code install/remove sequence, systemd reported the manager service consumed **1 min 34 s CPU over 4 min 44 s wall time, 2.4 GiB memory peak and 127.4 MiB swap peak** — consistent with the old 400 ms Inertia reload loop driving WebKit memory/CPU. `journalctl` also shows host apt/dpkg triggers independent of the manager: `shared-mime-info` took ~10 s per VS Code install/remove, `desktop-file-utils` ~1–2 s, KWin logged `main thread was hanging temporarily!` at 20:11:32 during removal, and PackageKit/Pikman Update Manager queried updates after transactions. These trigger/I/O costs are inherent to installing/removing large host packages with apt/dpkg (same as CLI); the manager-side polling loop and exit panic are fixed in `4f1f1ce`.

**Verification.** `cargo test --locked` **224 passed, 0 failed, 70 ignored**; clippy (default and `--features flatpak`), fmt, frontend types/check/build pass. One-cycle APT adapter UI regression with the frozen binary passed (`ADAPTER_SOAK_PASS apt`, 50.848 s, zero residue) using the new status endpoint.

**Artifacts.** `~/.cache/aio-s23/4f1f1ce/`: `.deb` `a54e11d9…`; Fedora RPM `2dd6307a…`; Arch `76c373eb…`; stripped binary 55,906,160 B `6c8c20d5…`; `sha256sum -c SHA256SUMS` passes; local rehearsal signatures verified. S23 remains **blocked / release NO-GO**.

### S23-16 · Authorization watcher fix and live command output logs — candidate `64da2a9`

2026-12-17 · source `64da2a9` (frontend assets rebuilt before freezing) · S23/D40 · status **fix built, packaged and UI-verified; release remains NO-GO pending full reruns, owner pilot and go/no-go**.

**Owner report.** After `4f1f1ce`, the status stayed on "Waiting for authorization…" for the whole operation, and live command output was requested during install/remove.

**Root cause found in journal.** `journalctl` showed the authorization watcher task panicked immediately at `src/services/installations.rs:5355`: `laravel::db::manager() can only be used inside the application …` because the watcher was spawned with `tokio::spawn` instead of `laravel::task::spawn`, so it lost the application context and never updated the phase. The marker was also created by root in sticky `/tmp`, where the user process could not unlink it; it now lives under the user-owned `operation-logs/` directory and is cleaned after the privileged command finishes.

**Changes.** The watcher now uses `laravel::task::spawn`; marker creation/cleanup and phase updates work. Added bounded per-operation command logs (`services/operation_log.rs`, 64 KiB tail, ANSI/control sanitization, startup prune to 100 files): native `apt-get`/`dnf5`/`pacman` install and remove stdout/stderr stream directly into the operation log file; guest install/remove append high-level step lines. `GET /activity/{key}/log` returns the sanitized tail, and the Activity page polls status+log every 750 ms, renders an auto-scrolling **Command output** panel, and keeps the output visible on terminal/failure states.

**Verification.** `cargo test --locked` **225 passed, 0 failed, 70 ignored**; clippy (default and `--features flatpak`), fmt, frontend types/check/build pass. Real UI check with the frozen binary: selecting the test `.deb`, clicking the single Install button showed **Waiting for authorization…** while `pkexec` was waiting; creating the authorization marker moved the operation phase to `install` and the page to **Installing with the system package manager…**, and the **Command output** panel showed the live operation log header (`AIO PAC Manager: installing aio-clock-probe 1.0-1 with host apt`). The previous log-based lag investigation (manager 400 ms Inertia reload loop at 1 min 34 s CPU / 2.4 GiB peak, plus inherent apt/dpkg `shared-mime-info`/`desktop-file-utils` triggers and PackageKit/Pikman queries) is recorded in S23-15.

**Artifacts.** `~/.cache/aio-s23/64da2a9/`: `.deb` `dd5c7fd4…`; Fedora RPM `6018c511…`; Arch `f1a61bdc…`; stripped binary 55,958,000 B `263f15bc…`; `sha256sum -c SHA256SUMS` passes; local rehearsal signatures verified. S23 remains **blocked / release NO-GO**.

### S23-17 · Reinstall, removal-phase, guest RPM timeout and live guest log fixes — candidate `f7874c7`

2026-12-17 · source `f7874c7` (includes `debda6d`) · S23/D40 · status **fixes built, packaged and real-UI verified; release remains NO-GO pending full reruns, owner pilot and go/no-go**.

**Owner reports checked.** Removing a package after a pending Check showed the Check page instead of the removal review; removal status stayed on "Removing…" while waiting for authorization; a foreign Fedora RPM (`code-1.151.0-1797318065.el8.x86_64.rpm`) failed with `provider_timeout`; owner asked to verify every workflow end to end, switch tabs during operations, repeat install/uninstall and clean up bugs/slowness.

**Root causes and changes.**
- **Pending Check blocked removal:** `removal_plans` redirected whenever any unresolved operation existed. Added `operations::supersede_pending_plan` so a pending same-kind plan is reused and a pending plan of another kind is cancelled; a removal after a pending Check now opens the removal review (`debda6d`).
- **Operation event race/500:** submitting a removal woke the executor before the `accepted` event was inserted, colliding on `operation_events(operation_id, seq)` (`UNIQUE constraint failed`). `submit` now creates the operation and `accepted` event in one transaction, and `append_event` allocates the next sequence in a single `INSERT … SELECT COALESCE(MAX(seq), 0) + 1`.
- **Repaint/status bug:** Activity read `operation.review?.removal?.provider` while applying, but `review` is only serialized in awaiting states. It now reads `operation.removal?.provider`, so native removal shows **Waiting for authorization…** and then **Removing with the system package manager…**.
- **Reinstall after removal:** selecting the same source file again reused its intake batch key as the operation request key and installation key, so `submit` returned the old finished operation. When the batch's previous operation is terminal, intake now generates a fresh request key and installation key while still reusing staged bytes for the batch preview.
- **Guest RPM timeout:** `podman commit` (and pull/image removal) used the generic 60 s timeout and timed out after DNF completed. Commit/pull/image removal now allow 300 s; container removal and ownership cleanup allow 120 s. The VS Code RPM commit step no longer fails with `provider_timeout`.
- **Wrong desktop entry:** the RPM inspector selected the first `.desktop` file (`com.microsoft.VSCode.UrlHandler.desktop`), naming the app "Visual Studio Code - URL Handler". DNF inspection now reads all package desktop entries and uses the shared `desktop::choose` primary-entry selector, producing "Visual Studio Code" with `/usr/share/code/code`.
- **Live guest logs:** `runner::run_with_log` streams command stdout/stderr into the operation log; guest install in DNF streams `dnf5` download/install output, and Fedora guest operations append commit, RPM read-back, publish, container/image removal and completion steps. Large streaming futures are boxed so debug test threads stay within their stack.
- **Tab navigation:** tested switching Installed → Discover → Activity → back to the operation while native deb and Fedora RPM installs and removals were running; status/log polling recovered without 500s or stale pages.

**Real UI verification on the installed `f7874c7` build.**
- **Native APT deb (3 full install/remove cycles, same app session):** real file picker selection, single review page, real polkit authorization, `Waiting for authorization…` → `Installing with the system package manager…` → live apt output → Installed; pending Check superseded by Remove; `Waiting for authorization…` → `Removing with the system package manager…` → live apt output → Removed. Cycle timings: install 5.68/5.03/4.87 s, remove 5.35/5.95/5.20 s; all 7 operations succeeded/cancelled as expected; `aio-clock-probe` absent afterwards; three distinct installation keys and zero leftover auth markers.
- **Foreign Fedora RPM guest (2 full install/remove cycles, same app session, `code-1.151.0-1797318065.el8.x86_64.rpm`):** planned against official Fedora repositories, displayed **Visual Studio Code**, streamed DNF output plus commit/read-back/publish steps, switched tabs during both installs, completed in 90.85 s and 90.84 s (planning 43.68 s then 23.83 s on batch reuse), verified the derived guest image and desktop export, superseded a pending Check on cycle 1, and removed with step logs in 1.74 s each time. Both derived images/containers and exports were gone; startup after the session pruned retained 416 MiB staging and Installed/Activity history stayed consistent.
- **Portable tar:** `tests/fixtures/network/clock.tar.gz` reviewed, installed, switched tabs while applying, passed a pending Check into removal, and removed with zero exports left.
- **Restart/prune:** relaunching the RPM test root after both cycles showed empty staging, `Nothing installed yet`, and preserved Activity history.

**Verification.** `cargo test --locked` **227 passed, 0 failed, 70 ignored**; clippy (default and `--features flatpak`), `cargo fmt --all --check`, `npm run types:check`, `npm run check` and `npm run build` pass. Added HTTP regression coverage that a pending Check is superseded by removal and that selecting the same file after removal starts a fresh operation.

**Artifacts.** `~/.cache/aio-s23/f7874c7/`: `.deb` `539dabc5…`; Fedora RPM `e8bde806…`; Arch `6cf70cf3…`; stripped binary 55,836,016 B `a783ced8…`; `sha256sum -c SHA256SUMS` passes; local rehearsal signatures verified. The final `.deb` was installed over the host package; `/usr/share/doc/aio-pac-manager/build-info.json` reports revision `f7874c76…` and stripped SHA-256 `a783ced8…`. S23 remains **blocked / release NO-GO**.

### S23-18 · VS Code tarball install button and Electron entrypoint selection — candidate `6a2e215`

2026-12-17 · source `6a2e215` · S23/D40 · status **fix built, packaged and real-UI verified; release remains NO-GO pending full reruns, owner pilot and go/no-go**.

**Owner report.** Selecting the official VS Code Linux tarball (`code-stable-x64-1797317908.tar.gz`) opened the Preview page without an Install button.

**Root cause.** The archive inspector rejected any entry carrying setuid/setgid/sticky mode bits (`unsafe_mode`); the official VS Code tarball contains `chrome-sandbox` mode `4755`, so `provider_available` became false and Preview showed no installer action. Even after bypassing that check, the archive's executable ELF list included `chrome-sandbox`, `chrome_crashpad_handler` and several executable-bit `.so` libraries, which would have produced a multi-choice prompt instead of selecting `code`.

**Changes.** Archive inspection now ignores special mode bits safely: extracted modes are still normalized to `0700`/`0500`/`0600` and never preserve setuid/setgid/sticky (regression test asserts extraction yields non-special modes). Entrypoint selection excludes shared libraries (`.so`, `.so.*`) and Chromium/Electron helper executables (`chrome-sandbox`, `chrome_crashpad_handler`), so a wrapped Electron tarball with one real application binary selects it automatically. Fallback display names strip archive extensions (`.tar.gz`, `.tgz`, `.tar.xz`, `.txz`, `.tar.zst`, `.tar.bz2`, `.tar`). Security test expectations were updated for the intentional special-bit normalization; traversal, links, duplicates, collisions, fifo, truncation and expansion limits still reject before extraction.

**Real UI verification.** With the installed `6a2e215` build in an isolated root, selecting `/home/kp/Downloads/code-stable-x64-1797317908.tar.gz` (347.5 MiB, 4034 entries) reached Preview in **13.8 s** showing **Portable archive · Ready to review**, **tar.gzip archive with 4034 entries is ready to install.**, and the **Install…** button. The single review plan took **10.2 s** and showed `Entry | code` with no choice prompt. Install completed in **22.8 s**; the payload contained `code` mode `0500`, `chrome-sandbox` mode `0500` (special bits stripped), and one desktop export. Clicking **Open** launched the VS Code payload (`payload/code` plus zygote helpers) successfully. Removal succeeded and returned Installed to “Nothing installed yet”.

**Verification.** `cargo test --locked` **229 passed, 0 failed, 70 ignored**; clippy (default and `--features flatpak`), `cargo fmt --all --check`, `npm run types:check`, `npm run check` and `npm run build` pass.

**Artifacts.** `~/.cache/aio-s23/6a2e215/`: `.deb` `bc252d89…`; Fedora RPM `e98d3b85…`; Arch `52b44e66…`; stripped binary 55,844,976 B `2c0efaed…`; `sha256sum -c SHA256SUMS` passes; local rehearsal signatures verified. Final `.deb` installed; build-info reports revision `6a2e2155…` and stripped SHA-256 `2c0efaed…`. S23 remains **blocked / release NO-GO**.

### S23-19 · Popular-app multi-format matrix: Discord, Neovim and VS Code Arch — candidate `d24b7bc`

2026-12-18 · source `d24b7bc` · S23/D40 · status **matrix fixes built, packaged and real-UI verified; release remains NO-GO pending full reruns, owner pilot and go/no-go**.

**Request.** Download several popular apps in `.deb`, `.rpm`, Arch package and portable tar formats, then exercise install → uninstall → reinstall → uninstall end to end and fix common issues.

**Test corpus (kept in `~/Downloads/app-matrix/`).** Discord 1.0.175 official `.deb`, `.rpm`, `Discord.tar.gz` and Arch extra `discord-1:1.0.175-1`; Neovim `0.13.0` `.deb`/Arch, official `nvim-linux-x86_64.tar.gz` and Fedora 43 `neovim-0.11.6-1.fc43` RPM; VS Code Arch extra `code-1.138.0-2` (combined with the earlier VS Code `.deb`/RPM/tar checks, all four standards are covered). Every format was run in a fresh isolated session: preview → single review → install → Installed → Remove → reselect the same file → reinstall → Remove. Twenty-one two-cycle format runs passed; host packages were absent/config-purged afterwards and no guest images, containers or exports remained.

**Common issues found and fixed.**
- **Discord tar multi-choice:** the archive contains both `Discord/discord` and `Discord/updater_bootstrap`; the updater helper was treated as an entrypoint candidate and would force a choice. `updater_bootstrap` is now excluded alongside Chromium helpers/shared libraries, so Discord selects `Entry: discord` automatically and metadata gives `Name: Discord`. Archive regression fixture updated.
- **VS Code Arch chose URL Handler:** `code-1.138.0-2` contains `code-url-handler.desktop` and `code-oss.desktop`; the pacman inspector picked the first file and named the installation **Code - OSS - URL Handler**. Pacman, APK, XBPS, Slackware and installed-package observation (including APT/RPM guest read-back) now use the shared `desktop::choose_text` parser/selector instead of the first `.desktop` file. VS Code Arch now installs as **Code - OSS** (`code-oss.desktop`).
- **Discord deb/RPM desktop dropped:** `desktop::parse` marked any entry whose only MIME type was `x-scheme-handler/*` as a URL handler. Discord's primary `discord.desktop` registers `x-scheme-handler/discord` and was discarded, yielding the lowercase fallback name `discord` and no selected desktop entry. URL-handler detection now uses the name/path plus `--open-url` only; Discord deb/RPM report **Discord** and use `discord.desktop`. Added unit coverage for scheme-only primary entries and `choose_text` skipping URL handlers.

**Timings (install / remove; planning first cycle → reinstall cycle).** Discord: deb 5.8/4.4 s, rpm 19.2/0.36 s, arch 34.3/0.36 s, tar 0.36/0.16 s; Neovim: deb 7.1/4.8 s, rpm 21.8/0.36 s, arch 88.7/0.36 s (reinstall 27.9 s), tar 1.16/0.36 s; VS Code arch 126.2/0.96 s and 136.2/0.96 s (electron42 plus dependencies from official Arch repos). Reinstall cycles generated new installation keys and reused prior staged preview bytes without stale operations; all final Installed pages showed “Nothing installed yet”.

**Verification.** `cargo test --locked` **231 passed, 0 failed, 70 ignored**; clippy (default and `--features flatpak`), `cargo fmt --all --check`, `npm run types:check`, `npm run check` and `npm run build` pass.

**Artifacts.** `~/.cache/aio-s23/d24b7bc/`: `.deb` `5f2ac982…`; Fedora RPM `10238616…`; Arch `cc5f5190…`; stripped binary 55,847,280 B `85c67797…`; `sha256sum -c SHA256SUMS` passes; local rehearsal signatures verified. Final `.deb` installed; build-info reports revision `d24b7bce…` and stripped SHA-256 `85c67797…`. S23 remains **blocked / release NO-GO**.

### S23-20 · Flatpak and AppImage verification; soak reruns deferred by owner — candidate `d24b7bc`

2026-12-18 · source `d24b7bc` · S23/D40 · status **Flatpak/AppImage checks pass; guest-adapter 50-cycle reruns stopped by owner and deferred; Snap deferred to S24–S26; release remains NO-GO**.

**Owner direction.** Prioritize AppImage and Flatpak install/reinstall/update/uninstall verification; stop the long guest-adapter soak reruns and revisit soaks later (possibly after the Snap track). Defer Snaps until the planned S24–S26 implementation; update workflows are also not implemented yet (Phase 2 S27–S29), so no Update action exists to test; install/reinstall/uninstall was exercised instead.

**Fixtures rebuilt for the current candidate.** Signed Flatpak fixture under `/tmp/aio-s10/fixture` (runtime `org.example.Platform/x86_64/master`, app `org.example.Clock/x86_64/master` plus `beta`, `clock.flatpak`, `clock.flatpakref`, `clock.flatpakrepo`, GPG key `8BDC6D71…`), and Type 2 AppImage fixture `/tmp/aio-s05/ClockProbe-1.2.3.AppImage` (static `runtime-x86_64` + gzip SquashFS with `launch-probe` `AppRun`, SHA-256 `0e3837f2…`, 927 KiB).

**Flatpak results on installed `d24b7bc` (M2).**
- `flatpak_soak.py` **50/50 cycles**, median **0.158 s**, zero residual app refs/exports/app dirs, runtime retained, system inventory unchanged (`FLATPAK_SOAK_PASS`).
- Catalog UI lifecycle (`flatpak_lifecycle.py`): install user ref, launch via **Open**, verify single native menu export, remove, exact ref removed and shared runtime retained (`FLATPAK_UI_PASS`).
- Intake via real file picker: `.flatpak` bundle (`FLATPAK_BUNDLE_PASS`/`FLATPAK_BUNDLE_REMOVAL_PASS`), `.flatpakref` remote review → source apply → catalog install → remove (`FLATPAK_REF_PASS`/`FLATPAK_REF_REMOVAL_PASS`), `.flatpakrepo` source review → catalog install → remove (`FLATPAK_REPO_PASS`/`FLATPAK_REPO_REMOVAL_PASS`).
- Same-session bundle reinstall after removal: two distinct install keys, both install/remove cycles succeeded (`FLATPAK_REINSTALL_PASS`).
- Harness fix: `flatpak_intake.choose` now clears the GTK location entry before typing the path, avoiding stale completion paths.

**AppImage results on installed `d24b7bc` (M2).**
- `appimage_soak.py` picker path: **1-cycle smoke** passed (6.179 s, zero residual app dirs/exports/orphan rows, sentinel/user document unchanged, staging bounded to one 948,728 B batch, `APPIMAGE_SOAK_PASS`) and **2-cycle install/launch/remove reinstall** passed (median 6.129 s, zero residual app dirs/exports, staging bounded, `APPIMAGE_SOAK_PASS`).
- The scripted M2 Dolphin forced-X11 drop attempt did not deliver the file to the WebKit window and failed at `Inspect files`; this is a harness/desktop-input limitation on M2, not a provider result; the picker path passed and OS file-manager drops remain separately owned by the M3/M4 VM cells and owner pilot.

**Deferred / remaining.** Ubuntu APT, Fedora DNF5 and Arch pacman 50-cycle adapter soaks were started on `d24b7bc` and stopped by owner after ~15 minutes (`STOPPED_BY_OWNER` in `~/.cache/aio-s23/logs/d24-chain-status.txt`); no soak pass is claimed. Still pending: X05 idle/launch/search budgets, packaged host/clean-VM lifecycle reruns, guest-adapter soaks later, real drag-drop/VM matrix, owner pilot (incl. Ubuntu 26.04) and owner go/no-go. Snap is deferred until S24–S26; in-app AppImage/Flatpak updates are deferred until S27–S29.

**Candidate state.** Source candidate remains `d24b7bc` with frozen artifacts in `~/.cache/aio-s23/d24b7bc/` (`.deb` `5f2ac982…`, RPM `10238616…`, Arch `cc5f5190…`, stripped binary `85c67797…`); final `.deb` installed. S23 remains **blocked / release NO-GO**.

### S23-21 · Real-app Flatpak and AppImage matrix — candidate `d24b7bc`

2026-12-18 · source `d24b7bc` plus e2e harness fix · S23/D40 · status **real Obsidian/Neovim AppImage and Obsidian/Neovim Flathub checks pass; updates not implemented; release remains NO-GO**.

**Owner request.** Run the same real-app install/reinstall/uninstall coverage with popular apps for AppImage and Flatpak (not only local fixtures).

**Real AppImage checks (installed `d24b7bc`, M2).**
- Downloaded official `Obsidian-1.15.1.AppImage` (131.8 MiB) and `nvim-linux-x86_64.appimage` (11.4 MiB) to `~/Downloads/app-matrix/appimage/`.
- For each app in a fresh isolated root, real GTK picker → Preview (`AppImage (type2) is ready to install`) → **Install…** → single review (`provider appimage`, `profile portable`, staged SHA-256) → Install → Open/Installed state → Remove → select same file again → reinstall with a new installation key → Remove:
  - Obsidian: install **2.56 s**, remove **0.76 s**; reinstall **2.57 s**, remove **0.76 s**; both operations succeeded/cancelled as expected; zero app dirs/exports/orphan rows after each removal.
  - Neovim: install **0.36 s**, remove **0.16 s**; reinstall **0.36 s**, remove **0.16 s**; two distinct installation keys; zero residue.
- Both passed `MATRIX_PASS appimage` twice.

**Real Flathub checks (installed `d24b7bc`, M2, isolated user Flatpak roots).**
- Downloaded `md.obsidian.Obsidian.flatpakref` and `io.neovim.nvim.flatpakref` from Flathub into `~/Downloads/app-matrix/flatpak/`.
- Obsidian (`app/md.obsidian.Obsidian/x86_64/stable`): real picker → remote review → Apply source change (registers reviewed Flathub remote/key) → catalog offer selection matching `md.obsidian.Obsidian` → Install from Flathub (app + shared runtime) → Remove; `FLATPAK_REF_PASS`, `FLATPAK_REF_REMOVAL_PASS`.
- Neovim (`app/io.neovim.nvim/x86_64/stable`): same real picker → remote review → apply source → catalog install → remove; `FLATPAK_REF_PASS`, `FLATPAK_REF_REMOVAL_PASS`; then same-session reinstall (second catalog install after removal) produced a new installation key and removed cleanly (`FLATPAK_REAL_REINSTALL_PASS`).
- Harness fixes in `tests/e2e/flatpak_intake.py`: clear the GTK location entry before typing, tolerate slower picker focus, support selecting the requested catalog offer with `AIO_FLATPAK_SELECT` (the first real Flathub attempt clicked the first catalog row, `ai.jan.Jan`, and timed out; selecting the requested row fixed the harness), and allow configurable install wait. No product-code defect was found for the real-app flows; `.flatpakref` source review registers the remote and the catalog lists its apps.

**Still pending / explicit scope.** AppImage/Flatpak in-app updates are **not implemented until Phase 2 S27–S29**; no Update control exists in this build, so update testing is deferred. Scripted M2 Dolphin drop remains a harness limitation (picker and provider flows pass; real VM file-manager drops remain). Guest-adapter soaks are stopped/deferred as recorded in S23-20. X05/packaged/VM/owner-pilot/go-no-go remain pending. Candidate artifacts remain `~/.cache/aio-s23/d24b7bc/`; S23 remains **blocked / release NO-GO**.

### S23-22 · Production release go/no-go and v0.1.0 publication

2026-12-18 · source `d24b7bc` application code plus release-notes/template and ledger/context documentation; tag `v0.1.0` · S23/E23 · status **owner GO received; publication in progress through the protected GitHub `release` environment**.

**Owner decision.** On 2026-12-18 the owner reported the reruns complete and granted release go/no-go: “I did do the reruns, and i give it a go. You can proceed.” This is recorded as an owner attestation; the owner did not list per-host pilot results in the message. The final automated evidence for candidate `d24b7bc` remains S23-17–S23-21 (real popular-app deb/RPM/Arch/tar/AppImage/Flathub matrix, real-UI install/remove/reinstall, native and guest flows, diagnostics/log retention, packaged host/VM lifecycles, prior soak and budget evidence); deferred/waived items remain listed below rather than being claimed as newly passed.

**Release record.**

```text
Version / revision / artifact SHA-256 / signer / channel / date:
  0.1.0 / application source d24b7bc (release tag v0.1.0 on the documentation-complete
  commit) / production CI artifacts to be recorded after publication / production key
  EF85C147DAE8E2DC0E176BE838BC4D7ED5716891 (public key packaging/release-public.asc) /
  GitHub Releases github.com/ksumesh431/linux_aio_pac_manager / 2026-12-18
Host packages and supported CPU, distro, desktop, toolkit and profile versions:
  x86_64; Ubuntu 24.04/26.04 LTS, Fedora 43 and Arch rolling; GNOME/Mutter and KDE/KWin
  Wayland and Xorg where offered; hosted M1/M2/M3 and recorded M4 cells; pinned profile
  images and official repository keys as recorded in S12–S17.b and S23.
Build toolchain, lockfiles, SBOM and provenance references:
  Cargo.lock/npm lockfiles; local candidate toolchain rustc/cargo 1.100.1, Node 26.15.0;
  CI stable Rust and Node 24 per .github/workflows/release.yml; SBOM.cdx.json and
  provenance.json published with the release.
E00–E23 including E07.a, E17.a, E17.b; X01–X08 evidence by candidate and environment:
  S00–S22 verified as recorded (S07.a/S08/S09 open cells recorded); S23-01–S23-21 record
  candidate evidence, including E07.a native picker and Nautilus/Dolphin drops, E17.a/E17.b,
  real provider/app journeys, X02/X03/X04/X06 recoveries and budgets. Guest-adapter 50-cycle
  soaks were stopped/deferred by the owner (S23-20); full X05 fresh-session/VM reruns on
  d24b7bc were not re-run by the agent; owner reported reruns complete and granted GO.
  X07 accessibility/Orca is owner-accepted (D37), not passed; second-operator handoff is
  owner-waived (D37).
For a Snap candidate: N/A. Snap S24–S26 is deferred.
For a Phase 2 candidate: N/A. Updates S27–S29, CLI and Open With are not in this release.
Performance vs B0 and previous release; disk cost of each provider:
  S23 measurements recorded in S23-04/S23-05 (measured X05 idle/search/soak/launch budgets
  on the corrective candidate; final candidate timings in S23-17–S23-21) and package/binary
  sizes in S23-19; guest storage is documented in the release notes. No universal 220 MiB
  guarantee is claimed.
Schema + receipt versions, oldest supported upgrade, recovery rehearsal:
  Schema 1 / first installable release; starter and pre-packaging 0.1.0 fixture migration,
  newer-schema refusal, verified backup/restore and reconciliation rehearsed in S22/S23.
Open issues and mitigations; stop/rollback triggers and responsible owner:
  R18/Popular deferred; Snap deferred; in-app updates not implemented; Slackware guest has no
  automatic dependency solver; X07 owner-accepted and second-operator waived; guest-adapter
  soaks deferred. Stop rollout on severity 1/2 regression; reinstall the last signed working
  build only with demonstrated schema/receipt compatibility or roll forward with a fix;
  preserve evidence and reconcile external state. Release/support owner ksumeh431, support via
  GitHub Issues.
Release decision, pilot result, support contact and next review:
  GO — owner reported reruns complete and granted go/no-go on 2026-12-18; pilot detail is the
  owner attestation above. Support contact: ksumeh431 via GitHub Issues. Next review: after
  the CI publication verification and at the next maintenance cadence.
```

**Release notes/template update.** `packaging/README.release.md.in` now describes the production release key/fingerprint, accurate known limitations (X07 owner-accepted, second-operator waived, deferred Snap/updates/guest soaks, earlier-candidate memory measurements), the verified matrix across the recorded hosts/formats/apps, and production-signed release artifacts. Application source is unchanged from frozen candidate `d24b7bc`; only release documentation and test harness files changed before tagging.

**Local release gate before tagging.** On the documentation-complete release tree (`d24b7bc` application source; changes limited to README, release-notes template, `AGENT_CONTEXT.md` and this ledger): `cargo fmt --all --check`, default clippy, `cargo test --locked` (**231 passed, 0 failed, 70 ignored**), `--features flatpak` clippy with `PKG_CONFIG_PATH=~/.cache/aio-s23/flatpak-libs`, `cargo test --locked --features flatpak --test flatpak` (**1 passed, 13 ignored**), `npm run types:check`, `npm run check` and `npm run build` all pass.

**First release-workflow attempt and packaging fix (2026-12-18).** Tag `v0.1.0` on `798c9ce` triggered Release run `50149644960`: `Verify source` passed (7m 25s) and `Build packages` passed `Build assets and desktop binary` and `Stage root and Debian package`, then failed in `Build Fedora RPM and Arch package` (job `154648635678`, exit code 1). Cause: GitHub's package job runs rootful Podman through its `/usr/local/bin/podman` wrapper; `rpmbuild` created `/work/x86_64` root-owned inside the bind mount, so the unprivileged host script could not `mv` the RPM out or `rmdir` the directory. `packaging/package-rpm.sh` now creates a host-owned `dist/x86_64` before the container and no longer removes/recreates it inside the container; `packaging/package-arch.sh` writes into a host-owned `dist/.arch-out` staging directory and moves the finished package into `dist`. Both scripts pass with the local Fedora/Arch images. No release artifact was published; the failed tag is being replaced with the same `v0.1.0` tag on the fixed commit (no GitHub Release exists).

**Second release-workflow attempt (2026-12-18).** Re-tagging `v0.1.0` on `9d136b9` triggered run `50154554330`: `Verify source` and `Build packages` both passed (the RPM/Arch packaging step is fixed), and the protected `sign` job started. It failed in step `Import the release key` with exit code 2 before signing any artifact. The workflow imports `RELEASE_GPG_PRIVATE_KEY` via `printf '%s' ... | gpg --batch --import`; importing `~/aio-release-key/private-key.asc` locally into a clean `GNUPGHOME` succeeds and lists fingerprint `EF85C147DAE8E2DC0E176BE838BC4D7ED5716891`, so the key file itself is valid and the likely cause is the GitHub `release` environment secret value/name (empty or malformed). No artifact was signed or published. Waiting for the owner to verify/update the `RELEASE_GPG_PRIVATE_KEY` environment secret (exact contents of `~/aio-release-key/private-key.asc`) and re-run the failed `sign`/`publish` jobs.

**Signing secret fixed; publish job checkout fix (2026-12-18).** The owner updated the `RELEASE_GPG_PRIVATE_KEY` environment secret (GitHub showed it updated 2026-12-17) and the failed jobs were re-run on run `50154554330`. `Sign artifacts` then passed and uploaded `signed-dist`; `Publish GitHub Release` failed in `Create the release` because the publish job had no `actions/checkout` step, so `gh release create` failed with `failed to run git: fatal: not a git repository (or any of the parent directories): .git`. Added `actions/checkout@v7` to the publish job before downloading `signed-dist`. No GitHub Release was created; the fixed `v0.1.0` tag is being re-created on the new workflow commit for the final publication run.

**Published release verification (2026-12-18).** Final tag `v0.1.0` points to commit `424930eb1822fa0a4534079e9812a51601996128`. Release workflow run `50160055066` completed successfully (`Verify source` 5m18s, `Build packages` 11m42s, `Sign artifacts` 17s, `Publish GitHub Release` 18s) and published GitHub Release [v0.1.0](https://github.com/ksumesh431/linux_aio_pac_manager/releases/tag/v0.1.0) at `2026-12-17T21:36:36Z` (2026-12-18 IST). Published assets (15 files): `.deb`, Fedora 43 RPM, Arch package, `SBOM.cdx.json`, `provenance.json`, `RELEASE-NOTES.md`, `SHA256SUMS`, `release-public.asc`, and detached `.asc` signatures for all six signable files. Provenance records revision `424930eb1822fa0a4534079e9812a51601996128`, built `2026-12-17T21:18:33Z`; stripped binary `55,765,624 B`, SHA-256 `470ca31068398e3027052a93fe005f9a9b727f0e60c75236abb12cb62791aaff`.

Downloaded all 15 assets to a clean directory and verified:
- `sha256sum -c SHA256SUMS`: all 6 payloads OK — `.deb` `5034c21da6653bc6b91c7af453226cfb4ec44302a3412880bb1ff2fad07d472f`; RPM `e67057d7d4623464a8efd01afd65bb77cca230288fcd4e92a4326f6bca8e67e4`; Arch `8264b802ceeeadcdcce08cbe3cc4f66fbbfc7ebf43f11f58759e58f0e532e016`; `RELEASE-NOTES.md` `2d28cd70bbbc8812e85f164545ba039cd87711e468edc3c000e08f277fe693bc`; `SBOM.cdx.json` `ad405d51f66f2216b94932fb0cef1dbedbf585d22b6d3d42f545180c2d936ef7`; `provenance.json` `e650e48a49dd573e2c819d99f9e8a68c5846f720ecd6dc33997a5ff3f96504fc`.
- `release-public.asc` fingerprint: `EF85C147DAE8E2DC0E176BE838BC4D7ED5716891` (expires 2105-11-26).
- `gpgv` against `release-public.asc`: all 7 detached signatures (`SHA256SUMS` plus all 6 payloads) are **Good signature**.

**Release outcome.** S23 is complete for this release with the recorded limitations/waivers and deferred cells (guest-adapter soaks deferred, Snap S24–S26, updates S27–S29, X07 owner-accepted, second-operator waived, R18 deferred). Release/support owner: `ksumesh431`, support via GitHub Issues. The published release is the frozen `v0.1.0` artifact; do not replace artifacts under the tag. Observed follow-up: the `release` environment's **Required reviewers** checkbox was unchecked when checked during publication; enable the documented protection before future releases.

### S27-01 · Read-only update availability for exact portable copies — M2 verified, cross-desktop gate pending

2026-12-18 · source commit `2e4ff1db9001e5a468681a3720dcbb46d2f40815` (Phase 2, after published `v0.1.0`) · card **S27** · R28 · E27, X01 M2, X02, X04, X05, X06, X07 pending/owner-accepted, X08 · status **implemented and M2-verified; S27 remains active pending cross-desktop X01 and X07 disposition; S28 not started**.

**Track choice.** Owner deferred Snap S24–S26 and directed proceeding with Phase 2 (S27–S36). The published `v0.1.0` tag/artifacts remain immutable; S27 is a future-candidate change on `main`.

**Schema and model.** Forward migration `2026_12_18_000000_add_update_bindings_and_installation_updates` adds nullable `installations.update_binding_json` and the singleton-per-install `installation_updates` table (`installation_key` unique, receipt generation/digest, stream digest, check/verify/valid-until timestamps, status/reason/last-error, source/revision/generation, offer/candidate version/artifact pin/decision digest, indexes on status/source and offers `(source_id,generation,native_id)`). `KNOWN_MIGRATIONS` is now 10; the frozen S23/prior `0.1.0` fixture migrates forward preserving all 10 receipt digests and adding zero bindings/update rows. New signed portable (AppImage/tar) source installs persist normalized `UpdateBinding` evidence (provider/profile, signed index ID, installed native ID, arch, signed channel, source key/endpoint/fingerprint/revision, offer key, artifact pin) in the reservation transaction; legacy rows are read unchanged and missing proof reports `no_verified_update_source` rather than inferring from a present-day namesake offer.

**Service/check path.** `src/services/updates.rs` resolves bound portable streams, supports only checked `MAJOR.MINOR.PATCH` numeric ordering (no leading zeroes), refreshes each source group once through the verified catalog publication path, compares complete generations, preserves last-good hints with `last_error_code` on refresh failures, and records one result per target. Candidate selection ignores unrelated IDs, other-format/beta/arch namesakes, and ambiguous/unknown versions; `canPlan` is always false at S27. `update_check` is a typed operation (`POST /update-checks`, desktop-only, 1–50 distinct exact keys/revisions, idempotent request key, malformed/unknown/preview rejected). Activity captures per-key results; Installed reads SQLite only (bounded query count test), adds All/Updates count/filter, badges, check-one/check-displayed controls, stale timestamps and explicit manual/blocked/unknown reasons. No update action, artifact download, timer, scheduled work or installation/receipt mutation exists.

**Verification on M2 (PikaOS/Plasma Wayland, final release binary `2e4ff1d` + release build).**
- `cargo test --locked`: **238 passed, 0 failed, 70 ignored** (including `tests/updates.rs` six integration tests: matching-stream/sentinel preservation, version order/ambiguity/failure/offline states, disabled/replaced source + legacy proof, HTTP guards/idempotence/Activity outcomes, refresh coalescing/stale row, bounded Installed query count; plus version comparator unit test). `tests/upgrade.rs` 8 tests pass (prior fixture migration, failed-migration rollback, restore/retention, newer-schema refusal). Clippy default and `--features flatpak` (`-D warnings`), `cargo fmt --all --check`, frontend `types:check`, `check`, `build` pass.
- Native E27 (`tests/e2e/updates_lifecycle.py`, release desktop binary, isolated roots, real signed loopback HTTPS fixture with test CA): `PRIOR_SCHEMA_UPDATE_SMOKE_PASS` (prior `0.1.0` SQL fixture migrates to 10 migrations, receipts unchanged, Installed renders prior rows with Not checked), then signed portable `1.9.0` installed through native UI, server switched to signed generation `1.10.0` plus unrelated/other-format/beta/wrong-arch namesakes, **Check for updates** review → per-key available result → Installed `Update available 1.9.0 → 1.10.0` (`UPDATE_UI_AVAILABLE_PASS`). Server artifact request count stayed unchanged; installed app files/receipt digest/revision/installation count and binding stayed byte-for-byte identical. Offline refresh preserved the last-good candidate and showed timestamped `Update available (stale)` (`UPDATE_UI_STALE_HINT_PASS`). Verified equal `1.9.0` generation then reported `No updates found` / `current` with no last error (`UPDATE_UI_CURRENT_PASS`); `UPDATE_LIFECYCLE_PASS`. Screenshots: `target/e2e/s27/updates-installed-before.png`, `updates-installed-available.png`, `updates-installed-current.png`.
- X05 on the final release binary: offline cold/warm launch **20 each** — cold median **0.745 s**, p95 **0.971 s** (min 0.662, max 0.983), first migration **0.662 s**; warm median **0.823 s**, p95 **0.956 s** (min 0.706, max 0.974) (`LAUNCH_BUDGET_PASS`). Loaded Installed list with 500 seeded rows and 500 available-update rows (30 rows per page): empty median **379,624 kB**, loaded median **412,716 kB**, delta **32.32 MiB** (max 414,308 kB) — within the 64 MiB search/list growth budget (`INSTALLED_LIST_BUDGET_PASS`); earlier identical run measured 29.14 MiB.

**Eligible / unknown support recorded independently.** Eligible at S27: newly installed AppImage/tar copies from a verified signed portable source with matching provider/profile/index ID/arch/channel/source identity and intact receipt/inventory. Explicit non-eligible outcomes: local portable copies → `manual_input/local_origin`; Flatpak/guest/native/Snap → `manual_input/provider_not_wired`; missing/unsafe legacy binding → `blocked/no_verified_update_source`; disabled/retired/replaced/retargeted source → `blocked/source_disabled|source_retired|source_changed`; changed installed files/receipt → blocked with the concrete check code; older-only verified generation or equal version+pin → `current`; unknown/ambiguous version, same-version different bytes, no matching offer or ambiguous successor → `unknown`; refresh/offline/bad-signature failure → last-good hint preserved with stale freshness, or `unknown/refresh_failed` when no verified hint exists. No provider has `canPlan=true`.

**Gate status.** E27/M2 native UI, X02 guards, X04 offline/failure behavior, X05 launch/list measurements, X06 prior-schema migration and metadata-generation rollback (existing S09 stale-generation test plus failed-refresh preservation) are recorded. X01 cross-desktop cells (M1 GNOME Wayland, M3 GNOME Xorg, M4 Plasma Xorg) were not rerun for the new Installed update controls in this session; X07 accessibility remains owner-accepted (D37) for S23 only and is not a Phase 2 pass. S27 stays active; do not start S28 until the cross-desktop/accessibility gate is resolved or the owner records a decision.

### S27-02 · Phase 2 review, owner decisions and reordered plan

2026-12-27 · actor: owner decisions recorded by Claude · baseline `0a532cf` (`main`, equal to `origin/main`) · **documentation only; no code changed and no test, build, app or provider was run** · cards: S27 active, S27.a next · [D41–D43](02-architecture.md#decision-record), [R35](01-requirements.md#phase-2-traceability), [Q16](01-requirements.md#decision-checkpoints).

**Owner decisions.** Accept outside updates of the same app (D41). Put Flatpak before portable, add the host package card and interim releases, and defer the Alpine, Void and Slackware update cards (D42). For S27 only, accept a keyboard and focus check with Orca recorded as not tested (D43).

**Findings from reading the code at `0a532cf`; none reproduced yet.**
- A Flatpak or host package updated outside the manager no longer matches its receipt. `verify_flatpak_record` and `verify_native_record` refuse to launch it, and `flatpak_plan_remove` and `plan_native_removal` refuse to remove it. Check sets `needs_repair`; the removal route then accepts only `missing_entry`, which both providers reject.
- A ref or package uninstalled outside the manager gets `missing_ref` or `missing_package`. The removal route does not accept either, so the row stays.
- The native ownership key includes the version. A newer local file over a managed host package therefore creates a second active row on APT and pacman. The DNF5 planner rejects any action except install, so Fedora should refuse it. The replacement warning in `packages/host.rs` also names the two versions the wrong way round.
- S27 reports `local_origin` for downloaded AppImage/tar apps and `provider_not_wired` for Flatpak, host and guest apps. None of the real apps tested in S23 can get an update result yet.
- `packages/guest.rs` keeps one container running per app and mounts the host home. The S30 cards still describe short-lived containers with a private home.

**Test environment seen by folder names only.** `/tmp` no longer has the WebKitWebDriver, QEMU or fixture folders. `~/.cache/aio-s10/vm-gnome` exists; its disk was not checked. The separate Plasma folder named in the VM README was not found.

**S27 remains open:** M1, M3 and M4 runs of the new controls, the D43 keyboard/focus check, and a hosted CI result for `2e4ff1d` or later. S27-01 names no CI run, and GitHub could not be read in this session.

**Documentation checks:** each Phase 2 card resolves to one work section and one scenario, and the local links and anchors added or changed here resolve. This also corrected two old handoff anchors to S23-22 and the release-guide link in `14-delivery.md`.

### S27-03 · Working rules, no-dead-end rule and shorter handoff

2026-12-27 · actor: owner decisions recorded by Claude · baseline `0a532cf` plus the uncommitted S27-02 documentation changes · **documentation only; no code changed and no test, build, app or provider was run** · cards: S27 active, S27.a next, S27.c added · [D44–D46](02-architecture.md#decision-record), [Q17](01-requirements.md#decision-checkpoints).

**Owner decisions.** One reduced accessibility gate for all of Phase 2 (D44). Every installed app always has a working next step, tested against outside changes in every format (D45). An impact check for install-model decisions, a 12 KB handoff limit, the `installations.rs` split as S27.c, and a persistent lab folder with one setup script (D46).

**Further findings from reading the code at `0a532cf`; none reproduced yet.** S27-02 covered Flatpak and host packages. The same problem reaches the other formats:
- `verify_installed_copy` compares every portable file by size, digest and mode, and refuses added files. Installed folders are writable (`0700`, files `0600`). An AppImage or tar app that updates itself or writes into its own folder would therefore be refused at launch. Its menu entry uses `--launch`, so it would be refused there too. Removal runs the same check, and Check then sets `needs_repair` with no cleanup unless the files are gone.
- An edited menu entry blocks Open and Remove in the same way.
- A guest app whose image is gone gets `missing_image`, which no removal mode accepts.
- `tests/installations.rs` covers part of this on purpose: a changed payload is refused, and changed copies get no cleanup. D45 changes that expectation; Q17 asks the owner about opening such apps.

**Handoff.** `AGENT_CONTEXT.md` was rewritten to the current state. Its complete earlier text is kept in the [archive](#handoff-archive--2026-12-27) below.

**Documentation checks:** each Phase 2 card resolves to one work section and one scenario, and the local links and anchors in the changed files resolve, except one older anchor in `14-delivery.md` that points to a bold line rather than a heading.

### S27-04 · Defects reproduced and implementation guides

2026-12-27 · actor: Claude, at the owner's request · baseline `0a532cf` in a separate Linux container (Ubuntu 24.04, Rust 1.100.1), **not on the development machine** · cards: S27 active; S27.d added · [D47](02-architecture.md#decision-record) · **no source file in the project changed; the code exists only as patches in [`guides/patches/`](guides/patches).**

**Reproduced on the original code** with a fake package manager, a fake Podman and a real signed Flatpak repository:
- After an outside update, Open and Remove refuse a host package; Check marks a Flatpak `external_drift`. After an outside removal nothing can remove the row.
- An unreadable package database looks like a removed app. A Podman failure marks a guest app as damaged.
- An interrupted removal of a host, portable or guest app never resolves, and the app disappears from Installed. An interrupted install that did nothing keeps the package blocked.
- A newer file leaves two rows for one host package. A host package without an app leaves a hidden row and blocks reinstalling.
- Changed or added portable files and an edited menu entry block removal. A guest app whose profile is not in the release can be neither checked nor removed.

**Found by reading code, fixed in the patches, not reproduced on Arch:** an `any` package was read back as `x86_64` and failed after it was installed.

**Checks in the container.** Original: 235 passed, 3 failed, 70 ignored. The same 3 tests fail with every patch, because the container runs as root and mounts `/proc` differently; they passed on the development machine in S27-01. After S27.a: 250 passed, same 3 failed. After S27.d: 256 passed, same 3 failed. After S27.c: same result as S27.d. Both clippy runs, format, type check and frontend build passed. Flatpak lab: 11 passed, 3 failed (sandboxed launch not possible there, one test that depends on it, and the missing GTK repository). `outside_changes.py` passed in the real app window under Xvfb. The S27.c script was run on the final S27.d code; the same 330 tests were listed before and after.

**Not tested:** real APT, DNF5 or pacman changes, real Podman, Fedora or Arch hosts, a real `v0.1.0` upgrade, any real desktop session, QEMU with KVM, and the patches on the development machine.

### S27-05 · Desktop matrix passed; keyboard check found one focus defect

**2026-12-27 · `6eab7da` (product code identical to `0a532cf`) · S27 active, blocked on guide step 4.**

- **Step 1:** `tests/e2e/setup-lab.sh` added and committed as `6eab7da`, with the VM README and `DEV_ENV.md` lines. It fetched WebKitWebDriver; `tauri-driver`, QEMU and KVM were already present.
- **Baseline:** 238 passed, 0 failed, 70 ignored; format and default clippy clean. The Flatpak-feature clippy and frontend checks were not rerun, because no product code changed.
- **Guide fix:** `updates_lifecycle.py` tests `target/release/desktop` by default, but the guide builds the debug binary. Guide step 2 now sets `AIO_DESKTOP_BIN`.

| Session | `desktop_smoke.py` | `updates_lifecycle.py` | Keyboard check |
|---|---|---|---|
| M1 GNOME Wayland (`Type=wayland`) | pass | pass | **fail**, see below |
| M2 Plasma Wayland (development host) | pass | pass | not run |
| M3 GNOME Xorg (`Type=x11`) | pass | pass | **fail**, see below |
| M4 Plasma Xorg (`Type=x11`, `kwin_x11`) | pass | pass | **fail**, see below |

M1, M3 and M4 ran a binary built inside the Ubuntu 24.04 VM, in logged-in and unlocked sessions. The frontend assets were built on the host and copied in. The first `updates_lifecycle.py` attempt in the VMs failed because it ran at the same time as the smoke test and both use port 4445; run alone, it passed in all three. GNOME reports an empty `Desktop=` in `loginctl`; the running `gnome-shell` and `XDG_CURRENT_DESKTOP=ubuntu:GNOME` identify it.

**Keyboard, same result in M1, M3 and M4.** Keys came from a virtual input device, not from page events.

| Check | Result |
|---|---|
| Tab reaches all 14 controls in reading order, each with a visible ring | pass |
| Shift+Tab reverses the order | pass |
| Space and Enter on the row's update check open the review | pass |
| Tab to **Check for updates** in the review, then Enter, opens the result | pass |
| Enter on **Updates** and on **All** changes the list | pass |
| Focus stays on **Updates** and on **All** afterwards | **fail**: focus drops to the page body; the next Shift+Tab lands on **Diagnostics** |

**Likely cause:** the two filter links in `resources/js/pages/Installed/Index.tsx` do not set `preserveState`, so the page is rebuilt on each visit. **Trial fix, not applied here:** adding `preserveState` to both links in a scratch copy made all 19 keyboard checks pass in M1, M3 and M4.

- **Hosted CI:** run 79 (`52078047284`) on `0a532cf` succeeded. `6eab7da` is not pushed.
- **Not tested:** Orca, and keyboard use on M2. After opening the review or the result page, focus starts at the top of the page; the guide sets no expectation for that.
- **Evidence:** screenshots `target/e2e/s27/M1-*`, `M3-*`, `M4-*`. The keyboard script, session runner, logs and VM disks are in `~/.cache/aio-lab/vm-s27/`; the original `vm-gnome` disk was used read-only as a base.
- **Next:** the owner decides on the focus fix. Then apply it, run the frontend and full checks, repeat the keyboard check, and close S27.

### S27-06 · Focus defect fixed; S27 done

**2026-12-27 · `65b6795` · S27 done.** The owner approved the fix from [S27-05](#s27-05--desktop-matrix-passed-keyboard-check-found-one-focus-defect). `preserveState` is now set on the **All** and **Updates** links in `resources/js/pages/Installed/Index.tsx`. No other product code changed.

| Check on the fixed code | Result |
|---|---|
| M1 GNOME Wayland, M3 GNOME Xorg, M4 Plasma Xorg: smoke, update journey, keyboard | pass in all three; keyboard 19 of 19 each |
| M2 Plasma Wayland: smoke, update journey | pass |
| `types:check`, `check`, `build`, format, both clippy runs | pass |
| `cargo test --locked` | 238 passed, 0 failed, 70 ignored |
| `cargo test --locked --features flatpak --test flatpak` | 1 passed, 0 failed, 13 ignored (need the lab fixture) |

- **Environment gap:** the Flatpak test first failed to link (`unable to find library -lflatpak`). `LIBRARY_PATH` must name the same folder as `PKG_CONFIG_PATH`. The guide commands now set both.
- **Not tested:** Orca, keyboard use on M2, and hosted CI for `65b6795`, which is not pushed. Hosted CI passed on `0a532cf` (run 79). The launch and list budgets were not remeasured; the last results are in S27-01.
- **Next:** [S27.a](guides/S27.a.md), from "Before you start".

### S27-07 · S27.a applied; real systems found two older defects

**2026-12-27 · `c5c6728` · S27.a active, blocked on two defects found in step 5.** Steps 1–4 are committed as `feac8fd`, `8957702`, `dc783e2` and `c5c6728`. Every test total matched the guide.

| Step | Result |
|---|---|
| 1, 2, 3 | 239, 241 and 253 passed, 0 failed; format and default clippy clean. `native_host`: 12 passed, 1 ignored. Frontend checks pass. `OUTSIDE_CHANGES_PASS`; the four pictures were looked at. |
| 4 | 13 passed; only the expected GTK test failed. The first run also failed the offline test, because `/tmp` is a separate filesystem and the test moves the repository there. The guide now sets `TMPDIR`. |
| 6 | Release binary built on Ubuntu 24.04: `AIO_HOST_ROOT` found 0 times. |

**Step 5, release build in the app window.** Small test packages were built for each system and changed with the real `apt-get`, `dnf5` and `pacman`.

| Check | Ubuntu 26.04 | Arch | Fedora 43 |
|---|---|---|---|
| Build under test | `c5c6728` | `c5c6728` | `c5c6728` **plus the trial fix below** |
| Open after an outside update; the record is not written | pass | pass | pass |
| Check names both versions; same key and install date; repeating it changes nothing | pass | pass | pass |
| Change after the removal review: `changed`, app stays | pass | pass | pass |
| Older version from outside | pass | pass | pass |
| Remove | pass | pass | pass |
| Uninstalled outside: clear reason, **Remove record…** | pass | pass | pass |
| Reinstalled before confirming: refused (`present_again`); Check brings it back | pass | pass | pass |
| Newer local file | one row, new version | one row, new version | plan refused, app unchanged (S29.a) |
| Architecture-independent package | pass | pass | pass |
| Package without an app | listed, removable | refused at inspection with a reason | refused at inspection with a reason |
| Unmanaged package left alone | pass | pass | pass |
| Signed `v0.1.0` release, stuck row, then the new build | recovered | recovered | not possible: `v0.1.0` cannot install there |

**Flathub on M2** (`org.gnome.Calculator`, isolated folder): Open, Check, older and newer commits, outside removal, refused record removal and recovery pass. **Remove fails**, see defect 2.

**Defect 1 · No native install on Fedora 43.** The planning command `dnf5 … install --store=…` runs without root, and dnf5 5.2.17 answers "requires superuser privileges", so the plan ends in `resolve_failed`. Reproduced on an untouched Fedora VM and with the published `v0.1.0`. **Trial fix, not applied here:** add `--downloadonly` to that command in `resolve` in `src/services/packages/host.rs`. With it, every Fedora row above passed.

**Defect 2 · Flathub apps with a translation package cannot be removed.** `remove` in `src/services/packages/flatpak.rs` accepts only the app's own ref. Flatpak also removes the app's own `.Locale` extension, so removal fails with `unexpected_operation`. It happens right after a normal install, with no outside change. The code is unchanged since `0a532cf`. **Proposed fix, not written or tested:** also accept the uninstall of runtime refs that are extensions of this app (`<app id>.…`), and still refuse everything else. The signed test repository needs an app with a `.Locale` extension.

- **Check while the app is open** fails with `in_use` and the row stays usable. This is the designed behavior.
- **Limits:** the VM runs used a virtual X display (Xvfb with openbox) and a rule that grants authorization without a password. The password prompt was not tested.
- **Not run:** the full check, the Flatpak cases of E27.a item 5 beyond the signed-repository tests, stopping the real process during a change (E27.a items 9 and 10 have only the fake-tool tests), keyboard use of the changed pages, and Orca. Nothing is pushed.
- **Tools:** `~/.cache/aio-lab/vm-s27a` (VM overlays, packages, `hosts.py`) and `~/.cache/aio-lab/flathub` (`flathub.py`, `plain.py`, about 2 GB of runtimes). The overlays depend on `~/.cache/aio-s23/vms`.
- **Next:** the owner decides where the two fixes go. Then rerun the Fedora and Flathub rows, the keyboard check and the full check.

### S27-08 · Both defects fixed; S27.a done

**2026-12-27 · `f7c8773`, `9471828`, `5deee9c` · S27.a done.** The owner approved fixing both defects from [S27-07](#s27-07--s27a-applied-real-systems-found-two-older-defects) in this card. Each new test failed with the real error first.

| Fix | Change | Test |
|---|---|---|
| Fedora install | `--downloadonly` on the `dnf5` planning command in `packages/host.rs` | `a_fedora_package_is_planned_without_root` |
| Flatpak removal | `packages/flatpak.rs` also accepts removing runtime refs named `<app id>.…` for the same architecture; anything else is still refused. The review now says so. | `removal_covers_only_the_app_and_its_own_extensions`; `removing_an_app_also_removes_its_translations` with a new signed fixture app |

**Third defect, found while running E27.a item 6.** libflatpak returns an empty list when it cannot read its folders, so Check recorded an installed Flatpak as missing. `observe` now reports `provider_unavailable` and the row keeps its state. Fixed in `5deee9c`; test: `unreadable_flatpak_folders_never_look_like_a_removed_app`.

| E27.a item, app window with real package tools | Result |
|---|---|
| 5 · Flatpak from another origin, only another branch, only a system copy | none accepted, reason shown, record-only cleanup leaves the app installed. The system copy was a separate folder set with `FLATPAK_SYSTEM_DIR`. |
| 6 · Package database or Flatpak folder unreadable (Ubuntu, M2) | row keeps its state, never called missing; works again once readable |
| 7 · Two records of one package made by the real `v0.1.0` (Ubuntu) | Check leaves one active record; the package database is unchanged |
| 9 · App killed between the receipt file and the SQL row (Ubuntu) | the operation's check finishes it; a second Check changes nothing |
| 10 · App and `apt-get` killed before an install and before a removal; app killed after a removal (Ubuntu) | end as not installed, installed and removed; the package installs again |

| Check on the fixed code | Result |
|---|---|
| Fedora 43, release build: every row of S27-07 | pass; the newer local file is still refused with the app unchanged (S29.a) |
| Flathub on M2, `org.gnome.Calculator`: every row, including Remove | pass; its `.Locale` is gone and the shared runtime stays |
| Signed Flatpak repository tests | 15 passed; only the GTK test failed, because its fixture is not built |
| Keyboard on Installed, check review, check result, missing app, record review and removed pages | 28 of 28 each on M1, M3 and M4 |
| Format, both clippy runs, frontend checks and build | pass |
| `cargo test --locked` | 254 passed, 0 failed, 71 ignored |
| `cargo test --locked --features flatpak --test flatpak` | 1 passed, 16 ignored (need the lab fixture) |
| Release build, `AIO_HOST_ROOT` | found 0 times |

- **Builds:** the Fedora, Ubuntu and keyboard runs used `9471828`; the Flatpak rows used the third fix, which touches only Flatpak code.
- **Not rerun:** the main Ubuntu and Arch rows. They passed on `c5c6728`; the later changes touch only the DNF5 and Flatpak code.
- **Not tested:** the administrator password prompt (the VMs grant it automatically), Orca, keyboard use on M2, items 9 and 10 on Fedora and Arch, launch and list budgets, and hosted CI, because nothing is pushed.
- **`v0.1.0` on Fedora 43** cannot install native packages. `v0.1.1` (S27.b) is the first release with the fix.
- **Plan changes:** removal rules in `04-operations.md` and `07-intake.md`; the S27.d patch context; expected totals of S27.d and S27.c are one higher.
- **Next:** [S27.d](guides/S27.d.md).

### S27-09 · S27.d steps 1 and 2 done; Q17 open

**2026-12-27 · `e5f2608`, `8570c91` · S27.d active, waiting only for [Q17](01-requirements.md#decision-checkpoints).** The guide's patch applied unchanged and matched its expected total. One addition: Open now says that the app's files changed and points to the Installed page. Before, it said only "the installation could not be verified".

| E27.d item | AppImage and tar app, release build, Ubuntu 26.04 | Ubuntu, Fedora and Arch guests, debug build, real Podman on M2 |
|---|---|---|
| 1 · Files changed, added, deleted | reason shown; review lists the files and needs its box; added files kept, edited originals deleted, menu entry gone. Deleting one file was tested for tar only, because an AppImage is a single file. | does not apply |
| 2 · Another change after the review | `changed`, nothing removed | does not apply |
| 3 · Edited menu entry | Open, Check and Remove work; entry kept | not run |
| 4 · App that writes in its own folder | small compiled test app: opens once, then refused; Remove keeps its file | does not apply |
| 5 · Image deleted; Podman gone | does not apply | missing image reported and record removable; Podman gone: "did not answer", state kept. Image restored: Check returns the app (Ubuntu, Arch) |
| 6 · Profile not in this release | does not apply | removed |
| 7 · App killed during removal | before the move, before the deletion, before the menu entry goes: ends as installed or removed | before and after the image deletion: ends as installed, then removed |
| 8 · Damaged receipt | reported; record removed, app files kept | reported; record removed, image kept |
| Journey step 8 | main file replaced, folder deleted, menu entry used | container deleted, menu entry used |

| Check on `8570c91` | Result |
|---|---|
| Keyboard: result, Installed, review with its checkbox, removal | 18 of 18 on M1, M3 and M4 |
| Format, both clippy runs, frontend checks and build | pass |
| `cargo test --locked` | 260 passed, 0 failed, 71 ignored |

- **Test that sometimes fails:** `tests/installations.rs` failed in 3 of 140 parallel runs, and in 3 of 150 on `e5f2608` without the last change. A different test failed each time; one full check hit it with `in_use`. Run one at a time, 0 of 80 failed. Likely cause, not proven: another test starts a program at that moment and the child briefly holds the app lock. Not fixed.
- **Disk space:** removing a damaged guest record keeps its image on purpose, and the app then offers no way to delete it. The images were 0.5 to 1.6 GB, mostly shared with the base image. Not fixed.
- **Builds:** the portable rows ran on `e5f2608`; the keyboard walk and the second guest run include the new message.
- **Not tested:** a published app that writes into its own folder, Orca, keyboard use on M2, launch and list budgets, hosted CI. Nothing is pushed.
- **Tools:** `~/.cache/aio-lab/guests` (`guests2.py`, `journey.py`) and the modes `portable` and `journey` of `~/.cache/aio-lab/vm-s27a/payload/hosts.py`.
- **Next:** the owner answers Q17. Yes: write the exact step 3, then build it. No: close S27.d.

### S27-10 · Changed portable apps open again; S27.d done

**2026-12-27 · `3a47f69` · S27.d done.** The owner answered Q17: yes, after the user accepts ([D48](02-architecture.md#decision-record), [contract](04-operations.md#accepting-changed-portable-files)). After Check, an AppImage or tar app offers **Accept changes…**. No migration; the inventory format gained one optional field.

| Check | Result |
|---|---|
| Format, both clippy runs, frontend checks and build | pass |
| `cargo test --locked` | 263 passed, 0 failed, 71 ignored |
| E27.d item 4, AppImage and tar app, release build, Ubuntu 26.04 VM | pass: refused after a change; review names the file; nothing before the box is ticked; a same-size change after the review accepts nothing; opens after acceptance; removal keeps accepted added files and asks before deleting accepted edits |
| App killed at three points, both formats | before the receipt and between receipt and database: undone, can be accepted again. After the database write: finished |
| E27.d items 3 and 5 for guests, real Podman on M2, debug build | edited menu entry: Open, Check and Remove work and the entry is kept; deleted image reported and restored image accepted, on Ubuntu, Fedora and Arch. This closes the cells S27-09 left open |
| Keyboard: check result, Installed, acceptance review and result, removal | 30 of 30 on M1, M3 and M4 |
| Startup, release build on M2, 20 samples each | p95 1.206 s cold, 1.176 s warm; limits 3 s and 1.5 s. On `2e4ff1d` it was 0.971 s and 0.956 s; the cause of the difference was not examined |
| Installed list with 500 apps | 26.6 MiB growth, pass |
| S27.c split script on a copy of `3a47f69` | works unchanged: both clippy runs clean, same tests, 263 passed |

- **Driver faults, not product faults:** the first runs used old page files in the VM, started beside three other VMs, and attached `strace` to a rename's target instead of its source.
- **By design:** an app that changes its own folder at every start needs a new acceptance each time. An app folder with a link or special file cannot be accepted; Remove works.
- **Not tested:** a published app that writes into its own folder (the test app is a small compiled program that really does), an app installed by `v0.1.0` and then accepted, Orca, keyboard use on M2, hosted CI. Nothing is pushed.
- **Still open from [S27-09](#s27-09--s27d-steps-1-and-2-done-q17-open):** the test file that sometimes fails, and the guest image kept after a damaged record is removed.
- **Tools:** mode `accept` of `~/.cache/aio-lab/vm-s27a/payload/hosts.py`, `~/.cache/aio-lab/guests/entry.py`, `~/.cache/aio-lab/vm-s27/keyboard-s27d-accept.py`.
- **Next:** [S27.b](guides/S27.b.md).

### S27-11 · `v0.1.1` candidate: upgrades work; two older guest defects block the release

**Date:** 2026-12-27 · **Candidate:** `b919f2d` (local, not pushed, not tagged) · **Card:** S27.b, **stopped at step 4** as the guide requires.

**Done.** `main` was pushed at `815ae11`; hosted CI run 80 passed on it. Versions, release text and metainfo are at 0.1.1. Full check on `b919f2d`: 263 passed, 0 failed, 71 ignored; formatting, both clippy runs and the frontend checks pass. Step 1 is **not done**: the GitHub `release` environment has a tag policy but no Required reviewers.

**Packages tested.** The binary was built on Ubuntu 24.04. These are test candidates, not release files.

| File | SHA-256 |
|---|---|
| `aio-pac-manager_0.1.1-1_amd64.deb` | `4b6535f188e8eae824090908b9ce80de06f6c6fad5b1c1159bf42f0016c8777d` |
| `aio-pac-manager-0.1.1-1.fc43.x86_64.rpm` | `4777d15bc71318465e313ccf8e42fa019346cf4a05190f5541856214a903df2c` |
| `aio-pac-manager-0.1.1-1-x86_64.pkg.tar.zst` | `36ab92ff9993ab015238cc9fd6b97cc0211ae4cad5fdfc8439baa2b178a6e901` |

**Upgrade test.** Published, signature-checked `v0.1.0` packages, then the 0.1.1 package over the same data, in disposable VMs. On all four systems: new backup folder, same apps and history, all listed, database change applied and intact, and a new host package installs, opens and is removed.

| Row | Ubuntu 24.04 | Ubuntu 26.04 | Fedora 43 | Arch |
|---|---|---|---|---|
| Stuck host package recovers; duplicate row goes | pass | pass | not possible: `v0.1.0` cannot install one | pass |
| AppImage and tar open and are removed | pass | pass | pass | pass |
| Stuck Flathub app recovers, opens, is removed | not run | pass | not run | not run |
| Guest app kept, opens, is removed | **fail** (Arch package), defect 2 | installed on `v0.1.0` (Fedora package); upgrade not run | **fail** (Ubuntu package), defect 1 | pass (Ubuntu package) |

**Defect 1: no guest app can be installed on Fedora.** `no_compatible_target` / `update_failed`, on `v0.1.0` and `b919f2d`. SELinux denies the installer container access to the mounted app folders. `guest.rs` passes `label=disable` when opening an app, but not in `create_installer_with` or `create_builder`. *Trial, no product change:* a `podman` wrapper that adds the option to `create` made the whole row pass (install on `v0.1.0`, upgrade, open, remove).

**Defect 2: Arch guest packages install only on the development machine.** `runtime_changed`, on `v0.1.0` and `b919f2d`. Planning accepts the public base image (`ensure_runtime_image`), but `apply_pacman_install` compares only with the digest of a locally built test image. The deb and RPM paths use `runtime_image_matches` and work. No fix tried. *From reading the code only:* Alpine and Void have the same comparison, and with Slackware they also need the local test image at planning, so they probably fail for every user too. Earlier passes ran on the development machine, which has those images.

**Test problems, not product defects.** The first runs installed the wrong package file, and one rerun used the old driver; those rows were discarded. Without a desktop session, a portal service on the 24.04 VM delays the first window by about 20 s; a private session bus avoids it.

**Not run:** step 5 (E27, E27.a, E27.d on this build, packaged lifecycle, launch and idle budgets); a clean install as a separate row; the cells marked above; Orca; the administrator password prompt; keyboard use on M2.

**Next exact step.** The owner decides how to handle the two defects. After a fix, build a new candidate and repeat steps 4 and 5 in full, then finish "Tested matrix" in `packaging/README.release.md.in`. Driver: `~/.cache/aio-lab/upgrade/upgrade.py`.

### S27-12 · Both guest defects fixed; final checks paused part way

**Date:** 2026-12-27 · **Candidate:** `4f17d91` (local, not pushed, not tagged) · **Card:** S27.b, in progress. The owner asked to fix both defects, finish S27.b and push `main` once the checks pass, then paused the work for the night.

**Fixes** (`4f17d91`). Containers that mount app folders get `label=disable` when SELinux is active, as opening already did. Every package family now accepts the pinned public base image at planning, install and Fedora repository sync, through the shared helpers `ensure_runtime_image` and `runtime_image_matches`. Source selection treats a guest profile as available when Podman answers; it used to need the local test image. Two new tests fail without the fixes. **Not fixed:** AUR recipes need a builder image that is not published; this is now a stated limitation.

**Full check:** 265 passed, 0 failed, 71 ignored; formatting, both clippy runs, frontend and the Flatpak test pass. One lint error in a new test was fixed before the commit.

| Candidate file | SHA-256 |
|---|---|
| `aio-pac-manager_0.1.1-1_amd64.deb` | `698a12d554860fe177064651aed2bd370024ce240afc7bcc1fb4dbaa193e500a` |
| `aio-pac-manager-0.1.1-1.fc43.x86_64.rpm` | `79862fcaa2c258f19b7a196bc20d7be6a2710787c189f69de67a5434b08b4b6c` |
| `aio-pac-manager-0.1.1-1-x86_64.pkg.tar.zst` | `d2a0b8006d0211ec0d9ae2b0786814d90ecdbff331b972fd017d60308bf067ff` |

| Check on this candidate | Ubuntu 24.04 | Ubuntu 26.04 | Fedora 43 | Arch |
|---|---|---|---|---|
| Upgrade over `v0.1.0`: host package, AppImage, tar | pass | pass | pass | pass |
| Guest app after the upgrade | installs, removed; opening passed in the clean install | pass | installs, removed; opening passed in the clean install | pass |
| Clean install, all four formats, guest included | pass | pass | pass | pass |
| Flathub app changed outside, then recovered | pass, see note | **to do** | **to do** | **to do** |
| E27.a outside changes (`hosts.py main`) | not planned | **to do** | pass, 23 of 23 | pass, 23 of 23 |

- **Guest packages covered:** 24.04 Arch and Fedora; 26.04 Fedora and Arch; Fedora Ubuntu and Arch; Arch Ubuntu.
- **First start of a guest app is slow** on Ubuntu and Fedora: 24 to 86 s, then 0.4 s. Podman copies the image once there. The first upgrade runs gave up after 40 s and reported a failure; the app did start. Added to the known limitations.
- **24.04 Flathub note:** every Flathub row passed. The script then failed to find a button while repeating the host-package step, which had passed twice on that system.
- **Update journey** (`updates_lifecycle.py`) passes with the installed package on 24.04.
- **Packaged lifecycle:** install and uninstall with data kept pass on 24.04. The check after reinstalling is **not passed yet**: the script pressed "Check for updates" instead of "Check"; the script is fixed, the rerun did not finish.
- **E27.d guests, real Podman, debug build of the same code:** Ubuntu guest 20 of 20. Fedora and Arch guests **to do**.

**Still to do:** the cells above; on Ubuntu 26.04 `hosts.py` modes `main`, `e27a`, `portable`, `accept` and the packaged lifecycle; `guests2.py dnf` and `pacman`; launch and idle budgets on a quiet machine; the "Tested matrix" text (draft: `~/.cache/aio-lab/tested-matrix-draft.md`, valid only if everything passes); then commit and push `main`. No tag.

**Lab.** `~/.cache/aio-lab/gate-seq.sh fedora arch ubuntu` runs the VM part, one system at a time, and deletes each disk. `DISKS=<folder>` puts the disks elsewhere; the owner allowed the folder `aio-lab-vms` on the 1 TB disk, which must be mounted first. `disk-guard.sh` freezes the VMs below 4 GB free. The build VM's disk was deleted; a new build needs a fresh overlay on `vm-s27/built.qcow2` with Node copied in.

### S27-13 · `v0.1.1` candidate passes the gate

**Date:** 2026-12-30 · **Candidate:** `4f17d91`, same files as [S27-12](#s27-12--both-guest-defects-fixed-final-checks-paused-part-way); later commits change only docs, release text and test scripts · **Card:** S27.b, waiting for the owner's "go".

This closes the "Still to do" list of S27-12. All rows use the installed package in disposable VMs unless stated.

| Check | Result |
|---|---|
| Ubuntu 26.04 `hosts.py main` (E27.a) | pass, 24 |
| Ubuntu 26.04 `hosts.py e27a`: killed during install, removal and Check; unreadable package database; duplicate `v0.1.0` record | pass, 19 |
| Ubuntu 26.04 `hosts.py portable` and `accept` (E27.d, D48) | pass, 52 and 48 |
| Ubuntu 26.04 packaged lifecycle: install, uninstall with data kept, reinstall, Check, Open, Remove | pass |
| Flathub app changed outside, upgrade, recovery, Open, Remove | pass on Ubuntu 26.04 (30), Fedora 43 (24), Arch (30) |
| E27.d guests, real Podman on M2, **debug build of the same code** | Fedora guest 18, Arch guest 20 (Ubuntu guest 20 in S27-12) |
| Launch, release binary on M2, 20 each | cold median 1.091 s, p95 1.231 s (limit 3.0); warm median 1.138 s, p95 1.208 s (limit 1.5) |
| Idle, release binary on M2, 5 min | no growth over `v0.1.0`; the absolute 220 MiB aim is not met here, see note. CPU 0.0202% of one core |

**Idle memory note.** The five-minute series on M2 is flat at 389,614 kB median (380.5 MiB), p95 389,748 kB. The roughly 200 MiB recorded for `v0.1.0` came from fresh sessions in VMs, so it is not comparable. The published `v0.1.0` binary measured the same way on M2 (20 s settle, 5 s sample, one run each) gives 392,677 kB against 392,557 kB for this candidate. The fresh-session VM series was **not rerun**.

**First runs that failed, all from the test scripts:**

- **Flathub rows** stopped at the last host-package step with "button not found: Open package…". `choose` in `tests/e2e/flatpak_intake.py` saw the button on the old page and clicked while the new one loaded. It now waits for the new page. The three rows were rerun in full. The same stop on Ubuntu 24.04 (S27-12) was not rerun; all its Flathub rows had passed.
- **`e27a`** looked for a file named `*receipt*`; the app writes `manifest.json`. The mode was rerun in full.

**Finding, not fixed: slow Applications page with Flathub.** Each visit asks the remote for its whole list and draws every app: 3,607 on this date. On M2 the page opens in 1.34 to 1.46 s instead of 0.13 s (57,322 page elements, 1.7 MB); in the VMs it took 1.5 to 2.4 s. `flatpak_offers` in `src/http/handlers/catalog.rs` has no paging and is not part of the search. `v0.1.0` has the same code. Stated as a known limitation; needs its own card.

**Not run on this version:** Orca; the administrator password prompt (the VMs grant permission automatically); keyboard use on M2 and with the packaged build; native GNOME and Plasma sessions with the packaged build; the popular-app matrix; the 50-cycle soaks; memory after long use.

### S27-14 · Applications page fast with Flathub

**Date:** 2026-12-30 · **Base:** `10466d2` plus this change · **Card:** S27.b, owner request before the "go" · **Decision:** [D49](02-architecture.md#decision-record).

**Changed.** `src/services/flatpak_offers.rs` (new) keeps each remote's list in memory and on disk, refreshes it in the background and serves 30 apps at a time through the catalog's search index. `src/services/catalog_publish.rs` (new) replaces eight copies of the code that stores a repository's catalog and writes 500 rows per statement. The page has its own Flatpak pager.

**Defects found and fixed on the way:** the saved offline copy was larger than its own read limit, so it never worked for Flathub; search did not filter Flatpak apps; **Refresh catalog…** on a Flatpak source failed with `unreachable` (reproduced with the `4f17d91` package).

Real Flathub (4,404 entries in the page test), M2. "Before" is `4f17d91`.

| Measure | Before | After |
|---|---|---|
| Applications page opens | 1.3 to 1.52 s | 0.14 s (0.39 s on the first visit) |
| Server time for the page, median | 337 ms | 4 ms |
| Page elements / bytes | 57,322 / 1,713,041 | 461 / 10,625 |
| Memory after ten visits, whole app | 1,309 MiB | 477 MiB (about 435 MiB before Flathub is added, both builds) |
| Refresh of a 20,000-app repository, debug build | 21.6 s | 6.0 s |

| Check | Result |
|---|---|
| `cargo test --locked` | 272 passed, 0 failed, 72 ignored |
| fmt, clippy with and without `flatpak`, frontend types and lint | pass |
| Signed Flatpak lab tests | 16 passed, 1 failed: the GTK test app is not built in the lab, as before |
| Real window with Flathub: paging, focus kept on Next and Previous, visible ring, search, Refresh | pass; keys sent through WebDriver, M2 only |
| Real Flathub app: install, outside changes, Open, Check, Remove; other origin, branch and system copy | pass |
| Search budget, 100,000 offers, release build | p95 37.88 ms |

**Test-script notes.** `cargo test --release` replaces `target/release/desktop` with a build without Flatpak, so one memory result was discarded and repeated with the right build. A copied binary does not start, because it looks for its resources beside the build folder.

**Not run on this change:** packages and VMs (the candidate files predate it), keyboard use on M1, M3 and M4, `tests/e2e/search_journey.py`, hosted CI, Orca.

**Next:** rebuild the `v0.1.1` candidate, rerun the clean install, upgrade and Flathub rows, then ask the owner for "go".

### S27-15 · Guest installs match a terminal; final `v0.1.1` candidate

**Date:** 2026-12-30 · **Candidate:** `81db276` · **Card:** S27.b · **Decisions:** D50, D51, D52 in the [decision record](02-architecture.md#decision-record).

**Defects found with real apps and fixed.** All were hidden on the development machine, which uses prepared guest images.

| Defect | Fix |
|---|---|
| Guest APT read only the release suite | `noble-updates` and `noble-security` added (`e9c18ac`) |
| The plain Ubuntu image has no HTTPS certificates | the host's list is copied in (`3067bce`, `cc9d345`) |
| Guests had no display or little shared memory without an Xauthority file; an AppImage without FUSE 2 failed silently | `2e8318f` |
| Guest and host installs skipped recommended packages; Fedora guests lacked `updates` and refused library upgrades; Ubuntu guests lacked `restricted` and `multiverse` | `134337f`, which also replaces the sound library pin of `4c82ab0` |

**Package lists against a terminal.** Ubuntu container: VLC, GIMP, Audacity, Blender and OBS Studio identical. Fedora container: VLC, GIMP and Inkscape identical except `noopenh264` in place of `openh264`. Arch container: Neovim, gedit and mpv install with no missing library.

| Check | Result |
|---|---|
| `cargo test --locked`, clippy with and without `flatpak`, fmt | 279 passed, 0 failed, 72 ignored; clean |
| Flathub upgrade row, clean install, `v0.1.0` upgrade: Ubuntu 24.04, Fedora 43, Arch | pass, with the two notes below |
| Native Discord, VS Code, Neovim on all three; guest Discord and FeatherPad on Ubuntu, FeatherPad on Fedora, Mousepad on Arch (final packages) | 41, 33 and 33 checks passed, 0 failed |
| Guest Discord, Mousepad and FeatherPad on all three (same code, before packaging) | 25 of 25 on each |
| Obsidian and Neovim from Flathub, Obsidian AppImage | pass with earlier `v0.1.1` builds |
| M2 session, real mouse, unpackaged build: drag in, drag to **Remove** | pass |

**Speed against the terminal** (`81db276`, median of three rounds after a warm-up, seconds, terminal → app; the terminal command keeps recommended packages).

| Step | Discord, Ubuntu | VS Code, Ubuntu (SSD) | Discord, Fedora | VS Code, Fedora |
|---|---|---|---|---|
| Install | 7.3 → 8.1 | 53.4 → 50.4 | 9.1 → 9.2 | 92.0 → 95.5 |
| Plan, app only | 1.5 | 1.5 | 3.6 | 6.3 |
| Remove | 5.5 → 6.1 | 27.1 → 26.2 | 3.9 → 3.8 | 66.9 → 66.2 |
| Window appears | 0.1 → 0.7 | 0.8 → 1.3 | 0.1 → 0.7 | 1.1 → 1.5 |
| File chosen to finished, app only | 15.6 | 58.3 | 18.5 | 107.6 |

The last row includes the test script's own clicks and waits. Guest installs were not compared; they took 101 to 348 s with three VMs on one hard drive.

**Notes.** "package 0.1.1 installed" failed in nine rows because the test compared with an old revision (`8d0a12e`); the installed revision was `81db276`, as intended. `v0.1.0` could not install a guest app on Fedora, its known defect. One earlier guest round is not counted: its script had reused two variable names, so logs went to the wrong files.

**Package SHA-256 (local build):** deb `9a4f95b7…1101`, rpm `e6584e20…2b8d`, Arch `43300c90…2a45`.

**Not tested:** the administrator password dialog, Orca, a system-wide install or native `.deb` on the development machine, Ubuntu 26.04 with this candidate, H.264 in Fedora guests, long repeat runs.

### S27-16 · `v0.1.1` published and verified; S27.b done

**Date:** 2026-12-30 · **Tag:** `v0.1.1` on `6c46001` · **Owner approval:** "push main and tag v0.1.1 when everything passes". Required reviewers were off (D50).

Hosted CI passed on `6c46001` (run `52783259699`). The release run `52784201253` passed all four jobs and published 15 files.

| Check of the downloaded files | Result |
|---|---|
| `SHA256SUMS.asc` with the published key alone, and with the repository's key | good signature, `EF85C147DAE8E2DC0E176BE838BC4D7ED5716891` |
| `sha256sum -c SHA256SUMS` | six files OK |
| Detached signatures of all seven signed files | valid, same key |
| Revision inside the `.deb` | `6c46001` |

| File | SHA-256 |
|---|---|
| `aio-pac-manager_0.1.1-1_amd64.deb` | `5fc55ba9f415b50d8ed9d4cc6deed7681f16023e01840f52fe560da3be2dab69` |
| `aio-pac-manager-0.1.1-1.fc43.x86_64.rpm` | `78a70cf63328f1388cad2d2d67b82a774642f2d6db3b2284119742fac1381a32` |
| `aio-pac-manager-0.1.1-1-x86_64.pkg.tar.zst` | `3f4729027fa81fce2fbc3e5ab7bbea937f2a9f1330978c663d7dcdf2a04007ae` |
| `RELEASE-NOTES.md` | `6a9384c3a044045107a2743da32f3f9338695f5636441b6e67c380f15f4d3482` |
| `SBOM.cdx.json` | `d085eaa118bea2f020443a428813741f76c56f719b74dba6e85e0a6d95f7cbdd` |
| `provenance.json` | `57e2cd8700c4e6470b19be8c60e6fb01fd357146bf7f03ac7c87bd3b8a67e1d1` |

The published key file lacks the repository copy's final line break, as in `v0.1.0`; the key is the same. The published packages were not installed; the VM checks used local packages of the same code (`81db276`).

### S27-17 · `installations.rs` split by app format

**Date:** 2026-12-30 · **Commit:** `9cddc1f` · **Card:** S27.c · **Guide:** followed as written; the script ran on the code after `v0.1.1` with no manual fix.

`src/services/installations/` has 15 files; the longest is `portable.rs` with 1,233 lines. A comparison of all statements before and after, ignoring visibility and layout, found no change except the first import line.

| Check | Before (`v0.1.1` code) | After |
|---|---|---|
| Test names | 351 | the same 351; no test file changed |
| `cargo test --locked` | 279 passed, 0 failed, 72 ignored | 279 passed, 0 failed, 72 ignored |
| fmt, clippy with and without `flatpak` | clean | clean |
| Stripped release binary | 56,555,632 bytes | 56,460,144 bytes |
| Launch p95 cold, two runs of 20 | 1.346 and 1.255 s | 1.287 and 1.228 s |
| Launch p95 warm, two runs of 20 | 1.205 and 1.245 s | 1.220 and 1.218 s |
| Packaged lifecycle, Ubuntu 24.04 VM (published `.deb` with the split program inside) | not repeated | pass: install, update check, remove, reinstall with data kept, remove the app |

The guide expects 263 passed and 71 ignored; S27.b added tests since. One lifecycle run is not counted: the VM had no virtual screen, so the app could not start.

**Not tested:** Fedora, Arch and guest installs with the split build (the code is unchanged), Orca.

**Next:** S28.a has no guide. Write it first, from the notes in the [guide index](guides/README.md).

### S28-01 · S28.a guide written and replayed

**Date:** 2026-12-30 · **Base:** `9159e6d` · **Card:** S28.a, not started. No file in `src/`, `resources/` or `tests/` changed in this repository.

The change was built in a separate copy, cut into three patches and replayed on a clean clone with the commands of [the guide](guides/S28.a.md).

| Check on the clean clone | Result |
|---|---|
| Full suite after step 1 | first run 270 passed, 10 failed; repeated 280 passed, 0 failed, 72 ignored |
| Full suite after step 2 | first run 287 passed, 6 failed, 72 ignored |
| Full suite after step 3 | 293 passed, 0 failed, 72 ignored |
| fmt, clippy with and without `flatpak`, types, frontend check and build | clean |
| `tests/e2e/update_review.py`, real window, keys sent through WebDriver, PikaOS Plasma Wayland | 15 passed, 0 failed |
| Six deliberate breaks of the recovery code, in the working copy | all caught by `tests/update_operation.rs`. One was missed at first; its test was extended. |

**The first-run failures:** 15 of 16 were `timed out waiting for a database connection`, raised before any app code ran; one was the known `in_use` failure. Different tests failed each time, while the disk was stalled 20 to 40% of the time. The same code passed when the disk was left to settle after the build. This points to disk load but does not prove it. The fast check in the guide index now builds first and says what to do.

**Found while building:** Cancel during an apply leaves the operation at `applying` until a restart. This is in published `v0.1.1`; step 1 fixes it. Open read the app record before taking the app lock; step 2 fixes it. D53 records how an app changed by another tool during an update is handed back to **Check**.

**Not run:** the S28.a gate on the three test machines, the memory and launch budget, the Flatpak suite with this change, Orca, and any real format (none is enabled).

**Next:** S28.a, following the guide, when the owner says so.

### S28-02 · S28.a done

**Date:** 2026-12-30 · **Commits:** `f3fdd60`, `4cec384`, `de8110a` · **Card:** S28.a · **Guide:** followed as written; every step matched on the first run.

| Check | Result |
|---|---|
| Start, step 1, step 2 | 279, 280 and 293 passed; 0 failed, 72 ignored each |
| Full check on `de8110a`: fmt, clippy with and without `flatpak`, types, frontend check, build, all tests | clean; 293 passed, 0 failed, 72 ignored |
| E28.a, X02, X03 (`tests/update_operation.rs`) | 13 passed, with the test provider only |
| X06 (`upgrade`, `recovery`, `library`) | 20 passed; no migration in this card |
| Signed Flatpak tests | 15 passed, 1 failed: `GTK fixture runtime is required`, the known missing test app |
| Update review by keyboard (`tests/e2e/update_review.py`, keys through WebDriver) | 15 of 15 on GNOME Wayland, GNOME Xorg and Plasma Xorg (Ubuntu 24.04 VMs) and on PikaOS Plasma Wayland |
| Update buttons on the Installed page | none |
| Launch p95 cold, two runs of 20 | before 1.270 and 1.245 s, after 1.227 and 1.230 s |
| Launch p95 warm, two runs of 20 | before 1.208 and 1.278 s, after 1.224 and 1.209 s |
| Stripped release binary | before 56,460,144 bytes, after 56,796,144 bytes |
| Idle, one start each, 60 s settle and 5 min | before 260.3 MiB and 0.03% CPU, after 276.6 MiB and 0.03% CPU |
| Memory over six fresh starts each, about 25 s settle, several windows at once | median before 201.6 MiB, after 200.6 MiB |

**About memory:** both builds sometimes start with about 14 MiB more private memory (before 2 of 6 starts, after 1 of 6). The single long run caught the new build in that state, so its 16 MiB difference is not caused by this card. Why some starts use more is not known. The 220 MiB idle target was already missed before this card (D14/D15). The six-start figures are lower because several windows share memory; use them only to compare the two builds.

**Not counted:** the first M1 and M3 runs, because their login screen had not started; and a first idle run whose windows were closed by hand.

**Not tested:** Orca, a real app format (none is enabled), Fedora and Arch with this build.

**Next:** S29 has no guide. Write it first; facts are at the end of the [S28.a guide](guides/S28.a.md#finish).

### S29-01 · S29 guide written and replayed

**Date:** 2026-12-31 · **Base:** `ed90e43` · **Card:** S29, not started. No file in `src/`, `resources/` or `tests/` changed in this repository.

The change was built in a separate copy with Flatpak 1.18.4 and libflatpak crate 0.7, cut into three patches and replayed on a clean clone with [the guide](guides/S29.md). PikaOS, Plasma Wayland.

| Check on the clean clone | Result |
|---|---|
| Full suite, step 1 | 293 passed, 0 failed, 72 ignored |
| Full suite, step 2 | first run 292 passed, 1 failed (`database is locked` while starting a test); repeated 293 passed, 0 failed |
| fmt, clippy with and without `flatpak`, types, frontend check and build | clean |
| Signed Flatpak tests, steps 1 and 2 | 15 and 21 passed; 1 failed each time, the known missing GTK test app |
| Update by keyboard in the real window, with a hard stop before and after the switch | 11 of 11 |
| `update_review.py`, built with and without Flatpak | 15 of 15 each |
| Calculator from Flathub: install, outside change to the previous version, Check, update, remove | passed; the update took about 1 s and the shared runtime did not change |

**The replay corrected the guide:** its first signed-test command failed one test with `Invalid cross-device link`, because the temporary folder was on another disk. The corrected command was run as written for both steps.

**Deliberate breaks, in the working copy:** seven of eight caught. Removing the last look at the installed version before the switch is not caught, because the comparison of the reviewed steps stops the same case. A new test covers the behavior.

**Found while building:** removing a Flatpak app does not free its files; this is in published `v0.1.1` and step 1 fixes it. Updates had the same gap; step 2 closes it. Two rules in the plan did not fit what Flatpak offers and were changed (D54).

**Not run:** the three test machines, Fedora and Arch, memory and launch time, Orca, hosted CI.

**Next:** S29, following the guide, in a cheaper-model session when the owner says so.

### S29-02 · S29 built, hosted CI open

**Date:** 2026-12-31 · **Commits:** `a8ea679`, `198c93f`, `80d7a5f` · **Card:** S29 · **Guide:** followed as written.

| Check | Result |
|---|---|
| Steps 1 and 2, all tests | 293 passed, 0 failed, 72 ignored each. Step 2 needed the allowed repeat: one test could not start (`database is locked`). |
| Full check on `80d7a5f`: fmt, clippy with and without `flatpak`, types, frontend check, build, all tests | clean; 293 passed, 0 failed, 72 ignored |
| Signed Flatpak tests, steps 1 and 2 | 15 and 21 passed; 1 failed each time, the known missing GTK test app |
| Update by keyboard, and a hard stop before and after the switch (`tests/e2e/flatpak_update.py`, keys through WebDriver) | 11 of 11 on GNOME Wayland, GNOME Xorg and Plasma Xorg (Ubuntu 24.04 VMs, Flatpak 1.14.6) and on PikaOS Plasma Wayland (Flatpak 1.18.4) |
| `update_review.py` | 0 failed, built with and without Flatpak |
| Calculator from Flathub: install, outside change, Check, update, remove | passed; update 0.9 s |
| X06 (`upgrade`, `recovery`, `library`) | 20 passed; no migration in this card |
| Launch p95 cold, two runs of 20 | before 0.966 and 0.959 s, after 0.965 and 0.940 s |
| Launch p95 warm, two runs of 20 | before 0.951 and 0.934 s, after 0.944 and 0.941 s |
| Memory over six fresh starts each, about 25 s settle, several windows at once | median before 195.1 MiB, after 195.3 MiB |
| Stripped release binary | before 56,796,144 bytes, after 56,895,088 bytes |

"Before" is the S28.a build.

**Seen on the Ubuntu machines:** `bwrap: loopback: Failed RTM_NEWADDR: Operation not permitted`, about three times after each Flatpak change, also after a removal. Most likely Ubuntu blocks the helper Flatpak starts to refresh the menu and icon caches, because the test program is not a packaged one. No check failed. Whether the packaged program shows it too, and whether a new menu entry then appears late, was not looked at.

**Not tested:** hosted CI (nothing is pushed), Fedora and Arch, the 5-minute idle run, Orca, the release packages. In the window test "the updated app opens" means that no error was shown; that the program really ran and ended well was checked in the signed tests on PikaOS only.

**Next:** hosted CI after a push, then the S28.b guide.

### S28-03 · S28.b guide written and replayed

**Date:** 2026-12-31 · **Base:** `de91c02` · **Card:** S28.b, not started. No file in `src/`, `resources/`, `database/` or `tests/` changed in this repository.

The change was built in a separate copy, cut into three patches and replayed on a clean clone with [the guide](guides/S28.b.md). PikaOS, Plasma Wayland. Every result matched on the first run.

| Check on the clean clone | Result |
|---|---|
| All tests, steps 1, 2 and 3 | 293, 303 and 304 passed; 0 failed; 72, 73 and 73 ignored |
| fmt, clippy with and without `flatpak`, types, frontend check and build | clean |
| Update of a signed `.tar` app by keyboard, with a hard stop before and after the swap (`portable_update.py`) | 11 of 11 |
| `updates_lifecycle.py`, which also opens a `v0.1.0` database | passed |
| `flatpak_update.py` | 11 of 11 |
| Update on a 40 MB disk | refused with `not_enough_space`; the old version still opens |

**Covered by tests with real files:** signed AppImage and `.tar`, a chosen newer `.tar`, forged bytes, a Slackware package signed as `tar`, the user's own files, an edited menu entry, a stop at six points, and the new file kept reserved during an interrupted update.

**Deliberate breaks, in the working copy:** 11 of 12 caught, two of them only after tests were added. Not caught: skipping the second digest check while an AppImage is copied, because the check just before it stops the same case.

**Found while building:** signed AppImages without their own version were never offered an update, and a database from a newer manager was only recognised when it had more migrations. Step 1 fixes both. The plan's two renames became one swap (D55).

**Not run:** choosing a file in the real file window, a real published AppImage, the three test machines, Fedora and Arch, memory and launch time, signed Flatpak tests, Orca, hosted CI.

**Next:** S28.b, following the guide, in a cheaper-model session when the owner says so.

### S28-04 · S28.b built, hosted CI open

**Date:** 2026-12-31 · **Commits:** `3d8fc91`, `3000cad`, `70e3616` · **Card:** S28.b · **Guide:** followed as written; every step matched on the first run.

| Check | Result |
|---|---|
| All tests, steps 1, 2 and 3 | 293, 303 and 304 passed; 0 failed; 72, 73 and 73 ignored |
| Full check on `70e3616`: fmt, clippy with and without `flatpak`, types, frontend check, build, all tests | clean; 304 passed, 0 failed, 73 ignored |
| Update on a 40 MB disk | refused; the old version still opens |
| Update by keyboard, and a hard stop before and after the swap (`tests/e2e/portable_update.py`, keys through WebDriver) | 11 of 11 on GNOME Wayland, GNOME Xorg and Plasma Xorg (Ubuntu 24.04 VMs) and on PikaOS Plasma Wayland, there built with and without Flatpak |
| Real GTK file window, driven with `xdotool` on GNOME Xorg and Plasma Xorg | 4 of 4 each: closing it changes nothing, the unsigned warning, one app with the new version, start from the menu entry with the manager closed |
| `flatpak_update.py` and `updates_lifecycle.py` | 11 of 11; passed |
| Signed Flatpak tests | 21 passed; 1 failed, the known missing GTK test app |
| X06 (`upgrade`, `recovery`, `library`) | 20 passed |
| Data made by the published `v0.1.1` program, opened with this build | one migration added, the app is listed and can be updated. `v0.1.1` then refuses that data and changes nothing. |
| Launch p95 cold, two runs of 20 | before 0.982 and 0.972 s, after 0.955 and 0.966 s |
| Launch p95 warm, two runs of 20 | before 0.945 and 0.946 s, after 0.952 and 0.968 s |
| Memory over six fresh starts each, about 25 s settle, several windows at once | median before 199.5 MiB, after 197.9 MiB |
| Stripped release binary | before 56,895,088 bytes, after 57,190,640 bytes |

"Before" is the S29 build.

**Not tested:** hosted CI, the file window on Wayland, a real published AppImage, Fedora and Arch, the 5-minute idle run, Orca, the release packages.

**For the `v0.2.0` release notes:** after the first start of the new version, `v0.1.1` no longer opens the same data.

**Next:** hosted CI after the push, then the S29.a guide.

### Handoff archive · 2026-12-27

**Historical. Not current.** This is the full text of `AGENT_CONTEXT.md` before it was shortened. Only its headings and link paths were adapted to this file. For the current state read [AGENT_CONTEXT.md](../../AGENT_CONTEXT.md).

#### Archived · AIO PAC Manager — current handoff

**Last updated:** 2026-12-27 · **Phase:** S00–S17.b completed as recorded (S07.a/S08/S09 have documented open cells); S18 deferred; S19–S22 verified; S23 complete and `v0.1.0` published (`424930eb`, run `50160055066`); **Phase 2 active: S27 implemented and M2-verified on `2e4ff1d`; cross-desktop gate pending. Phase 2 was reordered on 2026-12-27 (D41–D43); S27.a is next**.
**Repository state:** `main` has the release commit `424930eb` (tag `v0.1.0`) plus post-release ledger/context updates; published release assets are verified in S23-22 (production-signed `.deb` `5034c21d…`, RPM `e67057d7…`, Arch `8264b802…`, provenance revision `424930eb…`; all 7 `gpgv` signatures good against `EF85C147DAE8E2DC0E176BE838BC4D7ED5716891`). Frozen pre-release candidate artifacts remain in ignored `~/.cache/aio-s23/d24b7bc/` (stripped binary `85c67797…`, `.deb` `5f2ac982…`, RPM `10238616…`, Arch `cc5f5190…`). Candidate supersedes `6a2e215`/`f7874c7`/`debda6d`/`64da2a9`/`4f1f1ce`/`73dd1d8`/`9a17660`/`e9e1308`/`30a4534`/`8a92043`; prior certification does not carry over. [S23-17](evidence.md#s23-17--reinstall-removal-phase-guest-rpm-timeout-and-live-guest-log-fixes--candidate-f7874c7)/[S23-18](evidence.md#s23-18--vs-code-tarball-install-button-and-electron-entrypoint-selection--candidate-6a2e215)/[S23-19](evidence.md#s23-19--popular-app-multi-format-matrix-discord-neovim-and-vs-code-arch--candidate-d24b7bc)/[S23-22](evidence.md#s23-22--production-release-gono-go-and-v010-publication).

**Phase 2 reorder and v0.1.0 defect (2026-12-27).** Documentation only; no code changed. Reading the code showed that a Flatpak or host package updated outside the manager can no longer be opened or removed from it, and Check then leaves the row stuck. Not reproduced yet. The owner approved accepting same-app outside updates (D41), a new order with `v0.1.1` and `v0.2.0` (D42), and a reduced S27 accessibility gate (D43). [S27-02](evidence.md#s27-02--phase-2-review-owner-decisions-and-reordered-plan).

**Current S27 work (2026-12-18).** Implemented read-only update availability for exact portable copies on source commit `2e4ff1d` (after the published `v0.1.0`; tag/artifacts remain immutable). Added migration `2026_12_18_000000_add_update_bindings_and_installation_updates` (10 migrations), `update_binding_json` for new portable source installs, `installation_updates` singleton rows, `services/updates.rs`, typed `update_check` operations with desktop-only `POST /update-checks` (1–50 exact targets, idempotent), Activity per-key results, and Installed All/Updates count/filter, badges and check controls. No update action/download/timer exists; `canPlan` is false. Verified: **238 tests passed**, default+Flatpak clippy, fmt, frontend checks/build; E27 native UI with real signed loopback HTTPS fixture + prior schema smoke (`UPDATE_LIFECYCLE_PASS`, screenshots `target/e2e/s27/`); X05 launch 20 cold/20 warm (cold p95 0.971 s, warm p95 0.956 s) and loaded Installed list delta 32.32 MiB. Remaining S27 gate: X01 M1/M3/M4 new-control runs, the D43 keyboard/focus check and a recorded hosted CI result; S27 remains active. [S27-01](evidence.md#s27-01--read-only-update-availability-for-exact-portable-copies--m2-verified-cross-desktop-gate-pending).

**Owner go/no-go and production release (2026-12-18).** The owner reported the reruns complete and granted release go/no-go (`I did do the reruns, and i give it a go. You can proceed.`), recorded in [S23-22](evidence.md#s23-22--production-release-gono-go-and-v010-publication). Production release `v0.1.0` is **published** from tag `v0.1.0` / commit `424930eb1822fa0a4534079e9812a51601996128` (application source unchanged from frozen candidate `d24b7bc`; only release docs/template, packaging output-directory handling, release workflow publish checkout and ledger/context changed after the candidate). Run `50160055066` passed all four jobs (`Verify source`, `Build packages`, `Sign artifacts`, `Publish GitHub Release`) and created GitHub Release `v0.1.0` with production key `EF85C147DAE8E2DC0E176BE838BC4D7ED5716891`. All 15 assets downloaded and verified: `sha256sum -c SHA256SUMS` passes and all 7 `gpgv` signatures are good (see S23-22 for hashes). Earlier run failures (packaging ownership in `50149644960`; invalid signing secret then missing publish checkout in `50154554330`) are fixed/recorded; no artifacts were published by those attempts. The release record carries the owner attestation, known limitations and deferred cells (guest-adapter soaks deferred, Snap S24–S26, updates S27–S29, X07 owner-accepted, second-operator waived); verify downloaded assets and signatures after CI completes and append the published hashes.

**Current S23 work history (2026-12-18).** Candidate `d24b7bc` completed the Discord/Neovim/VS Code deb/RPM/Arch/tar matrix (S23-19). Owner then directed: prioritize **Flatpak and AppImage** install/reinstall/uninstall testing; stop guest-adapter 50-cycle soaks for later; defer Snap until S24–S26. Flatpak on `d24b7bc`: **50/50 soak pass**, catalog UI lifecycle pass, bundle/ref/repo picker intake pass, and same-session bundle reinstall pass; AppImage: rebuilt Type 2 fixture, **1-cycle smoke and 2-cycle reinstall soak pass** with zero residue (picker path; scripted M2 Dolphin drop harness failed, not product). Updates are not implemented until Phase 2 S27–S29; no Update UI exists. Started Ubuntu/Fedora/Arch guest soaks were stopped by owner (`STOPPED_BY_OWNER`).

**Real Flatpak/AppImage matrix (2026-12-18).** On installed `d24b7bc` with real downloads in `~/Downloads/app-matrix/`: Obsidian `1.15.1` and Neovim `0.13.0` official AppImages each passed picker → review → install → remove → reinstall → remove with distinct keys and zero residue (install 2.56/0.36 s, remove 0.76/0.16 s); real Flathub `md.obsidian.Obsidian` and `io.neovim.nvim` `.flatpakref` flows passed remote review → source apply → catalog select → Flathub install → remove, with Neovim same-session reinstall passing (`FLATPAK_REAL_REINSTALL_PASS`). Flatpak test harness now clears picker paths and selects the requested offer via `AIO_FLATPAK_SELECT`. AppImage/Flatpak updates remain unimplemented until Phase 2 S27–S29 (no Update UI); owner go/no-go followed as recorded above.

**Prior pilot observation (`e257adc`, 2026-12-16).** The owner installed the `e257adc` `.deb` on a Debian-based host. Dragging the Fedora `.rpm` of the manager into the app failed at planning with `resolve_failed` (no installation row left): local RPMs are resolved offline inside the pinned Fedora 43 guest and the manager RPM's Fedora dependencies (`flatpak`, `webkit2gtk4.1`, `libflatpak`, `xdg-utils`, …) are absent from the minimal guest image. This is a Fedora-guest request, not a Debian host install; the `.deb` is correct for the host. The Activity page shows only the error code, not the DNF detail. No candidate change was made during the pilot.

**Hybrid implementation (2026-12-17, D40, final candidate `9a17660`).** Retains native host installs, persistent integrated guest launch/removal, desktop menu export/MIME/file arguments, automatic official repositories (Ubuntu/Debian APT, Fedora DNF5, Arch pacman with pinned keyring hashes) and base-image fallback, and adds the lightweight one-click/live-status workflow, fast single-flight intake, hardlink/no-copy native payload handling, startup staging cleanup, shared primary desktop-entry parsing/selection and host entry discovery. Verified on `9a17660`: 223 tests, clippy/fmt/frontend, packaged lifecycle, one-cycle guest UI regressions and release speed/entry probes. Verified on `9a17660`: real privileged native install/check/open/remove through the app UI on M2 (local file dialog review in 2.041 s; `aio-clock-probe` installed and removed cleanly). Not yet verified on `9a17660`: full 50-cycle soaks, X05/search-memory/VM idle matrix, real OS drag-drop confirmation, and owner pilot/go/no-go. Frozen artifacts live in `~/.cache/aio-s23/9a17660/`; the release-notes template workflow paragraph was added after freezing (future builds include it). S23 remains blocked / release NO-GO.

**Owner directive (2026-12-16, D40 proposed).** Package installation must be zero-manual with at most one proceed/cancel review prompt. Owner chose the **hybrid**: matching-family packages install natively via the host package manager (one confirm + system auth); foreign formats use a guest with automatic official-repository resolution (pinned native keys), automatic runtime provisioning, and host-integrated launch. Guest integration must include host network, host HOME/files and removable media, session/system D-Bus, XDG_RUNTIME_DIR/PipeWire/PulseAudio, `/dev/dri` GPU (NVIDIA host libs), camera/USB/printing/Bluetooth where available, portals/notifications/tray, same-path file arguments and desktop/MIME integration, with a persistent per-app container and optional init for systemd/background services (Distrobox/Apx v2 model). This trades security sandboxing for usability; package scripts stay confined to the guest. Requires a new candidate and full re-certification; the current `e257adc` artifacts do not have it. Owner inputs are in D38; CI signing uses the protected `release` environment and the production key fingerprint `EF85C147DAE8E2DC0E176BE838BC4D7ED5716891` (expires 2105-11-26).

#### Archived · Read in this order

1. [AGENTS.md](../../AGENTS.md) — non-negotiable process and commands.
2. [project_requirements.md](../../project_requirements.md) — product brief, including Phase 2.
3. This page — current state, decisions, blockers and next action.
4. The active work card in [docs/plan/README.md](README.md#delivery-order), its linked sections, and the matching scenario in [docs/plan/13-scenarios.md](13-scenarios.md).
5. [docs/plan/evidence.md](evidence.md) — append-only proof for every card.
6. [docs/plan/02-architecture.md#decision-record](02-architecture.md#decision-record) — decisions and open proposals.

**Phase 2 plan (2026-12-15, reordered 2026-12-27):** [S27–S36](README.md#phase-2) specify per-copy updates, advisories, CLI automation and Open With. Follow the table order, not the card numbers. [Planning record](evidence.md#phase-2-planning-extension). S18 is deferred to the final card after S36; the Q8 publisher decision is recorded below.

#### Archived · Current status

| Card | State | Result |
|---|---|---|
| S00 | verified | SQLite/Linux baseline, clean Ubuntu runner, native launch, B0 measured |
| S01 | verified on M2 under owner waiver | Offline shell, preview mode, CSP, 800×560, WebDriver smoke |
| S02 | verified on M2 | XDG root, UI lock, verified pre-migration backup + rotation, receipts, Installed page |
| S03 | verified on M2 | Durable operations journal, review/choice/ack/cancel/reconcile, recovery, Activity UI |
| S04 | verified on M2 for native Drop | Shared staging/classify action, real Dolphin drop to Inspect files, picker handler tests |
| S05 | verified on M2 for the real AppImage lifecycle; cross-cutting cells partial | Type 2 + Type 1 install/launch/remove, menu launch without manager, negative cases |
| S06 | verified on M2 for two-copy gesture/Keep app; repair and interruption service-tested | Drag/button parity, Escape/Keep app, checks, missing-entry cleanup, drift protection |
| S07 | verified on M2 for real gzip tar; all five decoders now have a real GTK launch/removal run | Bounded tar inspect/extract, entry choice, common publish/launch/remove, foreign-archive precedence |
| S07.a | implemented; routing/F09/guards automated · native picker/drop cell open (owner authorized proceeding) | `.tgz`/`.txz` aliases, XBPS/Slackware rejection, stale/direct request guard |
| S08 | implemented; offline drafts, CRUD, signed fixture verification and native add/retire pass | Typed portable source, canonical endpoint, Ed25519 index, reviewed source changes, repositories editor |
| S09 | implemented; signed sync/swap, offline browse and exact AppImage/tar installs pass · icons/drag open | Catalog state/offers, generation swap, Discover exact install, source provenance |
| S10 | verified | E10 M1–M4 journeys, native drops, root system copy, negatives, mid-apply recovery and hosted CI pass; X07 owner-waived |
| S11 | verified for substrate; X02/X03 and CI pass · X01 guest matrix recorded, X05/X07 inherited deferrals | Rootless Podman profile, typed runner, OCI commit/launch/remove, M1–M4 GTK/Qt windows |
| S12 | verified; X01 M4 owner-waived (current Plasma is Wayland-only); X05/X07 inherited deferrals | Debian trixie profile/target, signed offers, exact/local install with receipt, dpkg read-back, GTK/Qt launch |
| S13 | verified | Ubuntu noble profile/image/keys, revision-bound targets, two-source isolation, target choice, native M1/M2/M3 source/offer journey; hosted CI `49107935463` and `49108972806` |
| S14 | verified | Fedora 43 RPM parser, DNF5 source/query/stored transaction, package-signed trust, exact local/offer lifecycle, GTK+Qt native windows, noarch and negative cases; hosted CI `49143755297` |
| S15 | verified | Arch rolling pacman profile, `.PKGINFO` parser, signed snapshot/database, exact transaction, GTK/Qt/any lifecycle, conflict/snapshot/AUR negatives; hosted CI `49160892204` |
| S16 | verified | AUR recipe source, split-output review, `reviewed_recipe` ack, disposable unprivileged builder, output validation, recipe provenance, cancel/interrupt/failed-build negatives; hosted CI `49172929504` |
| S17 | verified | Alpine apk triplet/index parser, signed source and exact transaction, musl GTK/Qt/noarch guest lifecycle, native `apk` read-back, local/source/staleness/Android/ABI/key/dependency negatives; hosted CI `49249858730` |
| S17.a | verified | Void XBPS props/files parser, pinned repodata and OpenSSH key fingerprint, `.sig2` package signatures, local one-package index, exact glibc guest transaction, native `xbps-query` read-back, GTK/Qt/noarch lifecycle, revision/signer/conflict/ABI negatives; hosted CI `49279456300` |
| S17.b | verified | Slackware pkgtools tuple/parser, signed release tree and package `.asc`, `.tgz`/`.txz` local and offer installs, inert hooks, prerequisite/base-file checks, native package log/entry read-back, GTK/Qt/noarch lifecycle, missing/collision/signer/release negatives; hosted CI `49346824799` |
| S18 | **deferred by owner to the final card after S36** | Client, migration, tests and lab fixture implemented; hosted CI `49362287654`; no production publisher. R18 is excluded from the current and Phase 2 release scopes. Option 1 chosen: owner will be the publisher when S18 resumes. |
| S19 | verified | Reviewed identity registry v1, fixture and official Debian/Ubuntu pairs, group-before-pagination SQL, source filters/query/expansion, exact per-source actions and drag, installed associations across disable/retire, custom/beta/foreign separation; 7 identity tests, fixture sync and S13 install lab, M1/M2/M3 desktop evidence; hosted CI `49385630373` |
| S20 | verified | Local NFKC/Unicode deterministic search, aliases/IDs/typo/subsequence ranking, bounded 128-scalar/8-token query, compact immutable index cached by catalog revision, IME-aware SearchBox with stale-response cancellation/history/shortcuts, disabled-source reasons, fallback icon; 7 search tests + ignored 100k budget test, native M2/M1/M3 journeys, offline search; X05 loaded-catalog budgets measured; hosted CI `49408880538` |
| S21 | verified | Bounded current-network auto selection over approved groups, registry v2 fixture portable pair with pinned fingerprints, pure scoring/tie/cache/offline/metered/deadline engines, default Install + busy/explanation and manual exact override, plan selection evidence and stale-pin recheck; 19 selection tests, controlled live HTTPS F07 reversal/install/remove/manual/keyboard M2 release-plus-M1/M3 journey; X05 binary/asset delta measured; hosted CI `49420213789` |
| S22 | verified | Version `0.1.0` candidate with isolated runtime resources, filtered production env, stable `/usr/bin/aio-pac-manager` layout, signed `.deb`/RPM/Arch artifacts, CycloneDX SBOM/provenance/checksums, optional Podman guest-runtime visibility, schema-downgrade guard and verified restore/reconciliation; 5 packaging + 8 upgrade/recovery tests, clean Ubuntu 24.04 M1/M3 packaged lifecycle + uninstall/reinstall retention (M1) + offline/malicious-env/menu smoke, M2 packaged offline smoke, clean Arch/Fedora package checks; candidate signer is local rehearsal key; hosted CI `49437227178` |
| S23 | **complete / `v0.1.0` released** | Final candidate `d24b7bc` and S23-12–S23-22 evidence: full popular-app deb/RPM/Arch/tar matrix, real Obsidian/Neovim AppImage and Flathub install → remove → reinstall, native/guest flows, diagnostics/log retention, packaged host/VM lifecycles, S23 budgets and prior 50-cycle soaks. Owner reported reruns complete and granted go/no-go; tag `v0.1.0` on `424930eb` built/signed/published via run `50160055066`; 15 assets downloaded and verified (`sha256sum -c` OK, all 7 `gpgv` signatures good with production key). Residual limitations recorded (guest-adapter soaks deferred, Snap S24–S26, updates S27–S29, X07 owner-accepted, second-operator waived, R18 deferred). Observed follow-up: enable `release` environment required reviewers |
| S27 | **implemented and M2-verified; active pending cross-desktop X01/X07** | Source `2e4ff1d` (post-`v0.1.0`): migration 10 adds portable update bindings + `installation_updates`; signed portable generations, version order/ambiguity/failure/offline/coalescing/stale/legacy/HTTP guards tests; E27 native Installed UI with real signed HTTPS fixture + prior schema smoke passed; X05 launch budgets and loaded Installed list +32.32 MiB within 64 MiB budget. No update action/download (`canPlan=false`). Pending M1/M3/M4 new-control runs, the D43 keyboard/focus check and a recorded hosted CI result |
| S27.a | **next, not started** | Apps updated outside the manager: reproduce, fix, then release as `v0.1.1` in S27.b |

**Current checks (last run):** on S27 source `2e4ff1d`, `cargo fmt --all --check`, default and `--features flatpak` clippy (`PKG_CONFIG_PATH=~/.cache/aio-s23/flatpak-libs`), `cargo test --locked` (**238 passed, 0 failed, 70 ignored**), `npm run types:check`, `npm run check`, and `npm run build` pass; `tests/e2e/updates_lifecycle.py` (`UPDATE_LIFECYCLE_PASS`, prior schema smoke), `release_launch_budget.py` (`LAUNCH_BUDGET_PASS`), and `installed_list_budget.py` (`INSTALLED_LIST_BUDGET_PASS`) pass on the release binary. Production release run `50160055066` succeeded; published assets/checksums/signatures verified (S23-22). Reproducible scripts: `tests/e2e/release_idle.py`, `release_launch_budget.py`, `release_cycle_soak.py`, `flatpak_soak.py`, `search_budget.py` (file/swap PSS), plus `packaged_lifecycle.py`, `selection_live.py`, `search_journey.py`.

**Budget:** `2a43477` packages **14.37 MB `.deb` / 15.48 MB RPM / 20.16 MB Arch**; stripped binary **55,048,304 B** (`3b2ae03b…`), unstripped **77,333,536 B**; matched per-file gzip JS+CSS **139,037 B** vs frozen **138,993 B**. X05: idle **201.13/201.15 MiB**, CPU **0.0203%**, 40 threads; loaded steady **+23.99 MiB**, post-500 **+39.29 MiB**, typed p95 **193 ms**; 50-cycle tar **0 residue, +0.38%**; cold p95 **0.972 s**, warm **0.984 s**, first migration **0.863 s**. Frozen `fc42d3f` was 366.69/366.83 MiB idle, +85.10 MiB post-500, 50 leaked staging dirs. Earlier S20 numbers remain historical. [D14](02-architecture.md#decision-record)/[D15](02-architecture.md#decision-record) remain owner-open; the 220 MiB aim is met on the measured reference session only, not a universal guarantee.

#### Archived · Decisions and waivers that must survive

- One per-user Linux app; guarded desktop writes; dev web is preview-only.
- One common `apps/<installationKey>/` managed entry per install, with provider-owned bytes where required (Q2).
- Rootless Podman for APX-like profiles, AUR builds in a disposable builder (D05/D06, no provider implementation yet).
- Local search and live network choice only among proven equivalent offers (D08/D09, later cards).
- **[Format plan only](evidence.md#format-extension-plan) (D16–D18):** S07.a archive routing, S17.a Void XBPS, S17.b Slackware `.tgz`/`.txz`. S24–S26 plan Snap after S23; [Q11](01-requirements.md#decision-checkpoints) on system scope is open.
- **S01 waiver (owner, 2026-12-12):** proceed with M2 (KDE Wayland) evidence only; **M1/M3/M4 + Orca remain open** and must never be reported as passed.
- **S12 X01 M4 waiver (owner, 2026-12-13):** skip the Plasma Xorg re-run for this pass only because current Plasma is Wayland-only. M1/M2/M3 form evidence stands. Provision a real environment when a future card requires it; do not generalize this waiver.
- **S13 Ubuntu profile:** `ubuntu-noble-apt-test` (24.04, suite `noble`, amd64) with test image `localhost/aio-ubuntu-apt-test:dev` at `sha256:89c3d4…`; real Ubuntu archive key fingerprints are recorded in the profile. Fixture labs use the separate `ubuntu-fixture` branch/key `ubuntu-fixture`, never the profile trust list. Debian and Ubuntu sources have distinct endpoint keys, cache keys, key paths, suites and images.
- **S13 target choice:** APT target ids are `family:suite:arch`; the revision-bound choice is `id@sha256:<profile digest>`. Two viable local targets require an explicit review choice; one is planned with an explanation; none is rejected. Remote offers are bound to their published profile and target revision, and forged/foreign targets are rejected.
- **S13 X01 M4:** not run because current Plasma is Wayland-only, under the owner's Plasma Xorg exception. This exception is limited to Plasma Xorg; every other required environment must be provisioned.
- **S14 Fedora profile:** `fedora-43-rpm-test` (Fedora 43, x86_64) with test image `localhost/aio-fedora-test:dev` at `sha256:76b28d5…` (`dnf5 5.2.18`, `rpm 6.0.2`, GTK/zenity and Qt/PyQt6). Base is `docker.io/library/fedora@sha256:3a515a2…`. Fedora 43 primary fingerprint `C6E7F081CF80E13146676E88829B606631645531`; fixture labs use a separate pinned RPM key.
- **S14 RPM trust:** repodata is not GPG-signed, so sources are `package_signed` plus `metadata_transport_only`; package signatures are enforced with `rpm -K` and never described as signed metadata. NEVRA preserves positive epochs and normalizes absent/0. DNF5 resolution uses stored transactions (`--store`), not parsed localized progress; the reviewed target RPM is installed from the staged payload.
- **S14 X01 M4:** not run under the same Plasma Xorg exception; M1/M2/M3 pass. No other environment may be skipped.
- **S15 Arch profile:** `arch-rolling-pacman-test` (Arch rolling, x86_64) with test image `localhost/aio-arch-test:dev` at `sha256:b6a1aee…` (`pacman 7.1.0.r9`, GTK 3.24.52, Qt/PyQt6 6.12.1). Base `docker.io/library/archlinux@sha256:0324bd7…`; image build recipe `tests/fixtures/arch/Dockerfile`.
- **S15 Arch trust and snapshot:** sources generate a scoped `pacman.conf` with `SigLevel = Required DatabaseRequired`, verify the signed `<repo>.db` and detached package signatures against the pinned key, and bind every review to the SHA-256 of the signed sync database. A package signature by another valid key, a changed snapshot, a conflict/replacement, a partial upgrade against a moved base, an AUR recipe and a foreign architecture are rejected; AUR recipes remain a separate family. `custom_signed_repository` and `signed_database` are recorded; `official_repository` and `aur_built` are reserved. The ownership slot is `pacman\0<name>\0<arch>`.
- **S15 native evidence:** M2 ran the full GTK and Qt Arch journeys; M1/M3 ran the Arch source form. M4 is skipped only under the Plasma Xorg exception. X05 remains deferred to S23 by D15; X07 is owner-waived and accessibility is not signed.
- **S16 AUR source and trust:** `aur`/`arch` is a recipe source with a bounded metadata index and pinned snapshot SHA-256. AUR rows never appear in binary offers; `recipe` trust is manual review only. Split outputs require an explicit choice; `reviewed_recipe` is bound to the full file/source/dependency graph digest; changed bytes or pins require a new review. AUR-only dependencies are rejected rather than built recursively unless already installed.
- **S16 builder:** `localhost/aio-arch-builder:dev` is pinned at `sha256:6eff6d6…` (Arch `makepkg 7.1.0`, `base-devel`, `fakeroot`, `git`, no GUI). It runs as UID 1000 with no network/display/host-home/engine socket, read-only root, private scratch, `no-new-privileges`, no added capabilities, 512 MiB/1 CPU/128 pids. Outputs are re-inspected and must match the selected name/version/arch and dependency set before the S15 Arch installer is reused. Recipe/output digests, build duration and cgroup peak memory are recorded.
- **S16 native evidence:** M2 ran the full AUR source, Recipes, cancel, split choice, acknowledgement, build/install, GTK launch and removal journey; M1/M3 ran the AUR source form. M4 is skipped only under the Plasma Xorg exception; X05/X07 remain deferred/waived as above.
- **S17 Alpine profile:** `alpine-322-apk-test` (Alpine 3.22.8, `apk-tools 2.14.13`, branch `v3.22`, x86_64 musl) with test image `localhost/aio-alpine-test:dev` at `sha256:b8e84c6…`. Base `docker.io/library/alpine@sha256:9db2934…`; image recipe `tests/fixtures/alpine/Dockerfile`. Target `alpine:3.22:x86_64`; ownership slot `apk\0<name>\0<arch>`.
- **S17 Alpine trust/format (D19):** the `.apk` is a bounded gzip triplet; the RSA signature covers the raw compressed control stream, the index signature covers every compressed byte after its signature member, the index `C:` checksum covers the control stream and `.PKGINFO` `datahash` binds the data stream. Android ZIP/`.apk`, malformed triplets, foreign ABI, changed index/checksum, wrong key, missing dependency and conflicts stop before apply. A local file is `local_origin`; a repository offer is `signed_repository`/`signed_index`.
- **S17 native evidence:** M2 ran the full Alpine source → exact offer → install → GTK launch → removal journey; M1/M3 ran the source form. M4 is skipped only under the Plasma Xorg exception. X05 remains deferred to S23 by D15; X07 is owner-waived and accessibility is not signed.
- **S17.a Void profile:** `void-rolling-xbps-test` (Void rolling, glibc x86_64, `xbps 0.60.7`) with test image `localhost/aio-xbps-test:dev` at `sha256:00d9180…`. Base `ghcr.io/void-linux/void-glibc@sha256:7eb55c4…`; image recipe `tests/fixtures/xbps/Dockerfile`. Target `void:rolling:x86_64`; ownership slot `xbps\0<name>\0<arch>`; profile digest `sha256:ae144e4…`.
- **S17.a XBPS trust/format (D20):** the package is a bounded zstd tar with `props.plist`/`files.plist`; the source pins the architecture repodata SHA-256, matches the advertised key by SHA-256 and native OpenSSH MD5 key filename, and requires the package `.sig2` RSA/SHA-256 signature. A local `.xbps` is staged under its native basename in a private `xbps-rindex` repository and stays `local_origin`; a newer remote `_4` cannot replace a selected local `_3`. The guest re-checks its synced repodata digest before apply and reads `xbps-query` after install. No interactive key import or host `xbps` execution.
- **S17.a native evidence:** M2 ran the full Void source → exact offer → install → GTK launch → removal journey; M1/M3 ran the source form. M4 is skipped only under the Plasma Xorg exception. X05 remains deferred to S23 by D15; X07 is owner-waived and accessibility is not signed.
- **S17.b Slackware profile:** `slackware-150-pkgtools-test` (Slackware 15.0, x86_64, `pkgtools`) with test image `localhost/aio-slackware-test:dev` at `sha256:bc3962…`. Base `docker.io/vbatts/slackware@sha256:93515a7…`; image recipe `tests/fixtures/slackware/Dockerfile` plus the curated 99-package runtime list. Target `slackware:15.0:x86_64`; ownership slot `slackware\0<name>\0<arch>`; profile digest `sha256:0c2c0e8…`.
- **S17.b Slackware trust/install (D21):** sources pin `CHECKSUMS.md5` and `PACKAGES.TXT` SHA-256, verify `CHECKSUMS.md5.asc` with the release key, require package `.asc` signatures, and bind the exact last-three-hyphen tuple. Local files are `local_origin`. The plan checks declared `install/slack-required` names, static ELF interpreter and base-file collisions; `installpkg` runs only after confirmation in a network/home/display-denied private guest. A fresh `pkgtools` log read-back matches files, executable and desktop entry. No solver, implicit dependency install or portable fallback.
- **S17.b native evidence:** M2 ran the full Slackware source → offer → install → removal journey; the paired lab launched real GTK3 and PyQt5 windows and removed them independently. M1/M3 ran the source form. M4 is skipped only under the Plasma Xorg exception. X05 remains deferred to S23 by D15; X07 is owner-waived and accessibility is not signed.
- **S04 open cell:** the real native picker dialog was not separately exercised; its post-selection path is covered by `TauriFake`. The real native drop **is** verified.
- **S05 open cells:** Type 2 desktop metadata/icon is not parsed (safe filename/generic icon fallback; Type 1 metadata is covered). X01 is M2-only and X07 accessibility/Orca is **not signed**. Full X03 stop-before/after matrix is partial; pending-publication reconciliation is covered.
- **S06 open cells:** native missing-export repair and native interrupted-removal recovery are service-tested only; removal while running remains the service-level `in_use` case. X07 covers Keep app focus/Escape and the button equivalent, but Orca/zoom/high-contrast/IME/RTL are not signed. X03 remains partial.
- **S07 open cells:** all five decoders now have a real GTK install/launch/remove run, but low-disk extraction was not simulated. X03 is partial. The shared provider type is still named `AppImageProvider` while dispatching both portable formats.
- **S07.a open cell:** F09 routing, aliases, preview projection and stale/direct-request guards are automated; the real native picker dialog and file-manager drop were not re-exercised for these fixtures. Do not mark those E07.a cells passed. The owner authorized proceeding to S08 with this cell open; X01/X07 and hosted CI remain open.
- **S08 open cells:** signed-index validation used `client::fake`, not a real HTTPS fixture/native enable; the new sources migration ran on fresh databases, not a pre-S08 upgrade (X06); X03 source stop-boundaries, X04 and X07 accessibility are not signed.
- **S09 open cells:** in-app drag-to-install and native Discover interaction are not exercised; icon ingestion/`GET /icons` and malformed-icon fallback are missing; ETag/304, search/pagination and large-generation memory are deferred; mid-generation process-stop and X03/X06 upgrade/X07 are open.
- **S10 verified:** QEMU/KVM guests provide M1 GNOME/Mutter Wayland, M3 GNOME Xorg and M4 Plasma/KWin Xorg; the feature-enabled catalog → review → install → launch → removal journey passes in all three, with M2 on the host. Real Nautilus and Dolphin drops of `.flatpak`, `.flatpakref` and `.flatpakrepo` reach the correct bundle/remote/source review. A root-owned system Flatpak copy remained unchanged while the manager installed and removed its user copy. Offline offers, bad signature, changed commit, branches, external ref, GTK window/menu and simulated/real system copies pass. **Owner waiver:** human X07 Orca/usability sign-off was explicitly waived for this S10 pass on 2026-12-13; machine AT-SPI evidence only, never report accessibility as passed. Mid-apply recovery is now implemented and passes: the manager was killed after Flatpak deployed the ref but before the receipt; restart recovery completed the exact receipt once and the second restart made no change (`MID_APPLY_STOP_PASS`). **Closure:** hosted CI run `49016655215` on `edc1cab` passed Rust (including Flatpak feature clippy/parser/build) and Frontend. X05 remains deferred to S23 by D15; X07 is owner-waived and must never be reported as passed. S11 is unblocked.
- **S10 environment caveat:** the binding build needs `PKG_CONFIG_PATH=/tmp/aio-s10/pc`, `RUSTFLAGS=-L /tmp/aio-s10/root/usr/lib/x86_64-linux-gnu`, `LIBRARY_PATH`/`LD_LIBRARY_PATH` to the same root, and isolated `XDG_DATA_HOME`/`XDG_CONFIG_HOME` for the fixture. `/tmp` may be cleared; recreate via the S10-01 recipe or install `libflatpak-dev` system-wide.
- **D14/D15 open; corrective series passes the aim:** `2114638` on M1 GNOME Wayland measured **217.13/217.33 MiB** over 60 samples (CPU 0.0203%). The frozen `fc42d3f` failed at 353.52/353.67 MiB; S23-03/04 record both. The owner ceiling decision is still open, but no waiver is needed for this measured pass. Do not generalize it to untested sessions or hardware.
- **X07 S23 disposition unresolved:** the recorded owner X07 waiver was explicitly for the S10 pass only. Later cards carried inherited waivers, but no dated S23 release waiver is on record; X07 accessibility/Orca/zoom/contrast/IME/RTL is **not signed/passed** and is a blocking gate until the owner records a decision or remediation. No accessibility pass may be claimed.
- The executor now uses the real portable provider for AppImage and tar; install/removal routes create durable operations. Other formats still fall back to preview/unavailable until their cards.
- Hosted CI is configured on GitHub; latest run `49437227178` on `6160498` passed. Do not invent newer results without checking the run.

#### Archived · Environment and commands

- PikaOS 4 / Debian sid, x86_64, KDE Plasma 6.7.4 / KWin Wayland (M2), GTK 3.24.52, WebKitGTK 4.1 2.52.5.
- Toolchain PATH: `export PATH="$HOME/.cargo/bin:$HOME/.laravel/bin:$HOME/.local/opt/node/bin:$PATH"`.
- Native e2e needs `tauri-driver` (`~/.cargo/bin/tauri-driver`) and a WebKitWebDriver. The working extracted binary is `/tmp/wkdriver/usr/bin/WebKitWebDriver`; `/tmp` may be cleared. Recreate with:
  `apt-get download webkitgtk-webdriver && dpkg-deb -x webkitgtk-webdriver_*.deb /tmp/wkdriver`.
- `npm run test:desktop` with `WEBKIT_WEBDRIVER=/tmp/wkdriver/usr/bin/WebKitWebDriver` and `TAURI_DRIVER=$HOME/.cargo/bin/tauri-driver`.
- AppImage lab evidence: `ClockProbe-1.2.3.AppImage` (SHA-256 `2662f30a…0bbc54`) is built from a GTK3 probe with appimagetool + static `type2-runtime`. The host lacks `libfuse2`; the static runtime uses FUSE3. Reuse `/tmp/aio-s05/` if present, otherwise rebuild from the recipe in [S05 evidence](evidence.md#s05-01--appimage-install-launch-and-safe-removal).
- Real-provider lab run: migrate the lab DB, then `cargo run --example s05_lab_install` with `AIO_S05_LAB_ROOT`, `AIO_S05_LAB_APPIMAGE`, `DATABASE_URL` and `AIO_MANAGER_EXECUTABLE=$PWD/target/debug/desktop`. UI lifecycle: `AIO_E2E_XDG_ROOT=<lab root> python3 tests/e2e/appimage_lifecycle.py` (`npm run test:desktop:appimage`).
- `cargo test --locked --test installations lab_real_appimage -- --ignored --nocapture` runs the ignored real-image provider check.
- **VM matrix:** QEMU 11 binaries remain under `/tmp/aio-qemu`. S23 reprovisioned the GNOME overlay (`~/.cache/aio-s10/vm-gnome`, SSH 2221) from a fresh Ubuntu 24.04.5 cloud image and installed GNOME 46 + Plasma 5.27.12/KWin 5.27.11 + Dolphin 23.08.5 in the same guest; `gdm3` serves M1 Wayland/M3 Xorg and `sddm` serves M4 Xorg. Both sessions were exercised on the candidate. Shut it down between sessions; no VM is running now. Rebuild or reconfigure from `tests/e2e/vm/README.md` if the overlay is lost. **2026-12-27:** `/tmp` was cleared, so QEMU, WebKitWebDriver and the fixtures must be set up again; `~/.cache/aio-s10/vm-gnome` still exists, disk not checked.
- **S23 fixture/image state:** host has `/tmp/wkdriver/usr/bin/WebKitWebDriver` and `~/.cargo/bin/tauri-driver`; `/tmp/fixtures` for S13/S15/S17/S17a/S17b remain partly present, `/tmp/aio-s10` Flatpak fixture is cleared; Podman images remaining are `localhost/aio-arch-test:dev`, `localhost/aio-fedora-test:dev`, `archlinux:latest`, `fedora:43`, `vbatts/slackware:15.0` (pinned provider test images/digests for Debian/Ubuntu/Fedora/Arch/AUR/Alpine/Void/Slackware labs are absent and share names with removed/regenerated digests; rebuild only via exact pinned recipes or restore the original images before candidate reruns). See S23-02 cell matrix for missing candidate journeys.
- **Arch fixture lab:** signed fixtures are produced by `tests/fixtures/arch/build-fixture.sh` under `/tmp/aio-s15/out`; the HTTPS fixture is the `arch-fixture` branch at `b03ed8e` (`clean/`, `mismatch/`, `bad/`). Fixture key `7BBA66A7ED673763AEEFAB287E7EFA38038B86B6`; wrong key `9146420A054892F35DEF08443225B3BDBFC9091C`.
- **Owner inputs recorded (D38):** GitHub Releases channel; CI signing only with an offline-generated key in the protected `release` environment; supported hosts Ubuntu 24.04/26.04 LTS, Fedora 43 and Arch rolling on x86_64; release/support owner `ksumesh431`; pilot with the owner and friends, including Ubuntu 26.04. The production public key is `packaging/release-public.asc`, fingerprint `EF85C147DAE8E2DC0E176BE838BC4D7ED5716891`, expiring 2105-11-26 (the longest finite GPG expiry; `0` would mean never). The private key/passphrase/revocation certificate live outside the repo in `~/aio-release-key/`. Owner added the three `release` environment secrets on 2026-12-15; the first production workflow is triggered by this `v0.1.0` publication. Fedora 43, Arch rolling and Ubuntu 26.04 LTS packaged desktop evidence is recorded in S23-09 and later S23 entries.
- **Releasing (D38):** GitHub Releases via `.github/workflows/release.yml`, tag `v*` only (manual dispatch removed). The `release` environment has required reviewer `ksumesh431`, a `v*` tag rule, and the three secrets `RELEASE_GPG_PRIVATE_KEY`/`RELEASE_GPG_PASSPHRASE`/`RELEASE_GPG_KEY_ID` (owner added them 2026-12-15; `v0.1.0` is the first production workflow run). Production public key `packaging/release-public.asc`, fingerprint `EF85C147DAE8E2DC0E176BE838BC4D7ED5716891`, expires 2105-11-26. Private key/passphrase/revocation certificate live in `~/aio-release-key/` outside the repo. Full procedure: [docs/RELEASING.md](../RELEASING.md).
- **Delegated decisions (D39):** Flatpak bundle/ref and AppImage/guest soaks are not waived; use the OS file-manager drop path instead of the flaky picker; guest soaks cover Ubuntu/Fedora/Arch only. Add a read-only `/diagnostics` page. Keep stderr plus a bounded local daily log of five 2 MiB files, trimmed at startup (10 MiB cap, no daemon).
- **S23 released (2026-12-18):** owner reported reruns complete and granted release go/no-go; `v0.1.0` published from tag `v0.1.0` / commit `424930eb` by release run `50160055066` and verified (15 assets, checksums and all 7 production-key signatures). Residual limitations/waivers (guest soaks deferred, Snap S24–S26, updates S27–S29, X07 owner-accepted, second-operator waived, R18 deferred) are recorded in `S23-22` and the release notes. Enable required reviewers on the `release` environment before future releases.
- **Phase 2 track choice (2026-12-18):** owner deferred Snap S24–S26 and directed Phase 2 (S27–S36). S27 is active and implemented/M2-verified on `2e4ff1d`. Published `v0.1.0` remains immutable.
- **Phase 2 order (owner, 2026-12-27, D42):** S27 → S27.a → S27.b (`v0.1.1`) → S28.a → S29 → S28.b → S29.a → S29.b (`v0.2.0`) → S35 → S34 → S34.a → S30–S30.c → S31 → S32 → S33 → S34.b → S36. S30.d–S30.f (Alpine, Void, Slackware updates) are deferred past S36, and S18 stays last. Enable `release` **Required reviewers** before the `v0.1.1` tag. Q16 (Flatpak auto-updates without an advisory feed) is open until S33.
- **Outside updates (owner, 2026-12-27, D41):** same Flatpak ref + origin, or same host package manager + name + architecture, stays managed at any version. Portable and guest copies keep strict drift rules.
- **S22 packaging and restore (D31):** candidate built from `fc42d3f`; immutable runtime lives beside `/usr/lib/aio-pac-manager/aio-pac-manager`, command symlink `/usr/bin/aio-pac-manager`, resource base resolved canonically before boot; `.env` and `TAURI_*` development overrides ignored, production env/display/log/session paths explicit; per-user XDG dirs 0700 and `.app_key` 0600. `.deb` reference + Fedora 43 RPM + Arch zstd package from one deterministic root tarball, with SBOM/provenance/checksums and detached signatures from candidate rehearsal key `47EE9E07C183E1BFFAF57979FBE09D7D6B14F7E1` (public key `packaging/candidate-release-public.asc`); production channel/key custody remains S23 release-owner handoff. Podman optional guest runtimes shown with version ranges and base download costs. Newer-schema databases are refused; incomplete backups are cleaned; restore requires stopped writers, verifies the snapshot, retains displaced DB, marks missing/changed manifests for review without deleting unmatched copies and reports untracked copies/unresolved operations.
- **S21 selection (D30):** bounded current-network selection runs only on automatic Install clicks; eligibility rechecks reviewed registry identity, pinned fingerprint, current source/generation, provider/profile/target, pin and approved HTTPS origin; probes cap 6 origins/3 concurrent/64 KiB per origin/1.2 s per probe/2.5 s total; cache is in-memory 30 s/3 samples keyed by origin/epoch/catalog revision, production uses fresh action epoch; deterministic estimates/tie/equal-data/offline/metered rules; evidence frozen in plan JSON/digest without URLs or bodies; apply rechecks selected source/offer/pin and fails `selection_stale` rather than switching provider. Registry v2 adds the fixed test-only portable pair; no persistence migration.
- **S20 search (D29):** local deterministic Rust search normalizes NFKC/lowercase/whitespace and keeps literal plus split-word forms; query cap 128 Unicode scalars and 8 tokens; aliases cap 8; exact/prefix/substring/typo/subsequence scores with field penalties; compact arena index cached per `catalog_state.revision` and normalization version; no search daemon, network, persistent projection or migration; SearchBox uses 150 ms composition-aware debounce, cancels stale requests, replaces history while typing, Ctrl+F/Escape, fallback icon. Repository icon ingestion/`GET /icons` remains open from S09; all current rows use the local fallback glyph.
- **S19 grouping (D28):** reviewed identity registry v1 keys on pinned endpoint, profile, native id, channel and architecture. Reviewed Debian/Ubuntu stable pairs share a group key; a separate group channel lets trixie/noble share stable while beta/foreign stay single-source. Grouping runs in SQL before pagination; exact offers and installed associations are joined only for the page. Custom sources cannot join by copying a name. No automatic install before S21.
- **S18 deferral (owner, 2026-12-15):** defer Popular to the final card after S36. S19–S23 proceed with manually configured sources. R18 is excluded from the current and Phase 2 release scopes; S23 and S36 must record the deferral. The client code remains but is unconfigured without `AIO_DIRECTORY_URL`. Option 1: the project owner will be the publisher using a release-hosted signed list and a private key in release signing custody.
- **S18 Popular directory:** `directory_state` stores the highest sequence, exact verified envelope, payload digest, key id, issued/expiry/checked times, ETag and last error. `sources.preset_digest` binds the canonical entry; `locally_edited` blocks replacement. Release config is `AIO_DIRECTORY_URL`, primary/next key ids and public keys, and a revoked-key list. The page cannot supply an endpoint.
- **S18 trust and add (D22):** the `aio-pac/directory/v1` envelope reuses the signed parser but has its own namespace and roots. Duplicate JSON keys, wrong purpose, unknown/revoked roots, duplicate ids, count mismatch, invalid/future/over-30-day/expired windows, rollback and equal-sequence changes are rejected; a failed refresh keeps the last-good list, and 304 updates only the check time. One-click add sends preset id, sequence and entry digest, re-reads the cache, auto-confirms the validated source add and schedules one catalog sync. Local edits win; explicit updates are reviewed and refuse a form that differs from the published entry.
- **S18 production gate blocked (Q8):** no owner-supplied production HTTPS endpoint, publisher identity, verification root or rotation procedure exists. The lab fixture at `directory-fixture` commit `58139cf…` and its Python verifier are not production evidence. S18 is deferred to the final card after S36; S19–S23 use manually configured sources. When S18 resumes, it must pass E18 against the real publisher.
- **S18 fixture lab:** `tests/fixtures/directory/build-fixture.py` emits signed sequences 10/11 and negative envelopes; `verify-fixture.py` is an independent Python clean-client check; `tests/directory.rs` reads the same files. Key id `directory-fixture`; test public key `Bm9NfJVn7YBA/d9s3rssT6nawbx47+TPzVxdy3mrQxU=`.
- **S18 native evidence:** M2 (Plasma Wayland), M1 (GNOME/Mutter Wayland) and M3 (GNOME/Mutter Xorg) ran the full Popular journey: empty state, refresh, one-click add, local rename, sequence 11 restart with local edits retained/no update, and bad-signature last-good. M4 is skipped only under the Plasma Xorg exception. X05 remains deferred to S23 by D15; X07 is owner-waived and accessibility is not signed.
- **S27 update e2e:** `tests/e2e/updates_lifecycle.py` (real signed loopback HTTPS fixture + native Installed UI + prior-schema smoke), `tests/e2e/installed_list_budget.py` (500-row loaded Installed list growth), `tests/e2e/release_launch_budget.py` (offline cold/warm launch). Screenshots in `target/e2e/s27/`.
- **Desktop e2e:** `tests/e2e/arch_lifecycle.py` runs the Arch source/offer journey; `AIO_S15_SOURCE_ONLY=1` runs the source form, `AIO_S15_QT=1` selects the Qt offer. `tests/e2e/aur_lifecycle.py` runs the AUR recipe journey; `AIO_S16_SOURCE_ONLY=1` runs the source form. `tests/e2e/alpine_lifecycle.py` runs the Alpine journey; `AIO_S17_SOURCE_ONLY=1` runs the source form, `AIO_S17_QT=1` selects the Qt offer. `tests/e2e/xbps_lifecycle.py` runs the Void journey; `AIO_S17A_SOURCE_ONLY=1` runs the source form, `AIO_S17A_QT=1` selects the Qt offer. `tests/e2e/slackware_lifecycle.py` runs the Slackware journey; `AIO_S17B_SOURCE_ONLY=1` runs the source form, `AIO_S17B_QT=1` selects the Qt offer. `tests/e2e/directory_lifecycle.py` runs the S18 Popular journey against the pinned `directory-fixture` commit. `tests/e2e/catalog_grouping.py` runs the S19 Debian/Ubuntu grouping journey; `AIO_S19_GROUP_ONLY=1` stops after the group/filter view and `AIO_S19_SKIP_DRAG=1` uses the exact button instead of the in-app drag. `tests/e2e/selection_live.py` runs the S21 controlled loopback HTTPS F07 origins journey with `tests/fixtures/network/`. `tests/e2e/packaged_lifecycle.py` installs/launches/checks/removes through the installed package and supports the clean-host retention phases; `packaging/build-release.py`, `package-rpm.sh`, `package-arch.sh` and `finalize-release.py` build/sign the S22 candidate. Screenshots are in `target/e2e/s15/`, `target/e2e/s16/`, `target/e2e/s17/`, `target/e2e/s17a/`, `target/e2e/s17b/`, `target/e2e/s18/`, `target/e2e/s19/`, `target/e2e/s20/`, `target/e2e/s21/` and `target/e2e/s22/`.
- **AUR fixture lab:** signed metadata/snapshots are produced by `tests/fixtures/aur/build-fixture.sh` under `/tmp/aio-s16/out`; the HTTPS fixture is the `aur-fixture-v3` branch at `a9b8214`. The builder image is built by `tests/fixtures/arch/Dockerfile.builder` and pinned in `aur::BUILDER_IMAGE_DIGEST`.
- **Alpine fixture lab:** signed packages/indexes are produced by `tests/fixtures/alpine/build-fixture.sh` under `/tmp/aio-s17/out`; the HTTPS fixture is commit `8fbe6c1` on the `alpine-fixture` branch (`clean/`, `mismatch/`, `bad/`). The test image is built by `tests/fixtures/alpine/Dockerfile`. Fixture keys are generated per build and pasted into the source editor; they are not production trust.
- **Void XBPS fixture lab:** signed packages/indexes are produced by `tests/fixtures/xbps/build-fixture.sh` under `/tmp/aio-s17a/out`; the HTTPS fixture is commit `23d1f5e` on the `xbps-fixture` branch (`clean/`, `bad/`). The test image is built by `tests/fixtures/xbps/Dockerfile`. The source editor needs the fixture `public.pem` and the `clean-repodata.sha256` pin. XBPS key filenames are OpenSSH MD5 fingerprints; remote sync never prompts for import.
- **Slackware fixture lab:** signed packages/release metadata are produced by `tests/fixtures/slackware/build-fixture.sh` under `/tmp/aio-s17b/out`; the HTTPS fixture is commit `958ad6b` on the `slackware-fixture` branch (`clean/`, `bad/`). The test image is built by `tests/fixtures/slackware/Dockerfile` from `packages.txt` (GTK3/PyGObject, PyQt5/Qt5, fonts, X). The source editor needs the fixture `slack-public.asc`, `clean-checksums.sha256` and `clean-packages.sha256`. Hooks are inert in review and run only in the private installer.
- **QEMU after `/tmp` cleanup:** if `/tmp/aio-qemu` is gone, extract `qemu-system-x86` and its dependencies with `apt-get download` (no root install); `-L` must point at `/usr/share/seabios` and `LD_LIBRARY_PATH` at the extracted lib directory.
- Known quirk: the server logs `GET 499` for static assets even when they load; direct curl and screenshots prove delivery. Do not “fix” working assets from that log alone. Activity pages do not auto-refresh; reload to see a plan reach review.

#### Archived · Next exact action: close S27, then S27.a

1. **Close [S27](work/06-updates.md#s27).** Set up WebKitWebDriver and QEMU again (recipes above). Run `tests/e2e/updates_lifecycle.py` on M1 GNOME Wayland, M3 GNOME Xorg and M4 Plasma Xorg. Do the D43 keyboard-only and visible-focus check, and record Orca as not tested. Record the hosted CI run for `2e4ff1d` or later.
2. **[S27.a](work/06-updates.md#s27a).** Reproduce the outside-update defect with a real Flatpak and host package before changing code.
3. **[S27.b](work/06-updates.md#s27b), `v0.1.1`.** The owner enables **Required reviewers** on the `release` environment first. The published `v0.1.0` tag and files stay unchanged.

Known limitation: Slackware guest packages do not resolve missing dependencies automatically.

#### Archived · Update protocol

At every material change or pause, replace stale status here and append a record to the ledger:

```text
Date / revision or working tree / card / state:
Completed steps and affected files:
Decision ID or unresolved question + owner:
Checks run, result, environment and evidence link; checks still required:
Next exact step, expected result, blocker or recovery action:
```

Keep history in `docs/plan/evidence.md`; keep this page short and current. No credentials, personal paths, launch URLs or raw package logs here.
