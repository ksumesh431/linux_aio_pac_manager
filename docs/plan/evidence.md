# Verification ledger

[Plan](README.md) · [Current handoff](../../AGENT_CONTEXT.md) · [Gate rules](12-testing.md#card-gate) · [Scenarios](13-scenarios.md)

Use this as an append-only record of work, decisions and actual proof. The root handoff is the short current view. Link a durable sanitized CI run, artifact, review or compact result summary; do not commit large binaries, recordings or raw machine logs. An unavailable link is not proof. Copy the form, replace every placeholder and give the entry a unique heading such as `S05-01`. On a failed gate record the failure now and later append a correction referencing it.

## Initial state

**No implementation card is verified.** The planning baseline was source inspection at `44f39cf`. No application, provider, native desktop, latency or release results are implied by the design. The first implementation record belongs to [S00](work/01-foundation.md#s00).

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
G2 implementation: scope, ownership and failure/recovery review:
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
