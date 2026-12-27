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
8. **Changed outside the manager.** On fresh installs, update, downgrade, change and remove the app with its own tools or by hand. Portable: let the app write into its own folder, replace its main file, edit its menu entry and delete the folder. Guest: remove the container, then the image. After each change use the real buttons and the menu entry. The state and reason are right, and a next step from [the rule](04-operations.md#every-state-has-a-way-out) works. Nothing the manager does not own is touched.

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

## Common update journey

Use F11 in the applicable native environment. Run each adapter's supported signed-source and independently proved local replacement path separately. Record the installation key, registered/observed version, immutable pin, receipt generation/digest, provider locator, slot, files, data sentinel, menu entry, provider inventory and exact source/profile before each run.

1. Install A normally and launch it from the menu with the manager closed; prove the actual version/backend. Install or inventory a different-format namesake and an unmanaged or conflicting copy. Publish B only on the intended stream. **Check for updates** must show the exact target from A to B, using no changes to launcher, payload, native package DB, user data or original input during check.
2. Open **Review update**. Assert old/new IDs, source/profile, full dependency/runtime and permission effects, trust, available space and retained data. Cancel and prove A still runs. Try update while A is running and require `in_use` with no provider effect. Stop A and confirm a fresh plan twice from synchronized clients; exactly one effect. Test changed source, receipt/locator or signed candidate between the review and worker claim. Revalidation may stop/replan; no retarget or fallback.
3. Independently query the backend. B has the exact recorded artifact/commit/native package and reviewed dependencies, same installed key/directory/home and stable launcher, receipt generation +1, one owned row and one completed operation. Observe both menu and manager launch of B and version in the real GTK/Qt fixture. Compare namesake, unmanaged app, system/host inventory, source definitions, user data and original input to their baseline. Next check shows no newer release within the fresh same stream. Later removal affects only B and preserves data.
4. Use X03 at this adapter's prepare/commit/publish/cleanup boundaries; repeat restart. Only verified old state, verified new state or explicit repair is acceptable. No new provider call to retry an uncertain effect and no second app, duplicate launcher or disappearance of unowned data. Record status for every required cell, including disabled capability and unsupported paths as applicable.

## E27

**Availability · R28.** Use F11 and an unchanged S23 receipt. Install signed portable A `1.9.0`, place signed `1.10.0` in a complete newer generation, and include a higher unrelated or other-format namesake, beta, wrong architecture and changed signer. Check one row then the displayed rows: only the matching stream may report B; no package artifact download, code execution, timer, launch or provider mutation. Validate source refresh coalescing and exact key/revision binding. Verify same-origin equal digest reports current; compare an older-only generation, same version/new bytes, missing legacy binding and unknown version. Reject a forged candidate request, stale row, disabled source/retarget and browser preview. Disconnect/restart: show timestamped stale or unknown, never false current. Roll back the catalog sync in a lab and compare receipts and exported files byte-for-byte.

## E27.a

**Host packages and Flatpaks changed outside the manager · R35.** Install a user Flatpak and a host package through the manager; keep an unmanaged app, a system Flatpak and another branch as sentinels. Record the `v0.1.0` behavior first.

1. Update both with their own tools. Open and Remove must work. Check shows the change as made outside the manager, records one new receipt generation and keeps the installation key and install date. Repeat Check: no further change.
2. Move each app to an older version outside the manager: the same result, never worded as an update.
3. Change the version again between removal review and confirmation: the operation fails with `changed`, the app stays, and a new removal works.
4. Uninstall both outside the manager. Check reports them missing, and record-only cleanup removes the rows without calling a package manager. Reinstall before confirming: cleanup must refuse, and Check brings the app back.
5. Point the Flatpak ref at another origin, and try another branch and a system copy. None is accepted; the reason is visible and record-only cleanup leaves the app installed.
6. Make the provider unreadable: the row keeps its last state and is never called missing.
7. Start from a real `v0.1.0` data folder with a stuck `needs_repair` row and two rows for one host package. The stuck row recovers through Check, checking or installing the package leaves one active row, and the host database is unchanged.
8. Install a newer local file over a managed host package on APT and pacman: one active row at the new version, and the warning names both versions correctly. Install an Arch `any` package.
9. Stop the process between the receipt file and the SQL row: the next Check finishes once.
10. Stop an install before the host change and a removal before and after it. The operation's check ends each as installed or removed, and the package can be installed again.
11. Install a host package that has no app to open. It is listed with the reason and can be removed.

## E27.d

**AppImage, archive and guest apps · R35.** Run step 8 of the [common provider journey](#common-provider-journey) for AppImage, tar and the Ubuntu, Fedora and Arch guests.

1. Change one original file, add one and delete one. Check gives the reason. The removal review lists changed and added files and needs its checkbox. After removal the added file is in `user-data/<key>/kept-files` and the menu entry is gone.
2. Change another file between review and confirmation: the removal fails with `changed`.
3. Edit only the menu entry. Open, Check and Remove work, and the edited entry is kept.
4. Use a real tar app that writes into its own folder. It is refused, then opens after **Accept changes…**, and is refused again after another change. Change a file between review and confirmation: nothing is accepted. Remove it: the added file is kept and an edited original needs the checkbox. Stop the acceptance before and after its SQL write: the operation's check undoes or finishes it.
5. Delete a guest image, then make Podman unavailable. Only the first is reported as missing. Restore the image: Check returns the app to installed.
6. Remove a guest app whose recorded profile is not in this release.
7. Stop a portable and a guest removal at each stage. The operation's check ends each as installed or removed.
8. Damage a stored receipt. Check reports it, and removing the record keeps the app's files.

## E27.b

**Release `v0.1.1` · R24/R35.** On the exact candidate, upgrade the published `v0.1.0` package on each supported host with real installed apps, a stuck row and a duplicate pair. Verify the backup, 0 lost apps, recovery through Check, and clean install. Run one install → open → remove per officially supported format, E27, E27.a, E27.d and the launch/idle budgets. Confirm **Required reviewers** stopped the signing job until approval. Download the published files and verify every hash and signature. The notes state the update-check limits and every cell not re-run.

## E27.c

**Split by provider · R22.** Before the change, save the full test list with results, both clippy runs and the stripped binary size. After it, the same tests pass with the same names and counts, no test changed except import paths, and there is no new migration, route, message or error code. Compare binary size and launch time. Run the packaged lifecycle once. `git log --follow` or `git blame -C` still finds the history of a moved function.

## E28

Split into [E28.a](#e28a) and [E28.b](#e28b).

## E28.a

**Shared update operation · R28/R29.** With a test-only provider, plan, review, confirm and complete one update. Verify the same installation key, one new receipt generation, one operation and one effect after a double confirm. Reject a stale revision, wrong digest, expired plan and any real provider with `provider_not_wired`. While `updating`, launch, check, remove and a second update are refused with a reason. Stop before and after each recovery-table step, lose the provider result, and change the installed copy between review and commit; after two restarts only the old state, the new state or `needs_repair` is allowed, with no second provider call. Old receipts still load. The shipped UI shows no Update action.

## E28.b

**Portable manual update · R28/R29.** Run [common update journey](#common-update-journey) for signed AppImage and tar and for a provable local replacement. Verify `1.9.0 → 1.10.0`, executable inventory/hash, older valid receipt, stable menu key and digest-derived slot change. Try a signed `tar` payload that is actually Slackware, mismatched slot bytes, unverifiable dropped AppImage identity, an unsigned stand-in for signed B, changed local file, extra document in old payload, modified export and low disk. Then race an install of the next digest, the same update twice, removal, and fast-path launch. Force process stop around reservation, each publication rename/export, SQL pointer and retirement; prove both old/new slot protection and only authorized owned cleanup. No uninstall/reinstall or user data reset.

## E29

**Flatpak manual update · R28/R29.** With real signed F03/F11, advance the exact app ref to a forward commit with the same display version. Query user/system ref+commit, branch, origin, permissions, shared runtime and exported entry independently. Keep an unrelated user ref, system same-ref, beta branch, remote and shared runtime unchanged. Try an unsigned or stale head, replay/unknown ancestry, changed resolved commit, unexpected related update/removal or existing shared runtime change; require block/review with no unrelated effect. Use a competing native client and a stopped commit; record proved attribution or `needs_repair` without a second call. Check live running app, new permission review and stripped build/unbound bundle reasons. Repeat with a real Flathub app and with a ref that was first updated outside the manager and recorded by Check. Complete common update journey.

## E29.a

**Host packages · R28/R29/R35.** On disposable Debian-family, Fedora and Arch hosts, install a host package through the manager. It shows **Managed by your system**, and a check starts no network or authorized host command. Select a newer local file: the review lists the whole transaction, and after authorization the same installation key has the new version, one new receipt generation, one row and a working launcher. Try an equal, older, wrong-name and wrong-architecture file. Try a file whose transaction removes, downgrades or replaces another package, and an Arch file that needs newer repository packages: each is blocked before authorization. Refuse the password, hold the package manager's lock, lose the result, kill the manager during the transaction and update the package outside between review and apply. Compare the full host package list before and after; only reviewed packages differ. A Flatpak and a guest copy with the same name stay unchanged.

## E29.b

**Release `v0.2.0` · R24/R28/R29/R35.** Run the E27.b release checks for this candidate, upgrading from both `v0.1.0` and `v0.1.1`, including an unfinished operation. For each officially supported format run install → open → update or show the documented reason → remove. Keep Flatpak, portable, host and guest copies of one app installed together, update one, and prove the others are unchanged. The published support table matches what was observed.

## E30

**Debian guest update · R28/R29.** Complete common update journey with a signed APT candidate and selected local `.deb` on a non-DEB host. Native comparison must order `1:1.0-1 > 9.0-9`, `1.0~rc1-1 < 1.0-1`; independently use `dpkg-query`, package-owned executable, image ID/labels and dependencies. Add a permitted private dependency in the new image; reject removal/base change/unsatisfied dependency. Interrupt a real image commit and then publication, proving retained home and cleanup of only proved old/new resources. Same-name host and other-profile guests are unchanged. [S30](work/06-updates.md#s30) step 1 revises this case for persistent containers and the mounted host home before it is run.

## E30.a

**Ubuntu update · R28/R29.** Run E30 in Ubuntu `noble` (or its currently supported pinned successor) with a Debian same-name sentinel offering a numerically newer version. Match Ubuntu Release pin, keys, suite/profile revision and native Ubuntu package read-back; never mix source cache. A local newer `.deb` with two viable install targets stays on the existing Ubuntu copy. Try a stale Ubuntu suite/disabled source and an incompatible local version; refuse or re-review without switching to Debian. Verify Debian original image and data remain unchanged.

## E30.b

**Fedora update · R28/R29.** Use exact full EVR/NEVRA (including nonzero epoch and `noarch` case) and the pinned DNF5 transaction. Negative cases: changed repodata/transaction, wrong signature, obsoletes/erasure and same name in a different repo. Verify RPM installed identity and file owner in a fresh guest; prove held old image via X03 and no signing trust upgrade for transport-only metadata. Complete common update journey for signed-package offers and a valid local replacement.

## E30.c

**Arch binary update · R28/R29.** In the pinned coherent profile, compare epoch and `pkgrel` with `vercmp`, update from signed DB/package and proved local input, then query exact Arch package, origin and executable. Supply mixed snapshot/base, bad detached signature and a newer AUR recipe for the same output. Block conflicts and all unexpected system/base changes without falling back to recipe; keep AUR receipt/history separate. Complete common update journey.

## E30.d

**Deferred with S30.d; outside the Phase 2 scope.**

**Alpine update · R28/R29.** Advance native `-r9` to `-r10` or another independently ordered pair in the same musl branch. Verify signed index/control/data pins, native `apk` database, entry and GTK/Qt version. Use a valid local apk and Android ZIP, a changed key/index, incompatible dependencies and different branch; rejected variants leave old image and host alone. Complete common update journey on a glibc host.

## E30.e

**Deferred with S30.e; outside the Phase 2 scope.**

**Void update · R28/R29.** Advance `_9` to `_10` in the same glibc ABI. Independently verify repodata hash, native key/`.sig2`, `xbps-query` output and entry. Plan a checked local `_10` while `_11` exists remotely; require `_10` then and prove `_11` only through a separate eligible pinned plan. Try moved repodata, different valid signer, musl ABI and unexpected dependency change; stop before apply. Complete common update journey.

## E30.f

**Deferred with S30.f; outside the Phase 2 scope.**

**Slackware update · R28/R29.** Advance `1.2.0-x86_64-9_slack15.0` to `1.2.0-x86_64-10_slack15.0` in the same verified tree/series. Exercise `.tgz` and `.txz` and the separate portable alias, verify native log/entry and a hook present only inside the confirmed guest. Try changed tag/tree/signature, incomparable build number, missing prerequisite, collision and a portable lookalike. No host code or solver. Complete common update journey, compare both portable and foreign-guest sentinels.

## E31

**AUR manual update · R28/R29.** A higher recipe version on the same proven package base and selected split output reports a candidate with manual graph review. Check and cancel without a build. Change a patch/input, omit the required acknowledgement, choose a different output or provide a pacman package; all fail without substitution. Confirm exact reviewed graph only, observe new output bytes, pacman metadata and private image with unchanged home/slot. Kill builder/installer and verify old copy plus known private cleanup; test failed build independently. Run native launch and removal. Attempt to submit auto authorization for the recipe via request and require rejection.

## E32

**Advisory/lifecycle · R31.** Publish F12 sequence A with a guest CVE interval, exact Flatpak/portable known-bad build, EOL/deprecation dates and documented coverage. Test the exact fixed boundary, Debian vs Ubuntu or unrelated same name, proved source-to-binary mapping vs absent mapping, unsupported version and same display version/different commit. Display appropriate installed/candidate status and authoritative reference, retaining successful local launch/removal. Confirm required acknowledgement for eligible manual-only warnings; a known-bad candidate is blocked even by direct confirmation. Advance date and apply a higher sequence adding/withdrawing a warning after review; require invalidation on material change. Try bad signature/purpose, malformed/oversized data, duplicate selectors/IDs, rollback, 304/expiry, key rotation, offline/missing coverage; last-good view remains with stale indication and a prior active block is not silently cleared. Verify no user inventory leaves the machine. Repeat with real release-publisher data and clean-client evidence of a scoped authoritative advisory/lifecycle fact and a correction/withdrawal path.

## E33

**Automatic update scope and timing · R30.** Start with two same-name, different-format installations and a third eligible control, all with genuine newer candidates. Migrate existing policies and show zero automatic work by default. Enable `notify` on one: it checks once and only shows candidate. Enable `automatic` explicitly for a supported exact Flatpak key, keep guest/portable namesakes off, pass due time and verify only the Flatpak ref/version and receipt advance. Repeat for each advertised signed portable and any enabled guest auto stream. Keep independent native before/after dumps and Activity authorization/candidate pins. Use a deterministic clock for thresholds/coalescing and a real deployment run for the effect. Exercise policy turn-off between claim and commit; newer/moved source or advisory, stale coverage, local/AUR/manual-only/system, metered/offline/unknown network, rate limit, running, low space, due caps, restart/suspend and missed deadlines. No automatic review bypass, force, package-call retry, startup storm or idle background work with all policies off.

## E34

**CLI reads · R32.** Run the actual binary with no `DISPLAY`/desktop service, arbitrary CWD and isolated F13 data. `--help`/`--version` and invalid input do not create app state; reading an uninitialized or unsupported schema yields a stable handled error. Compare search and exact-source pins, installed keys/location, saved update results, recipes, Popular and activity/wait to the same persisted desktop state. Hold GUI writer lock and query; no second process opens a writer. Check deadline and input-needed state of `wait`. Validate JSON/exit (including parse errors), redaction and pagination with an independent parser; no stdout log, network request, socket listener or WebView. Launch an existing entry via its original `--launch <key>` in a native session.

## E34.a

**CLI journal and package lifecycle · R33.** `init` in a clean isolated root, then upgrade a real old DB with verified backup. Inspect mixed valid/invalid paths without any effect to the originals, then plan from local file, offer and recipe surfaces. Across separate invocations get a choice/review, assert its provider and exact stamp, choose if needed and confirm. Duplicate same request/stamp causes one provider effect; changed intent for same key, edited plan, wrong acknowledgement, expired/staged-different input fail. For one real portable and one nonportable copy, independently inspect receipts and native state, launch, check and review/remove while preserving data. Test SIGINT on a safe stage, competing CLI/GUI writers, interrupted effect with later CLI/GUI reconciliation and invalid commands that cannot fall into GUI/preview routes. Keep logs/JSON, process/lock records and before/after inventory. Run the E35 cases with a CLI writer holding the lock.

## E34.b

**CLI operations and automation parity · R32/R33.** Run the installed `aio-pac` PATH entry. Import typed source JSON, confirm/edit/enable/disable/retire it, refresh catalogs, refresh/add an exact Popular preset and check local-edit precedence. Validate malformed JSON, duplicate/unknown fields and stale edits. Refresh and read verified advisories, show a blocked candidate, then manually check/plan/confirm an eligible exact update from separate invocations. Check resulting Activity/receipt in reopened GUI. Set policy by exact copy/revision; when due run `maintenance run` with GUI closed twice, proving one intended effect, then `busy` when GUI owns the lock. Test offline read/no-effect, transient exits and recovery outcome. Record command→GUI parity coverage for every shipping action and explicit native requirements for session/authorization.

## E35

**File-manager Open With · R34.** Install the real candidate on M1–M4. In Nautilus/Dolphin select the installed handler for each supported type in the [registration table](19-open-with.md#registration-on-linux) (including generic archives via the chooser). Run cold then warm. Assert one window/writer, exactly one accepted preview per input, correct byte-based classification, preserved review/edits in warm cases and no network, app launch, source or package mutation. Record actual MIME/portal/session, menu entry `Exec`, preview and startup cost. Try valid+invalid/missing/duplicate batch, spaces/Unicode/percent, relative/URI/symlink/device, expired grant, over-limit/low disk, unavailable provider, second cold launch, CLI-owned lock, wrong-peer relay, lost acknowledgement and focus denial. The CLI-owned lock case runs at S34.a, when a CLI writer first exists. An independently accepted batch holds the real descriptor across portal path expiry. Verify safe errors, original hashes and no accidental extra process/preview. Upgrade/remove handler, compare unrelated MIME/defaults and exercise old private launch entry. If Snap is already shipped, test same-batch `.snap` + `.assert` both orders and an orphan assertion without mutation.

## E36

**Phase 2 candidate · R28–R35 and previous release scope.** Run E22 packaging/upgrade and affected E23 journeys on the frozen signed Phase 2 artifact in a clean user and in N−1 historical state, with all affected E27–E35 variants except the deferred E30.d–E30.f, and X01–X08. Include same-name Flatpak/portable/guest update isolation, all advertised manual and automatic streams, no opt-in migration, real advisory publisher/coverage, a headless script that plans/inspects/confirms and reopens GUI, real Open With registrations and prior-provider/feature-off regression. Demonstrate DB and locator restore/roll-forward after an update and report unmatched external state without overwriting it. Check actual desktop/provider cells and same-session S23 resource deltas. If Snap shipped, repeat its affected release checks, provider-managed status and no-daemon regression. Release only with recorded hash, build/version provenance, owners, exact supported compatibility table and go/no-go.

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
| S27.a receipt refresh after an outside update | Old or new receipt, never a mix the app cannot explain. The next Check finishes it once, without calling the package manager. |
| S28.a–S33 update reservation, private candidate/native effect, each publication step and cleanup | Follow [update recovery](16-updates.md#interruption-and-recovery). At most one committed receipt generation, exact stable key/home, proved old or new or held-for-repair state. No silent automatic or CLI replay. |
| S34.a/S35 review handoff, owned file handles and activation receipt | Recover complete staged bytes with untouched review or ask to reselect. A held/lost descriptor or relay acknowledgement cannot start provider apply or create a second writer. |
| Out of space, busy database, second UI or worker panic | No corrupt success, lost acknowledgement of uncertain work or unrelated mutation. Recover on next launch. |

## X04

**Network resilience.** Distinguish no network, timeout, failed TLS, temporary server error, rate limit with retry time, unsupported redirect, partial content, slow transfer, invalid digest, valid 304 and a captive HTML page. Assert retry counts, hard time and byte caps, unchanged last-good data, clean temporary state, stable manual choice and explicit reason. Disconnect before startup, during sync, between review/commit and during a provider effect. Local app browsing/removal stays usable.

## X05

**Lightweight budget.** Follow the [measurement protocol](12-testing.md#budgets). Measure empty and loaded idle, cold/warm launch, rapid search, import and 50 repeated lifecycle operations. Compare manager and provider trees separately. Count database size, active/obsolete generations, residual images, cache bytes, network requests, handles and threads before/after. Report samples, median, p95, delta and threshold. A leak or budget breach is a failing case, not a note for the next feature.

## X06

**Schema and restore.** Start fresh and from a copy of the last shipped schema with an app from each available backend, custom sources, retired copy, unresolved operation and preserved documents. Compare counts and receipt digests after migration. Inject a failed migration in a test build, interrupted backup and unavailable disk. Prove no partially migrated transaction is accepted. Restore a verified snapshot to a separate path, run integrity and ownership reconciliation, then open the supported version. Refuse unsafe downgrade of an incompatible newer DB.

## X07

**Accessibility.** Without a pointer, open picker, review/cancel, install, launch, remove, change sources, search and recover an error as those features land. Check visible focus, safe destructive focus, Escape, keyboard return, Orca announcements, contrast, font scaling, high-contrast and reduced-motion preferences, IME and RTL text, minimum window and 200% zoom. Compare empty/error/loading/long-label screenshots. Ensure every drag action has an equivalent control. For S27–S36 the [reduced Phase 2 gate](12-testing.md#gate-applicability) applies.

## X08

**Handoff audit.** Begin from `AGENTS.md` and `AGENT_CONTEXT.md`. Locate exactly one active or next card, its predecessor evidence, decisions, affected requirements and a reproducible next action. Check every linked local section exists, status agrees with evidence and no test claim lacks a real result. If blocked, the next session must be able to reproduce or obtain the missing evidence without rereading the entire plan.
