# 13 · Acceptance and end-to-end test catalog

[Gate and lab setup](12-testing.md) · [Work cards](README.md#delivery-order) · [Result template](evidence.md#record-template)

These are executable **test specifications**, not claims that automation or results exist. For each run record environment, exact fixture digests, steps, observed values and evidence. Use `E05/M2/appimage/picker/qt`-style variant IDs. Each required variant gets an independent result. “Install worked” without an independent observation is insufficient.

## Common provider journey

Run this for each format when introduced, substituting that provider's independent oracle. Repeat for each supported file path, a published offer where available and each [required desktop cell](12-testing.md#desktop-matrix). Use original GTK and Qt fixture apps, not only a command returning zero.

1. **Arrange.** Restore the clean VM snapshot. Record host package inventory, installed provider IDs, source configuration, XDG app list, free space and digest/mode of the original input. Create a user document, unrelated app and external same-name sentinel. Verify no owned copy exists.
2. **Inspect.** Use the interaction under test (native drop, picker, offer button or in-app drag). Wait for exactly one review. Compare name, version, provider/profile, arch, trust, bytes and effects to the fixture manifest. No app window, installation, launcher or changed host configuration. Cancel; confirm clean private scratch and identical live baseline. Repeat the **same interaction** for the successful run. Record separately any explicitly prepared reusable base.
3. **Apply.** Accept the exact review, send the same confirmation again, then navigate away and return. Observe one operation, one backend effect, meaningful progress and no frozen input. Wait for `succeeded`, not just an accepted request.
4. **Verify.** Check `installed` row, matching receipt hash, one `D/apps/<key>/`, provider-specific locator, correct launcher/icon, no temporary stage and no duplicate menu item. Observe installed identity independently of the app. Re-present the same package; no automatic replacement.
5. **Use.** Close the manager. Start from the desktop menu. Confirm the correct GUI/version/backend and interact with the window. Use file dialog or documented portal path to read a fixture, save a document and exit. Reopen manager, Open the app, and Show in folder. Confirm the same copy and origin, then close the fixture app.
6. **Remove.** Cancel one removal and verify ability to launch. Then remove via button or drag target. Confirm this copy's provider absence with an independent query, absence of owned exports/live directory, removed history and preserved original, user data, other app and host database. Reopen and verify it stays removed. Retry the old removal request: no additional effect.
7. **Negative run.** Reset and try a damaged file, wrong architecture, missing prerequisite and externally changed post-install artifact. Assert specific safe failure, no substitute, no accidental deletion and actionable recovery. Pair with [X03](#x03) for interruption points.

For S25/S26 record the [Q11-approved system inventory](15-snap.md#scope-gate) separately. Preview and cancel still leave it untouched. After confirmation compare each daemon change against the approved set. Prove data retention by restoring the verified snapshot in the lab. All unrelated system objects and distro package databases must match their baselines.

## E00

**Baseline · R22–R24.** Start from a clean checkout or isolated copy, record revision, lockfile checksums and tool versions. Run [current checks](12-testing.md#commands) and capture failures before changing anything. Confirm actual selected DB is SQLite by opening a disposable DB with migrations. Load `/`, `/api/version` and `/up` as appropriate. Build assets, launch desktop from the checkout offline and inspect the rendered page, DB filename and tray/close behavior. Record startup, PSS and asset B0. After S00 CI correction, repeat from clean Linux CI with the native build dependencies. No PostgreSQL service required. Log the rest of the matrix inventory and unresolved gaps.

## E01

**Desktop boundary · R01–R05, R24.** Launch desktop without network or tray and verify a real local shell. Resize to minimum. In detached web mode expect preview and no native effects. Send direct requests to each available desktop route outside the desktop runtime; expect rejection. In an embedded-server integration test exercise legitimate guarded access and rejection of a request missing its required desktop authorization. Verify web write CSRF behavior on a real app action when present. Confirm no external font/script request and inspect actual response CSP. Repeat M1–M4 and keyboard path. No message claiming a fake provider is installed.

## E02

**Registry · R15, R24.** Fresh temporary XDG tree → launch twice → one migrated DB. Use a fixture receipt to render an installed row; change label and version and confirm the directory key stays fixed. Try two reservations for one slot, a concurrent UI launch, relative XDG override, read-only root, broken parent and a path containing spaces. Expected: one active owner, no second migration, explicit storage problem on invalid roots and no changes outside the tree. Restore from pre-upgrade backup and verify DB integrity plus receipt counts. Browser DB remains independent.

## E03

**Operation protocol · R15, R16, R22.** With the test-only deterministic adapter and a real disposable journal, submit → plan → await review. Assert no mutation. Try expired digest, unknown choice and a conflicting duplicate request. Confirm a valid revision twice concurrently and assert exactly one effect. Simulate cancellation at planning, safe preparation and non-interruptible commit. Verify phase labels and actual final state. Restart at every [X03](#x03) checkpoint. A deterministic fake is valid for this executor contract only; provider cards require the real tool.

## E04

**Native intake · R01–R04, R14.** On each desktop drag in, leave, and then drop an inert known file. One operation only after drop. Test picker cancel, two distinct files plus a duplicate, Unicode and `%` names, a portal-granted file, unreadable input and a rejected URI. Verify each item has correct status and no pathname leaks, no code executes and the UI remains responsive. Move the original after staging; preview is still based on the staged bytes. Use the S03 test harness to change staged bytes before confirmation and assert rejection. Until a real provider lands the production result is known family plus unavailable, never simulated success.

## E05

**AppImage · R07, R14–R16.** Run the [common journey](#common-provider-journey) for Type 2 and the specified compatible Type 1 fixture. Verify the installed payload digest independently and executable permission on the copy only. A test fixture can record explicit launch to prove preview never executed it. Test missing metadata/icon fallback, ordinary ELF, invalid internal layout, runtime/FUSE unavailability and a non-executable data filesystem. An incompatible runtime cannot be masked as a working launch.

## E06

**Removal · R16.** Create two different owned slots with identical display names and one unowned lookalike. Drag one to Remove, release outside, then repeat and choose **Keep app**. No effects. Confirm the review identifies only the intended source. Try while running → `in_use`; close and remove. The other app, sentinel, data and original file remain. Repeat with missing export, user-modified launcher and an extra payload file. Recheck may restore a provably missing projection, never overwrite a modification or delete unknown content. Verify metadata-only removal for a proved externally missing copy.

## E07

**Tar · R13–R16.** Run common journey with each supported compression and a one-wrapper directory. Verify entry selection with an unambiguous and a two-binary archive. Submit a stale choice ID and ensure no path can be introduced. Test no entry, invalid ELF, duplicate normalized paths, special entry, changed PAX path, nesting and expansion limits and truncated stream. A sibling canary outside staging must be unchanged; no candidate is published on failure. An Arch package or AUR snapshot must not reach generic extraction.

## E07.a

**Archive dispatch · R13–R16, R25, R26.** Start with S07 and F02/F09. Exercise each case through the native picker and a file-manager drop. Record the detected family, visible action and whether the portable extractor was called.

| Fixture | Required result |
|---|---|
| `Clock.tgz` and `Clock.txz`, valid prebuilt app, no package metadata | [Common journey](#common-provider-journey) for both. Re-present identical bytes as `.tar.gz` or `.tar.xz` while installed → same slot. An earlier S07 receipt still launches and removes. |
| `desk-clock-1.2-x86_64-2.tgz` and `.txz`, root `install/slack-desc`, matching payload, with/without hook | Slackware. No portable action, extraction or script. At S07.a show `provider_unavailable`; at S17.b the same cases enter Slackware review. |
| Native `.xbps` and a copy with a generic tar suffix matching its actual compression | XBPS. No portable action or extraction. At S07.a show `provider_unavailable`; at S17.a resolve via native metadata. |
| Valid `AppRun` first, complete package metadata after entry 2,001 | Same package result as markers first, never portable. Repeat with an extra conflicting marker at the end → reject. |
| Wrapped distro package, hook alone, half a plist pair, conflicting Arch/AUR/XBPS/Slackware markers, wrong codec, truncated or over-limit scan | Reject each incomplete, conflicting or unreadable variant. No partial payload, launcher or installed row. |

Submit the install action directly on unavailable and invalid items, including a stale S07 preview labeling a package as `tar`; confirm the executor cannot reserve a portable slot. Cancel and restart in the scan. Compare the original hashes, outside sentinel, hook marker and scratch inventory. Repeat E07's entry-choice and invalid-path cases.

## E08

**Repository changes · R17.** Add a signed portable source, validate the normalized endpoint and fingerprint, confirm the reviewed change and inspect the DB. Add equivalent endpoint spelling → same source/conflict. Open two edits, commit one then submit the stale revision → no lost update. Change the endpoint/key and revalidate; invalid change preserves old config. Disable offline, re-enable after verification and retire. Confirm no host package config changes and no deletion of installed copies. Test a disabled draft, invalid scheme, wrong target, excessive public-key data and unmanaged source.

## E09

**Catalog publication · R14, R17, R19.** Publish F06 generation A, refresh, inspect icons and select exact portable offer by button and in-app drag separately. Complete the common journey for AppImage and tar from the verified index. A correctly hashed `tar` offer containing a Slackware or XBPS package must fail classification without installation or provider switching. Begin B, stop midway and restart; search/browse sees complete A only. Submit valid B, observe one pointer change. Repeat while disabling source: no B resurrection. Test zero-count signed generation vs accidentally truncated input, bad icon fallback, stale ETag, artifact digest mismatch and offline cached browse. No half-listed generation or broken launcher.

## E10

**Flatpak · R06, R14–R17.** Compare real user and system inventories and remotes before/after. Configure a known signed user remote. Run common journey for bundle, known `.flatpakref`, reference requiring a new-remote review, and remote app offer. Verify exact ref/commit/branch and one visible desktop entry. A `.flatpakrepo` drop must lead to source review only. Cancel a transaction before commit, change a commit between plan/apply, and try an existing unmanaged ref. Verify old system copy, other branch, external remotes and shared runtime remain. Check disabled adapter build reports unavailable.

## E11

**Managed runtime · R01–R04, R12, R24.** In a disposable VM, load a pinned minimal base and known GTK and Qt fixture layers with the test harness. Independently inspect local engine mode, base digest, build-time resource grants, labels, runtime user, active mounts and launch entry. Show a functioning window in M1–M4 with file dialog; close it and verify zero orphan guest processes. Verify base sharing and incremental disk delta across two apps. Remove the first while retaining the second. A remote engine, missing rootless support, wrong digest, missing display access or foreign image ID must stop that operation only.

## E12

**Debian · R08, R12, R14–R17.** Use a non-DEB host. Complete common journey from a signed APT source and a local `.deb`. Inspect the disposable guest package database with `dpkg-query` independently; compare version including epoch, arch, selected dependencies and executable ownership. Test an `all` package with incompatible dependency, invalid Release chain, wrong suite, changed package and blocked removal of base software. The host inventory and unrelated guest are unchanged.

## E13

**Ubuntu · R08, R14, R17.** Repeat E12 for Ubuntu on a foreign host. Import the same display name from independent Debian and Ubuntu suites with distinct pins. With two viable targets, choose Ubuntu in review; verify only the Ubuntu image and source keys. With one compatible target, explain it. With none, reject. Disable Ubuntu during resolution and assert stale plan rejection. Recheck Debian still launches; neither source's keys or metadata can authenticate the other.

## E14

**Fedora · R09, R12, R14–R17.** Non-RPM host, local binary `.rpm` plus a Fedora offer. Run common journey. Compare full installed NEVRA and executable file owner through RPM queries in a new inspection container. Test same name with another epoch, source RPM, `noarch`, bad signing key, changed repo metadata and unsatisfied dependencies. Verify unsigned metadata is never labeled authenticated. No host RPM database changes.

## E15

**Arch · R10, R12, R14–R17.** Non-Arch host, signed Arch source and each claimed `.pkg.tar.*` variant. Common journey plus native pacman installed query for name, epoch/version/release and architecture. Ensure classifier chooses pacman over tar and an invalid package signature rejects. Use a mismatched base snapshot; require a coherent profile refresh or block. Compare host and separate installation databases before/after.

## E16

**AUR · R11, R14–R17.** Find the F05 package in the synced recipe source and repeat by dropping its snapshot. Read all files before confirmation; assert no `makepkg` or hook ran. Cancel once. Select one split output, acknowledge the exact graph and build. Compare recipe and produced package digests, actual installed package identity and guest app launch. Confirm the disposable builder has no desktop/home access and was removed. Test changed digest, invalid checksum, dependency cycle, unreviewed extra input, failed build, cancellation and collision with a pacman-owned slot. The default auto-selection cannot choose a recipe.

## E17

**Additional family · R12, R14–R17.** On a glibc host run the common journey from a signed Alpine index and a compatible local Alpine `.apk`. Verify musl guest, correct branch, native package database and launch in the guest. Supply an Android APK, incompatible binary and wrong repository key. Reject without falling through to tar. Verify no new host package privilege or architecture-specific code in UI handlers.

## E17.a

**Void XBPS · R12, R14–R17, R25.** Use F04/F09 on a non-Void host. Record the glibc base digest, exact XBPS versions, pinned repodata and installed database before the run.

1. Re-run [E07.a](#e07a) with Void enabled. Install `desk-clock-1.2_3.x86_64.xbps` while a newer `_4` is on the mirror. Require `_3` with the original digest and only the planned signed dependencies. Repeat the [common journey](#common-provider-journey) from the exact signed offer, testing the source button and drag independently.
2. Query the installed XBPS database from a fresh guest. Match full version, architecture, configured state, dependency set and executable owner to the plan and receipt. Check only the expected hook marker appeared inside the installer after confirmation. A second revision conflicts with the live slot.
3. Try musl against glibc, a malformed plist, a changed signer, wrong index pin, invalid package signature, missing shared library and a repository revision change at commit. Require rejection or fresh review with no automatic key import, substitution or portable extraction.
4. Cancel resolution, interrupt image publication and restart twice. Remove one of two guest apps. Compare the remaining launch, host package inventory, source settings, app homes, shared layers and original files to their expected states.

## E17.b

**Slackware · R12–R17, R26.** Use F04/F09 on a non-Slackware host with a pinned stable profile. Record the verified release tree and initial package log list.

1. Repeat [E07.a](#e07a) with both guests enabled. Complete the [common journey](#common-provider-journey) separately for Slackware `.tgz`, Slackware `.txz` and a verified tree offer. Compare the portable pair: only portable installs get a managed payload; only Slackware installs produce guest pkgtools records.
2. For `desk-clock-1.2-x86_64-2.txz` verify the hyphenated name and build `2`, package log, owned executable and desktop entry in the published image. A harmless `doinst.sh` marker must be absent in preview, after cancel and on the host, and present in the installed guest. Also test a valid package without a hook.
3. Try a wrong description, script-only input, SlackBuild, mismatched compression, wrong release/architecture, missing prerequisite, base-file collision, unsigned replacement and changed build tag. Require a specific failure or fresh review, no implicit dependency install and no portable fallback.
4. Interrupt the install and later the removal, each from a clean baseline. Reconcile twice. Verify retained documents, the original archive, a still-launchable Void guest and the host inventory. Remove only the approved image and its owned projections.

## E18

**Popular repository lifecycle · R17, R18.** Publish signed directory sequence 10 on a controlled endpoint. Fetch on a clean install. One click on an eligible preset must create exactly one source and schedule sync with no second data entry. Edit it locally, publish sequence 11 with a changed value and compare the diff; local edits win. Test Add twice, Edit first, existing conflicting endpoint, stale submission, withdrawn entry, bad signature, sequence rollback, expired envelope, 304, offline restart and key rotation. Preserve prior good list on every invalid replacement. Repeat publish → fetch → add → edit against the release publisher; log actual sequence and public fingerprint, never signing material.

## E19

**Source grouping · R20.** Load F06 verified equivalent offers, a same-name unrelated app, beta channel and an unsupported profile. Collapse → expand → select → return. Count proven groups and individual rows; query, scroll and focus remain. Confirm exact source/card drag pins that specific offer. Edit or disable the source from another visit; old selection must fail rather than switch. Deleting a source cannot orphan an installed copy. Confirm a custom repository cannot gain automatic equivalence by copying an app name or component ID.

## E20

**Search · R05, R19, R20, R24.** Load 100,000 synthetic offers. Run all [ranking vectors](10-discovery.md#ranking-specification) by direct rule and typed UI query. Include empty, punctuation, composed text, IME, typo, aliases, no matches, invalid filter, page boundary and rapidly changing query. Delay the older response deliberately; last input wins. Toggle sources and navigate Back. Replace the active generation between pages and verify a coherent restart. Disconnect networking and repeat: zero new requests to package servers. Capture X05 metrics and icon fallback counts.

## E21

**Default Install · R20, R21.** Use both unit-level fake measurements and controlled live origins. Reproduce [all numeric vectors](10-discovery.md#worked-examples-for-tests). With A fast and B slow, click Install, inspect reason and cancel. Switch network epoch and reverse speeds; B must win. Complete B and compare receipt, package digest and observed provider. Test disabled/revoked fast alternatives, shared origin, cached dependencies/base, ignored Range, missing size, captive response, all unreachable, metered connection, tie, more origins than allowed and deadline. Manual A never silently changes. Reconfirm an expired review and require fresh selection evidence.

## E22

**Distribution · R15, R16, R24.** Install the signed candidate on clean supported VM images without a checkout, `.env`, Node, Rust or dev asset server. Launch from menu and unrelated working directory while offline; verify templates, assets, logs, migrations, launcher path and user permissions. Perform one complete install/launch/remove through the packaged binary. Run [X06](#x06) including failed migration, restore and rollback compatibility. Uninstall the manager package, verify data retention policy, reinstall and reconcile existing installations. Test installer metadata and checksum/signature verification.

## E23

**Per-user release acceptance · R01–R26.** Freeze the candidate artifact hash. In fresh users repeat all three [product journeys](01-requirements.md#product-outcome) and the common journey for each promised input/provider and desktop cell, including E07.a and E17.a/E17.b, with every X suite. Match required cells to actual evidence, compare budgets to B0 and the previous release, exercise recovery and support diagnostics. Have a second operator follow the handoff from scratch. Any unresolved required cell or critical/high defect blocks release. Produce the release decision and support owner record.

## E24

**Snap feasibility · R15, R16, R24, R27.** Require the recorded Q11 decision first. Use F10 on a disposable system with an ordinary desktop user, OS-managed authorization and a second user. Record the [scope-gate observations](15-snap.md#scope-gate) and supported versions.

1. Compare read-only observations on the supported host, a host missing snapd and a partially confined host. No authorization prompt, daemon setup or system mutation during inspection. Deny the OS request at commit and verify the resulting state.
2. Using the approved lab procedure, install an exact asserted desktop snap. Disconnect after submission. Recover the original change, verify installed identity, confinement, connections and a single working menu entry. Compare all effects to the reviewed set. Test a change made by a competing client.
3. Demonstrate a running instance in another session blocks removal. Exercise a refresh and an external removal/reinstall of identical bytes. Prove that neither can be removed as the original manager-owned generation. Inability to distinguish the replacement blocks this gate.
4. On a clean positive run, preserve data sentinels, verify the retained snapshot, remove the intended instance and demonstrate recovery of the sentinels from that snapshot. Verify unrelated user data and shared bases. Record separate costs for the client, provider and retained data. A lab proof alone does not certify the UI.

## E25

**Local Snap · R14–R16, R27.** Repeat E24 through the guarded desktop implementation. Run the [common journey](#common-provider-journey) for an asserted `.snap` with known proof and a `.snap` plus `.assert` selected together in both orders. Check one review and one install, exact revision, strict confinement, real menu launch, restart and removal with a verified restore. No original input path, assertion contents or credentials in props or logs.

Try unrelated SquashFS, an AppImage, orphan or conflicting assertions, a renamed file with altered bytes, a local unasserted snap, classic/devmode, missing base, existing unmanaged copy and missing `system_snap`. Verify each routes correctly or stops before mutation. Test OS denial, failed snapshot, lost daemon, incomplete change history, an automatic refresh and a concurrent reinstall. Use [X03](#x03) at every external boundary. No second request, adoption, name-only cleanup or deletion of the replacement is permitted.

## E26

**Snap Store · R14–R17, R19–R21, R27.** Refresh the supported public subset with F06/F07/F10 and the real Store. Search offline with a typo, expand sources and verify no requests. Reconnect and choose a verified offer by button and drag separately. Complete the common journey and compare app ID, revision, digest, ownership slot and removal outcome to the local case. Check the selected channel against the Store observation. The same instance supplied by file and Store cannot be installed twice.

Make Snap the fastest, only or fully cached offer. Require explicit selection and zero automatic probes. Try a different publisher, moved channel, bad native digest, unsupported architecture, interrupted refresh and a disabled source between review and confirmation. Preserve last-good data, reject stale plans and never change the selected revision silently. Retire the source with an installed app; verify the receipt, launch and safe removal. Repeat E22/E23 on the extended candidate with R27 and the full X matrix before release.

## X01

**Desktop interoperability.** For each applicable M1–M4 cell record actual session and client backend, GPU/scale, file manager and portal. Start via menu with and without tray, open, cancel picker, drop, confirm, launch GTK and Qt fixtures, interact with a dialog, save/reopen a test document, switch focus, resize, close/reopen, remove and check menu disappearance. Test XWayland-only fixture separately on M1/M2. Verify a picker success does not mask failed OS drag. A compositor restart must not lose durable state.

## X02

**Validation and ownership.** For each [validation stage](11-validation.md#validation-order) use the normal accepted fixture and a rejected boundary variant. Cover forged/stale IDs, conflicting form variants, missing transport authorization, invalid key/architecture, malformed directory, unsafe archive, swapped files, unsupported endpoint, signature failures, unowned external resources and untrusted display text. Assert the next layer was not called, unrelated files/refs match before-state and diagnostics have no private marker. Use owned fixtures only.

## X03

**Interruption matrix.** In a disposable process DB stop the test process immediately **before and after** each boundary below. Restart twice. Record provider request count, SQL state, staging, live entry, exports and retained data. Assert second startup makes no additional changes.

| Boundary | Required final state |
|---|---|
| Input copy / staged digest | Discard partial bytes or recover a complete verified preview; reselect lost handles. |
| Plan / approval / application claim | Clear stale permission; show review before any new effect. |
| Reservation / provider intent | If no effect is proved, close pending reservation safely. No repeat install on mere intent. |
| Tool exit / observed identity | Exact ownership proof → finish once; uncertainty → visible repair with slot held. |
| S25–S26 assertion acceptance, daemon request / change ID, terminal result, retained snapshot / removal | Follow [Snap recovery](15-snap.md#recovery-decisions) per effect. Record residual changes, no duplicate mutation, verified retention before deletion. |
| Directory rename / export / SQL publication | No partially launchable app. Publish missing owned projection only with matching provider and receipt. |
| Removal withdrawal / provider removal / cleanup | Restore unchanged entry if effect never took place, finish exact proven cleanup, or preserve both sides for repair. |
| Source mutation / generation swap | Old complete generation or verified new one, never partial; check external remote and source revision. |
| Out of space, busy database, second UI or worker panic | No corrupt success, lost acknowledgement of uncertain work or unrelated mutation. Recover on next launch. |

## X04

**Network resilience.** Distinguish no network, timeout, failed TLS, temporary server error, rate limit with retry time, unsupported redirect, partial content, slow transfer, invalid digest, valid 304 and a captive HTML page. Assert retry counts, hard time and byte caps, unchanged last-good data, clean temporary state, stable manual choice and explicit reason. Disconnect before startup, during sync, between review/commit and during a provider effect. Local app browsing/removal stays usable.

## X05

**Lightweight budget.** Follow the [measurement protocol](12-testing.md#budgets). Measure empty and loaded idle, cold/warm launch, rapid search, import and 50 repeated lifecycle operations. Compare manager and provider trees separately. Count database size, active/obsolete generations, residual images, cache bytes, network requests, handles and threads before/after. Report samples, median, p95, delta and threshold. A leak or budget breach is a failing case, not a note for the next feature.

## X06

**Schema and restore.** Start fresh and from a copy of the last shipped schema with an app from each available backend, custom sources, retired copy, unresolved operation and preserved documents. Compare counts and receipt digests after migration. Inject a failed migration in a test build, interrupted backup and unavailable disk. Prove no partially migrated transaction is accepted. Restore a verified snapshot to a separate path, run integrity and ownership reconciliation, then open the supported version. Refuse unsafe downgrade of an incompatible newer DB.

## X07

**Accessibility.** Without a pointer, open picker, review/cancel, install, launch, remove, change sources, search and recover an error as those features land. Check visible focus, safe destructive focus, Escape, keyboard return, Orca announcements, contrast, font scaling, high-contrast and reduced-motion preferences, IME and RTL text, minimum window and 200% zoom. Compare empty/error/loading/long-label screenshots. Ensure every drag action has an equivalent control.

## X08

**Handoff audit.** Begin from `AGENTS.md` and `AGENT_CONTEXT.md`. Locate exactly one active or next card, its predecessor evidence, decisions, affected requirements and a reproducible next action. Check every linked local section exists, status agrees with evidence and no test claim lacks a real result. If blocked, the next session must be able to reproduce or obtain the missing evidence without rereading the entire plan.
