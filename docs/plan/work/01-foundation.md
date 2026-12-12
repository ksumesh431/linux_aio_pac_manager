# Work cards · foundation

[Delivery order](../README.md#delivery-order) · [Gate](../12-testing.md#card-gate) · [Record results](../evidence.md#record-template)

Read only the active `## Snn` section and its references. Each numbered step below is a checkpoint for a cheap session handoff. The common gate is mandatory. A card is the maximum scope, not the minimum amount to finish in one session.

## S00

**Reproducible baseline · R22–R24 · first card.** End result: a new Linux worker can reproduce the build, existing HTTP tests and a native desktop launch against SQLite. Record a real performance baseline before feature work.

**Read:** [existing system](../02-architecture.md#existing-system), [CI](../14-delivery.md#ci-and-test-environments), [commands](../12-testing.md#commands), [budgets](../12-testing.md#budgets), [E00](../13-scenarios.md#e00). Check `AGENTS.md`, `DEV_ENV.md`, lockfiles and `.github/workflows/ci.yml`.

1. Claim S00 in the handoff. Record revision, dirty paths, distro/arch/session, Rust and Node versions, DB feature set, WebKitGTK/GTK, package-tool availability and the installed framework docs path. Confirm the SQLite DB URL used by tests and desktop. Use temporary test roots; never run destructive setup against personal app data.
2. Run the current checks unmodified. Record each actual failure and whether it is missing dependencies, bad CI configuration or a code defect. Build assets and the desktop release, launch from the working tree, then measure empty startup/idle and record binary and initial JS/CSS sizes as B0.
3. Correct the existing Rust job's database service, URL and Linux Tauri build prerequisites. Match actual pinned runner package names. Keep the Node job and lockfile policy. Supply disposable testing configuration in CI. Record the exact current command list in `DEV_ENV.md` if wrong or incomplete.
4. Run from a clean checkout in CI or an equivalent clean runner; verify the default application tests, asset manifest, desktop compile and one real desktop launch. Distinguish documented workstation assumptions from measurements. Pin lab image IDs for M1–M4 and note the first X11 and Wayland cells to provision.
5. Record the baseline table and any needed budget decision. If the build depends on undeclared assets, private environment files or a running dev service, fix that specific reproducibility issue and verify again.

**Gate:** E00, X05 baseline and X08. Evidence includes exact B0 values, observed DB type, clean CI log and native smoke. Stop before replacing `Welcome`. No new package provider, new UI framework or DB schema belongs here.

## S01

**Offline application shell and capability boundary · R01–R05, R24 · after S00.** End result: the native app opens to an empty usable library shell; detached browser mode is clearly preview-only.

**Read:** [shell](../05-experience.md#shell), [startup](../02-architecture.md#startup-and-shutdown), [wire rules](../06-contracts.md#wire-conventions), [desktop boundary](../11-validation.md#desktop-boundary), [E01](../13-scenarios.md#e01).

1. Add `tests/catalog.rs` and `tests/desktop_access.rs` for `Catalog/Index`, preview and fake-desktop props. Update the welcome smoke intentionally. Add a guarded-server integration check in temporary roots; verify actual transport behavior separately from the HTTP test fake.
2. In `src/routes/web.rs`, route `/` to `http/handlers/catalog::index`. Add `src/http/middleware/desktop.rs` for desktop-only resources and shared capability projection in `handle_inertia_requests.rs`. Use the existing provider's detached/live distinction. Introduce only the runtime readiness and capability fields needed now.
3. Replace the rendered welcome page with `resources/js/pages/Catalog/Index.tsx`, `layouts/ManagerLayout.tsx` and a typed small shared `Manager` prop. Keep `Error.tsx`. Remove external fonts from `resources/views/app.html`; define system theme and focus tokens in `resources/css/app.css`. Explain empty state honestly. Wire navigation as each destination lands.
4. Scope `capabilities/default.json` to `main`. Set tested production HTTP headers/navigation policy, retain the vendored guard, and ensure normal close/quit works on GNOME without a tray. Test release asset resolution while offline. Do not assume bundled CSP covers the loopback page.
5. Add development-only `tests/e2e/` WebDriver setup and `npm run test:desktop` (pin dev tools and update lockfile if needed). A first smoke asserts title, main heading, preview separation, no console/page load failure and keyboard focus. Capture screenshots at minimum and default sizes.

**Gate:** E01, X01 shell cells M1–M4, X02 boundary, X05 delta, X07 and X08. Stop if any remote font load, detached native effect, inaccessible window or packaged development override remains. Record new dependency cost.

## S02

**Library identity, owned paths and SQLite · R15, R24 · after S01.** End result: each owned app has a deterministic private home, and the library can list verified fixture records without running an installer.

**Read:** [identity](../03-storage.md#identity-rules), [paths](../03-storage.md#paths), [library table](../03-storage.md#library-tables), [upgrades](../03-storage.md#retention-and-upgrades), [Q2](../01-requirements.md#decision-checkpoints), [E02](../13-scenarios.md#e02).

1. Implement `src/services/library.rs` and narrowly scoped key/receipt types. Resolve a shared XDG data root; pass it into `Desktop::data_dir` in `src/bin/desktop.rs`. Acquire an exclusive UI lock and prepare a verified backup **before** startup auto-migration. Do not perform the backup in `on_ready`, which runs too late.
2. Add a forward `create_installations` migration, indexes and active-slot uniqueness as specified. Add `src/models/installation.rs` with factory states, export it via `models/mod.rs`, and wire module roots. Exercise SQLite foreign key, uniqueness and timestamp behavior with actual models.
3. Implement strict receipt parsing, private directory creation and file sync/rename helpers only for library paths. Keep `pending` fixtures non-launchable. Create no public writer for arbitrary records. Tests use test-only fixture creation under private roots.
4. Add desktop-gated `GET /installed`, `handlers/installations.rs`, `pages/Installed/Index.tsx` and Installed navigation. Paginate by a deterministic name/key tie-break. Present managed versus physical location accurately. Add an empty-state view with no nonfunctional actions.
5. Add `tests/library.rs` and `tests/installed.rs`: two UI processes, duplicate slot, idempotent boot, path override, unexpected link, read-only root, backup failure and correct registry after restart. Show one fixture receipt of each proposed locator shape to validate Q2 without implementing the backends.

**Gate:** E02, X02, applicable X03/X06, X01/X07 for the new screen and X08. Stop on ambiguous ownership or an unverified upgrade path. The fixture list is test data only.

## S03

**Durable operation protocol · R15, R16, R22 · after S02.** End result: a test-only deterministic provider can drive a real journal, review page, cancellation and restart without duplicate effects.

**Read:** [journal](../03-storage.md#journal-tables), [state machine](../04-operations.md#state-machine), [scheduling](../04-operations.md#scheduling-and-contention), [activity routes](../06-contracts.md#routes), [E03](../13-scenarios.md#e03), [X03](../13-scenarios.md#x03).

1. Create forward migrations for `operations` and `operation_events`, `models/operation.rs`, closed state/intent/observation types and stable typed failures. Start with tests for legal transitions, duplicate intent keys, stale confirmation, missing acknowledgements and cancellation boundaries.
2. Implement `src/actions/operations.rs` with submit, choose, confirm, cancel and reconcile requests. Persist a transition and event together with revision comparison. Test the same and conflicting duplicates, including two simultaneous confirmations on independent DB connections.
3. Add `src/services/executor.rs`. Bind the single desktop runtime, wake-after-commit and startup scan using `configure_laravel` and `on_ready` in the existing desktop composition. Ensure UI readiness cannot race recovery. Keep all I/O outside transaction closures. Implement test provider observations in test support only.
4. Add `operations` index/show handlers, choice/confirmation/cancellation/reconciliation sub-resources and routes. Add `Activity/Index.tsx`, `Activity/Show.tsx`, review/progress controls and minimal polling. Handle close/menu/tray exit during a commit and a forced restart. No full-page poll while idle.
5. In `tests/operations.rs` cover typed handler responses, persisted state and duplicate behavior. In `tests/recovery.rs` use real file DBs and restart barriers. Drive the operation through every relevant checkpoint with an isolated deterministic effect. Verify launching two workers cannot apply the same row twice.

**Gate:** E03, X02/X03/X06, X01/X07 for activity, X05 idle, X08. A green HTTP redirect with no result observation is insufficient. Stop before connecting any real provider.

## S04

**One intake path for drop and picker · R01–R04, R14 · after S03.** End result: a real local file reaches safe bounded inspection exactly once by either interaction. No provider mutation in this card.

**Read:** [native bridge](../06-contracts.md#native-bridge), [intake](../07-intake.md#intake), [classification](../07-intake.md#classification-order), [limits](../11-validation.md#limits), [E04](../13-scenarios.md#e04).

1. Add `tests/intake.rs` with temporary regular files, duplicate, unsupported, cancelled picker, portal grant loss and boundary fixtures. Use `TauriFake::script_open_files` for the picker, and invoke the same domain action for a native selection. Assert zero backend calls.
2. Implement `src/actions/intake.rs`, the bounded native handle mapping and a cheap first-pass classifier in `src/services/packages.rs`. Store no picked absolute paths in the journal. Preserve package-specific markers for later adapters; defer complex recognition until their cards. Unknown, malformed and known-unavailable are distinct outcomes.
3. Register the actual `WindowEvent::DragDrop` path for `main` in the Tauri builder hook. Map native enter/leave/drop to constant UI signals and trusted Rust selection. Add `file_selections::store` with the injected native picker. Both paths enforce readiness, count, open-handle safety, staging and digest before review.
4. Add `components/ApplicationsTarget.tsx`, picker shortcut, overlay, batch rows and resume-on-focus logic. Ensure no repeated intake on reload, no JS path handling and no stolen focus from an unsaved form. Test cancellation while copying and stale inputs after restart.
5. Verify one real drop per file from Nautilus and Dolphin, including Unicode, spaces, portal-granted file and multiple items, on native desktop cells. Verify all originals and files outside staging are byte-for-byte unchanged.

**Gate:** E04, X01 M1–M4, X02, X03 input, X05 responsiveness, X07/X08. Failure of a file manager's native Drop blocks this card even if its picker works. After evidence, next is [S05](02-library.md#s05).
