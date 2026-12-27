# 12 · Test strategy and quality gates

[Acceptance scenarios](13-scenarios.md) · [Evidence ledger](evidence.md) · [CI and release](14-delivery.md)

## Card gate

Each implementation card owns its acceptance result. Later certification re-runs integrated behavior; it cannot be used to postpone evidence required now. The allowed statuses are `planned`, `active`, `blocked`, `verified`. No green-by-assumption and no skipped failures.

| Gate | Required before moving on | Evidence |
|---|---|---|
| G0 · ready | Predecessor verified (except S00), requirement IDs, exact acceptance, dependencies and decision checkpoints known. Record actual starting revision and relevant tool versions. | Current handoff; decision links; chosen fixture and environment. |
| G1 · behavior | Demonstrate the prior missing behavior or fault. Add meaningful tests for the public outcome, boundary failure, side effects and recovery where relevant. | Test names, first failure/observation and final run, including negative assertions. |
| G2 · implementation | Smallest vertical change for the card. Version-matched docs checked; migrations, routes, props and ownership policies agree. No speculative runtime components. | File list, interface/schema delta and dependency/size rationale. |
| G3 · automated | All applicable Rust, frontend and build checks plus this card's `E` case and `X` automatic checks. Run true commit/worker tests for durable effects. | Exact commands, result, environment, test counts, logs/artifact references. |
| G4 · real use | Native, provider, accessibility, network and performance checks in the [applicability matrix](#gate-applicability) for this change. | Real screen/session/backend evidence. Record failures and retests; a fake or Xvfb alone cannot sign a native cell. |
| G5 · handoff | Expected UI, DB, file and provider postconditions proved; no open failed acceptance or critical/high issue. Update trace, ledger and root handoff before changing active ID. | One [record](evidence.md#record-template) and the first action of the next card. |

For a shared `X` suite run the cases that exist at this point and are affected by the change. Example: S01 tests shell startup and focus on all four desktops; S04 adds actual drop, and S05 adds launch and removal. Do not build later features to pass early checks. When a capability lands it inherits the entire relevant contract immediately.

If a required machine, provider, public key, endpoint or test cannot be obtained, mark `blocked`, identify the exact missing evidence and keep the same card active. Do not start the next feature. A check may be `not applicable` only because the card does not affect that layer; give a reason tied to this table, never “no environment”.

## Layers

| Level | Test target | Recommended method |
|---|---|---|
| L1 · pure Rust | ID mapping, archive path normalization, classifiers, transitions, version/arch mapping, ranking and network math | Deterministic table cases next to the pure rule. Include boundary values and invariants, not line-by-line restatements. |
| L2 · application | Each handler, authorization and input branch, Inertia projection, database constraints, outcome events | `#[laravel::test]`, `app.get/post/patch/delete`, real SQLite, factory states, Inertia and DB assertions. Keep `refresh_database()` in `src/testing.rs`. |
| L3 · I/O contract | Actual file layout, application service interactions, runner arguments, network decoding, source signatures and fakes | Real temp directories for filesystem semantics, scripted `TauriFake`, process/HTTP fakes with unexpected calls forbidden, deterministic clocks. |
| L4 · multi-process | True commit, worker claims, two concurrent requests, backup/migration and forced restart | Disposable file DB and XDG roots, independent connections/process lifetimes. No surrounding rolled-back test transaction. Start the real guarded embedded server for transport tests. |
| L5 · UI integration | Component states, focus, navigation, errors, query history, polling and no live actions in browser preview | Render actual Inertia page in WebKitGTK automation. Add a frontend-only unit test runner only when a substantial isolated UI rule warrants it. |
| L6 · provider/system | Signed fixture repositories, Flatpak user installation, guest resolver, launcher export and backend observation | Disposable Linux VM user, local fixture registry/mirror, real pinned libraries and runtime, independent read-back. |
| L7 · user acceptance | OS file-manager drag, real GTK/Qt apps, tray absent, network changes, offline cold start, clean install and upgrades | Native GNOME/Mutter and KDE/KWin sessions on Xorg and Wayland. Manual signed-off steps where automation cannot act through a compositor. |

### Harness details

- Call `node .agents/skills/writing-laravel-rust-apps/scripts/docs-path.mjs`; read the installed `testing.md`, `inertia.md`, `processes.md`, `http-client.md` and relevant subsystem chapters. Start from `tests/welcome.rs`, `tests/api.rs`, `src/testing.rs` and the vendored `src/testing.rs`.
- For a native HTTP feature test create `TauriFake::new().with_data_dir(unique_temp_root)` and inject `fake.handle()` using the installed service swap API, or `ApplicationBuilderExt::with_tauri_fake` on the test builder. Bind the matching test runtime too. Use `script_open_files(Some(...))` and `None` for selection/cancel. Assert recorded UI effects, not just redirects. Never use the fake's shared default directory for filesystem operations.
- Bind `process::fake()` / `client::fake()` to a named handle, deny stray calls, assert exact allowed invocations and no forbidden side effects. If using a custom bounded runner, swap its concrete fake. Use `app.freeze_time()` / `app.travel(...)` for expiry and an injected monotonic timer for network samples. Do not wait on arbitrary sleeps.
- For L2 test enqueue and executor steps separately: observe the committed-intent contract in L4, rather than expecting a spawned task inside Laravel's rollback transaction. Use a unique disposable DB for each restart test, a barrier at each real journal checkpoint, bounded deadlines and explicit process cleanup. Only test builds may have failure-injection hooks.
- Native UI automation: S01 adds a development-only `test:desktop` script using the standard WebDriver protocol against `tauri-driver` plus Linux `WebKitWebDriver` and the built `desktop` executable. Verify compatible tool versions first. Separate driver/fixture files in `tests/e2e/`; no automation server in the shipped app. Use accessible roles/labels and wait for observable states, not fixed delays. See [Tauri WebDriver](https://v2.tauri.app/develop/tests/webdriver/manual-setup/).
- A page-triggered synthetic drag validates overlay behavior only. True drop acceptance requires an OS file manager and the actual Tauri event path. Use VM display recordings or a manual run with the matrix form below when compositor restrictions prevent automation. No unsupported GUI-control tricks or global policy changes.

## Commands

Run the applicable commands individually from the repository. In a non-interactive shell use the PATH instructions in [AGENTS.md](../../AGENTS.md). S00 records baseline failures before making a change. Full app-code gate runs both sets because a changed Rust handler can break TS props and a renderer change affects the desktop bundle.

```sh
node .agents/skills/writing-laravel-rust-apps/scripts/docs-path.mjs
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
npm ci
npm run types:check
npm run check
npm run build
cargo build --locked --bin desktop
```

`npm ci` is a clean setup step in CI and after dependency changes, not a requirement to reinstall unchanged local dependencies per test. Build assets before running desktop smoke. Stop any dev asset server and ensure no `public/hot` is influencing the release run. Use `cargo run --locked --bin desktop` **in the isolated test environment** or `npm run desktop` for the documented native check.

Proposed commands once their owning cards have provided them:

```sh
npm run test:desktop
cargo test --locked --features flatpak
cargo clippy --locked --all-targets --features flatpak -- -D warnings
cargo build --locked --release --bin desktop --features flatpak
```

The first command is added at S01; the `flatpak` feature and full dependency jobs start at S10. Also keep a stripped-build capability check. A native test must point at the intended binary variant; avoid overwriting the full artifact with a subsequent stripped build. Record `cargo test --locked --test <actual_target>` while iterating, then the full applicable gate. Use versioned, declared scripts for VM/provider jobs; do not report a planned script as having run.

## Fixtures

Store tiny original fixture source, manifests, expected identities and creation instructions in `tests/fixtures/`. Generate package binaries in isolated builds, pin toolchain digests and record SHA-256. Keep built fixtures, test drivers and VM files in `${AIO_LAB_ROOT:-$HOME/.cache/aio-lab}`, which survives a reboot, and add them to `tests/e2e/setup-lab.sh` (created in S27). Do not add new `/tmp` defaults. Keep large artifacts and private signing material out of the source tree. Each VM starts from a known snapshot, with an ordinary test account, isolated XDG roots, no personal home mounts, empty manager state, a preserved document sentinel and one unrelated package. End by comparing inventory and restoring the VM snapshot.

| Set | Contents and independent oracle |
|---|---|
| F01 · desktop | Tiny original `Clock` (GTK) and `Sketch` (Qt) apps. Window title reports fixture version and a test-only backend label; button opens a file chooser, writes to a test document, and exits. Include same-name different-publisher and no-icon variants. |
| F02 · portable | AppImage(s) for claimed types, malformed header and wrong CPU; prebuilt tar variants for every decoder, multiple/absent entries, source-only and invalid inventory. Record expected bytes, modes and entry path. |
| F03 · Flatpak | User fixture remote with two apps sharing one runtime, second branch, bundle and references. An external user ref and a system ref are preservation sentinels. |
| F04 · distro | Pinned profile bases, each family's local GTK and Qt binaries, signed test repository, dependency pair, wrong arch, unsatisfied version, changed key, previous version and unrelated package. Include DEB targets with different dependency viability. |
| F05 · AUR | Original small known recipe archive, matching `.SRCINFO`, reviewed auxiliary file, split output, failed build, changed content, cyclic dependency metadata. No arbitrary community code in automated tests. |
| F06 · discovery | Stable signed directory and portable index generations, updated/expired/invalid variants, two equivalent verified offers, unrelated namesake, untrusted fast source, duplicate endpoint, icons and 100,000 synthetic offers with 50,000 groups. |
| F07 · network | Controlled HTTPS origins with independent latency, throughput, outage, redirects, size/Range behavior, changed ETag, timeout and 304. Inject a test trust root only into fixture builds or an isolated fixture VM. Never weaken release validation. |
| F08 · recovery | Last-release DB plus receipt inventory, interrupted checkpoints, missing/mutated export, busy locks, insufficient disk, empty and corrupted DB copies, and an unrelated canary file outside each owned root. |
| F09 · package archives | Matched portable and Slackware `.tgz`/`.txz` pairs, hyphenated names, different build tags, optional guest-only script marker, original XBPS package plus a second revision, incompatible musl package, mixed/late/partial metadata and corrupt streams. Record expected family, tuple, inventory, entry and whether extraction is permitted. Use F04 for real profiles, signed trees and native read-back. |
| F10 · Snap extension | Public, strictly confined, Store-asserted GTK and Qt fixtures with corresponding `.assert` files, exact app IDs, two revisions, required preinstalled bases and independent digest/permission evidence. Include mismatched assertions, unsupported confinement, a second OS user, unmanaged instance, unrelated snap, data sentinels, missing daemon and expired change history. Record how to obtain the exact public fixtures without private account state. |
| F11 · update pairs | Preserve F02–F05/F09 version A receipts from the S23 schema; make compatible versions B and C in signed source generations. Keep same-named installed apps across formats, an unmanaged copy, another branch/profile, source retarget/revocation, same version with new bytes, wrong arch, bounded-space and changed dependency variants. For S27.a add a user Flatpak ref and a host package that were updated outside the manager, the same pair uninstalled outside it, a ref whose origin changed, and a real `v0.1.0` registry with a stuck `needs_repair` row and a duplicate host package pair. Provide exact old/new backend/version/digest, same stable key/home, expected change set, unowned sentinels and native compare/read-back oracles. |
| F12 · advisories | Separate purpose and signing roots with absent/complete/partial coverage, known CVE/fixed boundary, EOL date, deprecation, exact known-bad build and verified withdrawal. Add namesakes, source/binary/backport cases, wrong key, expiry/304/replay, record cap, failed refresh and publisher reference text. Keep public authoritative records and release round-trip evidence distinct from fixture outcomes. |
| F13 · terminal and Open With | Clean installed artifact with stable desktop ID/CLI path and isolated XDG roots, old registry, operation stamps for subprocess/restart, no-display shell, write-lock holder, portal-granted and expiring file, mixed accepted/rejected paths, Unicode/spaces/% names, unrelated archive/default app entries and packaged native activation. Record stdout/exit, open ports/processes, handler registrations and independent app/backend state. |

## Desktop matrix

Choose actual supported distro images at S00 and record release, kernel, architecture, graphics, WebKitGTK, GTK, Qt, portal, file manager, compositor and session backend. Repeat on release candidates. The environment in [DEV_ENV.md](../../DEV_ENV.md) is a useful development target, not proof of four sessions.

| Cell | Session requirement | Native source and dialogs | Installed workload |
|---|---|---|---|
| M1 | Current GNOME/Mutter native Wayland, no tray extension | Nautilus, GNOME portal, also test Qt-origin file drop | GTK and Qt Wayland clients; X11-only fixture via XWayland |
| M2 | Current KDE Plasma/KWin native Wayland, include PikaOS if available | Dolphin, KDE portal, also test GTK-origin file drop | Qt and GTK Wayland clients; X11-only fixture via XWayland |
| M3 | Maintained distribution still offering GNOME/Mutter **Xorg** | Nautilus, GTK picker, no Wayland-only assumption | GTK and Qt X11 clients |
| M4 | Maintained distribution still offering Plasma/KWin **Xorg** | Dolphin, Qt-origin drop and native picker | Qt and GTK X11 clients |

Use separate maintained images for native X11 when the current GNOME or Plasma release no longer offers an Xorg session. A native Wayland client under an X11 host, XWayland on a Wayland desktop or Xvfb by itself does not meet M3/M4. Verify actual backend through test-app toolkit reporting and compositor/session evidence, not environment variables alone. Include the oldest and newest advertised GTK/Qt generations (target GTK 3/4 and Qt 5/6 where supported), 100% and 150% scale, 200% zoom, dark/light, keyboard and an IME. Document unsupported combinations explicitly and never count a missing required cell as passed.

### Gate applicability

| Change class | Required at that card, in addition to own `E` case and G0–G5 |
|---|---|
| S00 baseline | Measure initial budgets and inventory supported lab cells. Prove one real native launch, prepare remaining sessions before UI acceptance. |
| Shell, input, drop, launch, uninstall, desktop behavior | X01 and X07 on M1–M4 for changed gestures/screens. Test both native file managers, drag and equivalent picker. |
| Persistent state, worker and filesystem | X02, X03 and affected X06 migration/restore cases in disposable roots; native restart on the reference image. |
| Install, update, check or removal of any format | Step 8 of the [common provider journey](13-scenarios.md#common-provider-journey) for each affected format: change it outside the manager and prove a next step that works. |
| Every new package family | Local and catalog paths when applicable, valid provider + missing/invalid case, launch GTK and Qt, remove and restart. Run X01 on M1–M4; require different-family host for foreign packages, plus X02/X03. |
| Snap extension only | S24 proves the approved scope and daemon behavior in disposable machines. S25/S26 repeat the real desktop matrix with system authorization, a denied request, independent daemon state, snapshot restore and an unaffected second user. Compare a clean host with no snapd. Never exercise system changes on the developer machine. |
| Repositories, feeds, selection and downloads | X02 and X04 deterministic tests plus controlled live transport. X01/X07 for changed UI. Production directory round trip required at S18. |
| Catalog, search, dependency or background changes | X05 measured delta versus prior gate; search vectors where relevant. All cards record lightweight impact even if zero. |
| Phase 2 updates/advisories | X02–X06 for changed metadata and state, X01/X07 for visible controls, plus real [common update journey](13-scenarios.md#common-update-journey) for each enabled adapter. Use exact old/new provider oracles and healthy unaffected copies. For S33 measure opt-in/off idle and actual bounded due work; never infer automatic success from a scheduled row. |
| Phase 2 CLI or Open With | Use real subprocesses, installed PATH/desktop registration and file DB. X02/X03 for changed transport/recovery, X04–X06 for offline/budget/compatible DB behavior as applicable. X01/X07 on new native gestures and exception screens; test both file managers and cold/warm states. No inherited pass for historically waived cells. |
| Interim release (S27.b, S29.b) | X01–X08 for what changed since the last release, on the exact candidate. Clean install and upgrade from every published version on each supported host. One install → open → remove run per officially supported format. List every cell not re-run in the release notes. S36 still runs the full matrix. |
| Package and release | X01–X08, full provider matrix on candidate artifacts. Upgrade N−1 and clean install, run offline and rollback drills. |
| Every handoff | X08, evidence and context review. No implementation card may be marked verified solely from code reading. |

**X07 in Phase 2 ([D44](02-architecture.md#decision-record)).** For S27–S36, X07 requires keyboard-only use and visible focus on every changed screen. Record Orca and each other X07 item not run as **not tested**. This never counts as an accessibility pass.

## Budgets

Proposed targets, **not measured results**. Establish a reference release machine at S00: x86-64, 4 logical CPUs, 8 GiB RAM, SSD, documented graphics/compositor/scale and power mode. Record baseline `B0` from the current shell. Reconcile a baseline already above a target with the owner and document the decision before coding around it. Include system WebView subprocesses and isolate provider costs.

| Metric | Test and provisional gate |
|---|---|
| Cold start | Launch → first interactive screen offline with built assets and no external requests on the critical path. 20 clean launches, p95 ≤3 s and no more than 20% regression vs B0. Separately report first migration and cold provider bootstrap. |
| Warm start | 20 relaunches with current schema and cache, p95 ≤1.5 s. No synchronous full source sync. |
| Idle | After settling 60 s, sample process tree for 5 min. Mean CPU ≤1% of one core, no continuing refresh/poll/guest activity with no scheduled work. Report p95 proportional set size (PSS) for process tree; target ≤220 MiB empty and ≤B0 + 40 MiB empty. |
| Loaded catalog | 100,000 offers, 50,000 groups; ≤64 MiB extra steady PSS vs empty. 500 deterministic warm searches, ≥20 typos and non-Latin queries. Backend p95 ≤100 ms, last keystroke → settled visible results p95 ≤300 ms including debounce. Record cold index build separately. |
| Responsiveness | Show drop/gesture feedback ≤100 ms p95; visible progress within 1 s of phase change. No GUI-thread package work; no single UI task over 100 ms during test transfers. |
| Frontend | Initial compressed JS + CSS ≤300 KiB or approved baseline adjustment; first page props ≤128 KiB excluding paginated review detail. No external fonts, icon CDN or bundled browser. |
| Disk | Measure stripped manager binary and assets (target ≤B0 + 20 MiB), database/index footprint, shared base, per-install deltas, cache and retained profiles separately. Icon cache ≤64 MiB, optional downloaded artifacts ≤512 MiB, bounded logs per [policy](11-validation.md#data-handling-and-observability). |
| Reliability | 50 sequential fixture install/remove cycles per adapter in the lab with zero changed unrelated files/refs, zero growing orphan count and no sustained >10% warm memory growth after returning to idle. No unbounded queue. |
| Selection | At most 6 origins, 384 KiB probe payload total per action, 2.5 s total deadline for comparison, excluding native package solving. No probes from search. |
| Phase 2 maintenance and activation | Compare with the verified S23 candidate in matched sessions as well as the prior card. No periodic update/advisory work when policies are manual and UI idle; log pass count, bytes, DB work, CLI wall time and resident process count. Respect [due-work caps](16-updates.md#automatic-updates), authoritative [feed caps](17-advisories.md#feed-and-provenance), and bounded [activation handoff](19-open-with.md#native-activation-and-intake). Measure stop-boundary scratch and old/new image/payload space separately. |

Use sorted nearest-rank p95 (`ceil(0.95 × N)`), keep sample count, raw sanitized series and commit/tool versions. Measure cold/warm, app-only vs guest, idle vs import separately. Never sum RSS across shared pages as if it were PSS. Any new dependency records purpose, alternatives considered, binary/asset delta, runtime/idle impact and license in [evidence](evidence.md).
