# Work cards · Phase 2 terminal, Open With and release

**Order since 2026-12-27 ([D42](../02-architecture.md#decision-record)):** S35 → S34 → S34.a run after S29.b. S34.b runs after S33, then S36.

[Order](../README.md#phase-2) · [Gate](../12-testing.md#card-gate) · [Fixtures](../12-testing.md#fixtures) · [Evidence](../evidence.md#record-template)

## S34

**Read-only CLI and machine contract · R32 · after S35.** End result: automation can query the real user registry, including saved update results, with or without a running GUI.

**Read:** [dispatch and locks](../18-cli.md#execution-and-locks), [S34 commands](../18-cli.md#command-map), [machine output and exits](../18-cli.md#machine-output-and-exit-behavior), [Q14](../01-requirements.md#decision-checkpoints), [E34](../13-scenarios.md#e34).

1. Inventory shipped actions/projections and executable path. Extend S35's strict pre-Tauri dispatch in `src/bin/desktop.rs` and add a focused CLI module. Preserve `--open-with`, `--launch`, no-args GUI and the separate preview-server binary. Implement help/version and validate all arguments before doing work. Prefer locked standard/existing parsing facilities; justify any dependency with measured delta.
2. Add current-schema read-only registry access for status, search, sources/Popular, recipes, installed/location, updates and Activity. Advisory reads arrive with S34.b. Share domain queries and progress projections; keep the JSON contract independently versioned. Add bounded wait that observes an existing operation without advancing it. Empty/wrong-root/locked/future schema cases get precise safe output.
3. Write process tests in `tests/cli.rs` using a real disposable file DB and F13. Check exit map/schema/idempotent reads in a headless arbitrary working directory and while the GUI owns the writer lock. Assert no DB creation, migration, port, clock-driven idle work, provider/network effect or changes to detached web behavior. Record binary/CLI latency and GUI delta.

**Gate:** E34, X02, X04 offline, X05, X06 readonly/schema compatibility, X08, plus regression on the real desktop menu/fast launcher. No writer entry point added here.

## S34.a

**Headless journal, file/app plans and explicit confirmation · R33 · after S34.** End result: terminal users can inspect, plan, choose, confirm, check, launch and remove exact copies with the GUI closed.

**Read:** [writer and restart rules](../18-cli.md#execution-and-locks), [S34.a commands](../18-cli.md#command-map), [operation state machine](../04-operations.md#state-machine), [X03](../13-scenarios.md#x03), [E34.a](../13-scenarios.md#e34a).

1. Extract only reusable startup/action wiring from desktop; add real headless `init`, same file DB, verified backup before migration, existing writer lock and readiness/recovery. Boot a bounded foreground executor without Tauri services or network listener. Add guarded, durable **unconfirmed** review/staged-artifact handoff across CLI processes, including choice and expiry. Keep interrupted **confirmed** work under existing reconciliation rules.
2. Wire file inspect/plan using native intake with CLI-supplied paths, exact/auto offer and recipe creation, old launch fast path, installed check/repair/removal and Activity choose/confirm/cancel/reconcile. Reuse the same typed authorization and verification checks. Implement stable submit keys and redacted JSON errors. Preserve journal event and provider timing on SIGINT.
3. In process tests create a review, exit, confirm from another PID and independently verify publication. Use two invocations and a live GUI for busy races, a stale plan and expiry, changed staged bytes, duplicate key with different intent and interrupted provider effect. Assert zero implicit consent, no auto retry, no second writer, no provider effect during file inspection. Exercise one real portable plus one real Flatpak or guest path in an isolated VM, including menu launch for the new receipt.

**Gate:** E34.a, X01–X06, X08; X07 on changed desktop flows if any. Also run the E35 cases that need a CLI writer holding the lock. Do not report headless support based on a Tauri fake or one in-memory process. Leave source/update scheduling commands to S34.b.

## S34.b

**Source, update, advisory and scripting parity · R32/R33 · after S33.** End result: a script can exercise the same current product actions with typed input, explicit consent and inspectable exit results.

**Read:** [S34.b command map](../18-cli.md#command-map), [JSON/exit contract](../18-cli.md#machine-output-and-exit-behavior), [auto policy](../16-updates.md#automatic-updates), [E34.b](../13-scenarios.md#e34b).

1. Add source add/edit/enable/disable/retire/refresh, Popular refresh/import, updates check/plan/policy, advisory list/refresh and one due-pass `maintenance run`. Read typed bounded JSON source definition from file/stdin; reuse live domain validation and sources' explicit review, including stale edit and preset local-edit protection. Respect saved mode, network, advisory and native prerequisites; no per-command shell or privileged shortcut.
2. Add terminal usage documentation and machine-output examples for plan → assert provider/target/version/effects → exact confirm → result (plus cancellation/recovery). Mark read/write distinction with UI open, initialized schema requirements, display/authorization constraints and explicit digest handling. Inventory shipping GUI actions and prove command coverage one by one, using the same native actor for mutations. Exercise JSON reliability with a plain external consumer and a packaged PATH invocation.
3. Run real source/offer plus installed update and remove from separate CLI invocations, including stale source/candidate, advisory block, held writer lock, offline read and one genuinely due auto case with GUI closed. Verify policy persists and the next GUI launch shows the same Activity history and exact copies. After a repeat due pass assert no extra apply; invalid JSON keys/extra fields must never reach a provider.

**Gate:** E34.b, X01–X06, X08; X07 for any changed UI projection. A mutation available only through desktop HTTP or a CLI-only confirmation bypass fails parity. Desktop-only gestures can use the equivalents defined in the command map.

## S35

**Linux Open With for supported packages · R34 · after S29.b.** End result: a supported selection opens the correct inert preview through a real Nautilus/Dolphin chooser, with one primary manager.

**Read:** [registration](../19-open-with.md#registration-on-linux), [activation and intake](../19-open-with.md#native-activation-and-intake), [exceptions](../19-open-with.md#exception-behavior), [E35](../13-scenarios.md#e35).

1. Inspect the actual S22 package layout. Audit MIME results/chooser discovery for each shipped family on M1–M4, including portable vs Slackware tar and Android APK. Extend maintained desktop/MIME packaging resources with the visible stable handler and literal `%F`. Verify `desktop-file-validate`, exec parsing, install/upgrade/removal cache lifecycle and unchanged default associations.
2. Add the first strict pre-Tauri argument dispatch, limited to the existing `--launch`, `--version` and `--diagnostics` forms plus `--open-with`; S34 extends it. Wire the typed native activation mode in `src/bin/desktop.rs` and shared handle intake in `services/intake.rs`. Use cold readiness or bounded same-UID warm handoff of descriptors; test batch counts, invalid input, wrong peer, socket/stale startup and lost response. Keep the web API and CLI write authority unchanged. Connect opaque preview keys to focus/queue UI; preserve existing edits/reviews and provide redacted native feedback when the page is unavailable.
3. Execute F13/E35 in real file managers with the installed package, both closed and open manager. Exercise relative/URI/symlink, portal grant, filenames with Unicode/spaces/percent/option-like text, duplicates, mixed failures, low space, missing provider, shutdown/restart, hosted tests and independent no-mutation/readiness checks. Prove each advertised family, file format variant and conditional Snap assertion handling only where Snap already shipped. Lost focus or offline preview must not lose other work or run code.

**Gate:** E35, X01–X08 as applicable, actual file managers and packaged candidate. MIME labels or parser-only tests do not certify Open With. No default takeover, broad association, second GUI or file/path write API.

## S36

**Phase 2 release certification · R28–R35 and existing release scope · after S34.b.** End result: one frozen signed native artifact with upgrade, provider isolation, terminal behavior and Open With verified.

**Read:** [Phase 2 traceability](../01-requirements.md#phase-2-traceability), [S22 package and backup](04-completion.md#s22), [release decision](../14-delivery.md#release-decision-and-support), [E36](../13-scenarios.md#e36).

1. Freeze candidate version/hash, build features, host/provider support and actual advisory/auto eligibility matrix. Package the existing runtime plus the CLI entry and package handler metadata. Reuse S22 signed packaging/SBOM/provenance. Test clean installation with no checkout, and N−1 upgrade from the real currently shipped artifact including older receipt schema, existing sources, ambiguous legacy provenance, no opt-in and pending/repair operations. If Snap was shipped, preserve its approved scope and test independent no-daemon regression.
2. Re-run affected E27–E35 (without the deferred E30.d–E30.f) and X01–X08 on that same candidate, plus existing applicable S23 release journeys. Prove same-name multi-format update isolation in the desktop and CLI, advisory changes/staleness, unattended eligibility, old/new recovery, source/receipt/launch compatibility and actual Nautilus/Dolphin Open With. Record automated tests separately from real providers/host matrix; get evidence for new cells (historical waivers do not automatically cover Phase 2).
3. Compare startup/idle/asset/CLI/guest/disk costs against the certified S23 baseline in the same sessions. Run supported restore/roll-forward rehearsal: DB restore alone does not downgrade updated software, and a user app's own data migration is independent. Publish only after the candidate gate passes, with maintenance owners, tested capabilities/limits, CLI schema/exit references and release/incident notes in the ledger.

**Gate:** E36, X01–X08, verified release artifact and disposition of every R28–R35 criterion. A failed known required cell or broken prior workflow blocks release. Record a new candidate and re-run affected gates after any repair; no new feature in this card.
