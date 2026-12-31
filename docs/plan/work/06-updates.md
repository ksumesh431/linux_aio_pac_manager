# Work cards · Phase 2 updates and advisories

[Order](../README.md#phase-2) · [Gate](../12-testing.md#card-gate) · [Fixtures](../12-testing.md#fixtures) · [Evidence](../evidence.md#record-template)

Start S27 only at the recorded [Phase 2 entry gate](../README.md#phase-2). Follow the [Phase 2 table order](../README.md#phase-2), not the card numbers; each card requires the evidence of the row before it. On every card start from the verified source tree, inspect the actual adapter and installed framework docs, and run the matching E case with the applicable X suites. Paths below are change locations, not instructions to add replacement layers. App versions, receipts and hosts in examples are fixture data.

## S27

**Read-only update availability · R28 · after S23 and the Phase 2 entry decision.** End result: a verified newer candidate appears only on the matching installed row; a check does not change an installed app.

**Read:** [identity](../16-updates.md#identity-and-version-order), [check and display](../16-updates.md#check-and-display), [request shapes](../16-updates.md#request-and-review-shapes), [E27](../13-scenarios.md#e27).

1. Create F11's two signed portable generations and a same-name installed sentinel on a different format. Record S23 DB schema, old receipt bytes, source/offer identity and current Installed projection. Add `tests/updates.rs` coverage for distinct copies, unsafe legacy source inference, old/equal/ambiguous versions, disabled or replaced source, empty and stale/offline results.
2. Add a forward `installation_updates` migration, optional `update_binding_json` for new installs, and focused `services/updates.rs` lookup. Resolve bound portable index ID + provider/arch/channel; compare only supported version forms. Group requested rows by source, reuse complete catalog sync and observe the exact installed edition; compare/swap results only while row/receipt and source stay matched. Preserve last-good hints on failure. Set explicit missing/manual-only reasons for yet-unwired providers.
3. Wire `update_check`, guarded `update_checks::store` and Installed filter/badges/Check controls. Test duplicate request, malformed targets, attached vs preview transport, captured outcome per key and bounded DB/query count. A check does not bind or write a receipt; `canPlan=false` until the provider's apply card. No scheduled work or downloads of update payloads.
4. Run E27 with real signed HTTPS fixture + native Installed UI and a prior schema fixture. Compare app files/receipts/provider/source baselines and X05 offline startup and loaded list growth. Record exact eligible and unknown support independently.
5. **Test tools first** ([guide](../guides/S27.md)). Add `tests/e2e/setup-lab.sh`. It keeps everything under `${AIO_LAB_ROOT:-$HOME/.cache/aio-lab}`, installs nothing system-wide, is safe to run again, and has a `--check` mode that lists what is missing. For this card it provides WebKitWebDriver, QEMU with its firmware and a check for `tauri-driver`. Update `tests/e2e/vm/README.md` and `DEV_ENV.md` to use it. Later cards move the `/tmp` defaults of the scripts and fixtures they use; `grep -rl '/tmp/aio-' tests` lists what is left.
6. Run E27 on M1, M3 and M4, do the keyboard and focus check, and record the hosted CI result.

**Gate:** E27, X01, X02, X04–X08; X03 for metadata refresh/generation publication. For X07 this card needs keyboard-only use and visible focus on the new controls; record Orca and any other item not run as **not tested** ([D44](../02-architecture.md#decision-record)). Stop on an `appKey` join, a false current result, a mutated installation or an update action lacking an adapter.

## S27.a

**Host packages and Flatpaks changed outside the manager · R35 · after S27.** End result: a host package or user Flatpak that something else updated or removed can still be opened, checked and removed.

**Guide:** [S27.a](../guides/S27.a.md), with tested code. **Read:** [outside-update contract](../16-updates.md#updates-made-outside-the-manager), [way-out rule](../04-operations.md#every-state-has-a-way-out), [D41 and D45](../02-architecture.md#decision-record), [E27.a](../13-scenarios.md#e27a).

1. The defects were reproduced on 2026-12-27 with fake host tools and a real signed Flatpak repository ([S27-04](../evidence.md#s27-04--defects-reproduced-and-implementation-guides)). Follow the guide: read host packages in one place, compare identity apart from version, then use the five results for Open, Check and Remove.
2. Remove only the record when the app is gone or is a different app. Never call a package manager for that.
3. Keep one active record per host package without a migration: publishing or checking a package closes its other records.
4. An interrupted install or removal must resolve through the operation's own check.
5. Run E27.a with real Flatpak and real host packages on Debian-family, Fedora and Arch machines.

**Gate:** E27.a, X01–X04, X06–X08, and the X05 delta. Stop if an app the manager did not install becomes managed, if a changed origin is accepted, if Open writes a receipt, or if removing a record touches the installed app.

## S27.d

**AppImage, archive and guest apps · R35 · after S27.a, before S27.b.** End result: no installed app in any format can get stuck.

**Guide:** [S27.d](../guides/S27.d.md), with tested code. **Read:** [way-out rule](../04-operations.md#every-state-has-a-way-out), [D45](../02-architecture.md#decision-record), [E27.d](../13-scenarios.md#e27d).

1. Portable removal lists changed and added files, asks before deleting changed ones and keeps added ones. An edited menu entry never blocks anything.
2. A guest whose image is gone gets record-only cleanup. A Podman failure changes no state. Removal does not depend on the current guest profile.
3. An interrupted removal and a damaged record both have a working next step.
4. A portable app that changed its own files can open again after the user [accepts those changes](../04-operations.md#accepting-changed-portable-files).
5. Run E27.d with real portable apps and real Ubuntu, Fedora and Arch guests.

**Gate:** E27.d, X01–X04, X06–X08, and the X05 delta. Stop if removal deletes a file it did not list.

## S27.b

**Maintenance release `v0.1.1` · R24/R35 · after S27.d.** End result: people on `v0.1.0` can upgrade and their stuck apps work again.

**Guide:** [S27.b](../guides/S27.b.md). **Read:** [release procedure](../../RELEASING.md), [interim release gate](../14-delivery.md#release-decision-and-support), [E27.b](../13-scenarios.md#e27b).

1. **Required reviewers** on the `release` environment is postponed by the owner ([D50](../02-architecture.md#decision-record)); hosted CI on `main` must be green before tagging. Set the version. Correct `packaging/README.release.md.in`: it still says this is the first installable release with nothing to upgrade from. State that update checks cover only portable apps from a signed index.
2. Upgrade from the published `v0.1.0` package on each supported host with real apps in every officially supported format, one stuck row and one duplicate host package pair. Verify the backup, the migration, unchanged apps and working recovery.
3. Re-run E27, E27.a, E27.d, the packaged lifecycle and the launch and idle budgets on the exact candidate. List what was not re-run.
4. Record the owner's go/no-go, tag, and verify the published files and signatures. Never replace a `v0.1.0` file.

**Gate:** E27.b, X05, X06, X08 and the interim release gate. Do not tag while a severity 1 or 2 defect is open.

## S27.c

**Split `installations.rs` by provider · R22 · after S27.b.** End result: each provider's install, check and remove code is in its own file, and nothing else changes.

**Guide:** [S27.c](../guides/S27.c.md), with a tested script. **Read:** [D46](../02-architecture.md#decision-record), [E27.c](../13-scenarios.md#e27c).

1. Turn `services/installations.rs` into `services/installations/`. Keep in `mod.rs` the shared plan types, key and receipt helpers, the `OperationProvider` dispatch, and the public entry points `plan_remove`, `plan_check` and `verify_installed_copy`. Move provider code to `portable.rs`, `flatpak.rs`, `native.rs`, `deb.rs`, `rpm.rs`, `pacman.rs`, `recipe.rs`, `apk.rs`, `xbps.rs` and `slackware.rs`, and the export, check and removal code the guests share to `guest.rs`.
2. Move, do not rewrite. Change no name, signature, message, error code, SQL or schema. Re-export what handlers, operations, launch and tests use, so their `installations::` paths still work. The guide's script does all moves in one commit.
3. Compare test names and counts, both clippy runs, binary size and launch time with the state before. Note duplicated code worth sharing, but do not merge it here.

**Gate:** E27.c, X03 through the existing recovery tests, X05 delta, X08. X01 and X07 do not apply because no screen or behavior changes. Stop if a test must change for any reason other than an import path.

## S28

**Split on 2026-12-27 ([D42](../02-architecture.md#decision-record)).** Do [S28.a](#s28a), then [S29](#s29), then [S28.b](#s28b). S28 has no separate work or gate.

## S28.a

**Done** ([S28-02](../evidence.md#s28-02--s28a-done)). Guide: [S28.a.md](../guides/S28.a.md).

**Shared update operation · R28/R29 · after S27.c.** End result: one journaled `update` operation can plan, review, apply, observe and recover. No provider is enabled yet, so users see no Update action.

**Read:** [update request/review](../16-updates.md#request-and-review-shapes), [transaction and recovery](../16-updates.md#update-transaction), [state machine](../04-operations.md#state-machine), [E28.a](../13-scenarios.md#e28a).

1. Add the `update` intent/plan/operation and the `updating` guards for launch, check, remove and a second update. Add `update_plans::store` for a `candidate_digest`, returning `provider_not_wired` until an adapter is enabled. Use the existing choice/review/confirm/cancel routes and acknowledgement checks. Preserve old receipt readers and compare keys/digests under the app lock. A normal install/picker/drop never authorizes an update.
2. Implement U1, U3, U5 and the SQL/receipt switch once, with a small closed provider match for prepare, effect, observe and retire. Leave renames, portable slots and file replacement to S28.b.
3. Use a test-only provider to stop before and after each step in the recovery table, lose a result, change the installed copy between review and commit, confirm twice, cancel and expire. Restart twice each time.
4. Build the shared review: exact copy, old → new version, source, permission and dependency changes, disk need, and data kept. Test it with fixture props.

**Gate:** E28.a, X02, X03, X06, X08, and the X05 delta. X01/X07 run at S29, where the control first appears. A test-provider result never counts as support for a real format.

## S29

**Exact user Flatpak update · R28/R29 · after S28.a.** End result: one user ref reaches the reviewed commit without modifying a system copy, another branch or shared runtimes.

**Built, hosted CI open** ([S29-02](../evidence.md#s29-02--s29-built-hosted-ci-open)). **Guide:** [S29](../guides/S29.md), with tested code; it settles the questions in step 1 ([D54](../02-architecture.md#decision-record)). **Read:** [Flatpak update contract](../16-updates.md#flatpak), [S10 provider](../07-intake.md#flatpak), [update recovery](../16-updates.md#interruption-and-recovery), [E29](../13-scenarios.md#e29).

1. Use F03/F11 signed forward commits with unchanged display version, unrelated refs and a shared runtime. In a real lab prove the installed libflatpak API's exact commit, update ordering/lineage, ready guard, running inspection and concurrent-client behavior. Record actual supported symbols/versions and structured operations; no broad Flatpak CLI fallback if exact effects aren't provable.
2. Extend `packages/flatpak.rs` and update lookup to discover only the bound user origin/ref and verified forward commit. Keep metadata-only check distinct from resolve/apply. Add the typed update plan, permission/runtime effects, pre-commit comparison of the entire native set, post-commit read-back and U3 reconciliation. Use the native export and common stable private entry; do not change other apps or auto-add remotes. This is the first enabled provider: turn on `canPlan` and **Review update** for eligible Flatpak rows only. A commit deployed by another client before the check follows [S27.a](#s27a); one deployed between review and commit still stops this update.
3. Test moved/orphaned head, wrong lineage, system lookalike, changed origin/permissions, required existing-runtime update, extra operations, missing binding feature, app running and an external change between observation and commit. A blocked native transaction leaves the old copy. An ambiguous effect goes to repair with no replay. Prove receipt completion after a committed mutation and stop before the SQL switch.
4. Run the actual signed same-ref native update/launch/remove journey and compare user and system inventories, remotes, runtime, branch, host files and user data. Retest feature-disabled UI and old receipts. Record package/GTK deltas and provider limits.

**Gate:** E29, X01–X08, feature-on and stripped-build CI. A different ref, an unproved commit or an unrelated existing runtime/ref changed by the transaction fails the card.

## S28.b

**Manual portable update and file publication · R28/R29 · after S29.** End result: exact AppImage and tar updates retain their own installation key, launcher and data and recover to a verified revision after interruption.

**Built, hosted CI open** ([S28-04](../evidence.md#s28-04--s28b-built-hosted-ci-open)). **Guide:** [S28.b](../guides/S28.b.md), with tested code ([D55](../02-architecture.md#decision-record)). **Read:** [update request/review](../16-updates.md#request-and-review-shapes), [manual file replacements](../16-updates.md#manual-file-replacements), [transaction and recovery](../16-updates.md#update-transaction), [portable contract](../16-updates.md#portable), [E28.b](../13-scenarios.md#e28b).

1. Extend F11 for signed AppImage/tar successors, local known-ID replacements, invalid bytes and duplicate target digest. Add portable slot reservations in a forward migration. Existing install paths must honor them.
2. Extract reusable **private** entry population from the existing installer where necessary. Plan for the exact candidate or validated native intake item, using the same classifier and verified immutable pins. Add **Review update** and **Select a newer file…** for portable rows; the file route opens the native file window itself.
3. Execute the full U1–U5 with a staged candidate and checked rename/export, SQL switch and owned cleanup. Leave the old app launchable after verified no-effect failures. Test cancellation, running app, same-digest collision, concurrent install/update/remove, old user files in payload, forged or stale candidate, source removal and insufficient space. Kill/restart before and after each step in the recovery table.
4. Native E28.b: update both signed formats and a provable local replacement, independently verify new inventory/receipt and menu launch without manager, then remove only that copy. Prove that a different-format namesake, original inputs, unchanged private home/documents, user-modified export and unrelated file survive their applicable cases.

**Known limit:** the AppImage inspector reads no ID or version from Type 2 images, so an ordinary downloaded AppImage shows **No verified update path**. Never infer them from the filename. Reading that metadata needs its own reviewed SquashFS reader.

**Gate:** E28.b and X01–X08. No uninstall/reinstall, no new installed row, no old-slot release before verification, and no automatic updater.

## S29.a

**Host packages · R28/R29/R35 · after S28.b.** End result: a host package is shown as managed by the system, and a newer local file updates the same entry.

**Read:** [host package contract](../16-updates.md#host-packages), [outside updates](../16-updates.md#updates-made-outside-the-manager), [D40–D42](../02-architecture.md#decision-record), [E29.a](../13-scenarios.md#e29a).

1. Report `backend_managed` for host packages, with the observed version and plain wording that the system updates this app. Prove that a check starts no host command that needs authorization or the network.
2. Add **Select a newer file** for host rows, native version comparison for APT, DNF5 and pacman, and a pointer from the ordinary preview of an already managed package. This replaces the interim newer-file handling from S27.a, so the installation key now stays the same.
3. Plan the whole host transaction in `packages/host.rs`. The DNF5 planner rejects every action except install today; allow only the exact upgrade of the selected package plus reviewed additions. Test a dependency upgrade, a removal, a downgrade, a replacement, and an Arch file that needs newer repository packages.
4. Apply through S28.a and the existing authorization step. Test a refused password, a held package-manager lock, a lost result, a kill during the transaction, and an outside update between review and apply.
5. Run E29.a on real Debian-family, Fedora and Arch hosts in disposable machines.

**Gate:** E29.a, X01–X08. No system-wide upgrade, repository change, stored authorization or automatic update of a host package.

## S29.b

**Release `v0.2.0` · R24/R28/R29/R35 · after S29.a.** End result: a signed release in which Flatpak, portable and host package updates work.

**Read:** [release procedure](../../RELEASING.md), [interim release gate](../14-delivery.md#release-decision-and-support), [E29.b](../13-scenarios.md#e29b).

1. Freeze the candidate and write the per-format support table: which copies can update, which are managed by the system, which cannot and why. Include guests as not available yet.
2. Upgrade from `v0.1.0` and from `v0.1.1` with real apps and an unfinished operation. Re-run E27–E29.a on the exact candidate, plus one install → open → update → remove run per officially supported format.
3. Compare startup, idle, asset and binary size with `v0.1.1`. List what was not re-run. Record the owner's go/no-go, tag and verify the published files.

**Gate:** E29.b, X01–X08 for the changed parts and the interim release gate. Next is [S35](07-terminal-intake.md#s35).

### Common guest update checklist

Apply these steps on **each** S30–S30.f card. S30 step 1 revises this checklist for D40 before any card uses it: the private-home and running-container wording below predates persistent guest containers. Read the matching adapter section and scenario only; [Guest update](../16-updates.md#guest) owns shared behavior. S30 implements the common replacement path; later cards extend one family at a time.

1. Extend that provider's F04/F11 fixtures with two comparable app versions and a changed private dependency, same proven profile/base and trust chain. Include old installed source and local receipts. Capture exact native comparator output and a wrong-profile/arch, stale snapshot and inconsistent dependency transaction.
2. Enable the adapter's bound-source candidate check and explicit file replacement when native identity/order can be proved. Resolve the exact recorded profile and package; reuse staged install, native compare/resolver and read-back logic, and reject alternate family/source/base. Expose dependency changes and required space in the same review; no generic host solver or string comparison.
3. Create a fresh labeled image privately from the pinned base. Verify exact post-state in a fresh inspection container; keep old immutable image, stable key and private home until the common publication and cleanup boundaries. Rerun launch with the unchanged menu entry and remove exactly the new image. Prove stop-before/after image commit, receipt switch and old-image cleanup with real Podman; two restarts, no re-apply or unrelated pruning. Preserve another app, shared base, original files, host database and private home sentinel.
4. Run the signed-source and proved-local paths separately with exact version/architecture and native oracles, on a different-family host. Run the applicable desktop/GTK/Qt cells, cancellation/running, failure/recovery, same-name cross-provider and R29 negative cases. Record actual profile pins, per-image disk delta and staged retention. Do not reuse a passed install-only result as an update check.

## S30

**Guest replacement path and Debian update · R28/R29 · after S34.a.** End result: a reproducible Debian-only update uses a new pinned private image and the existing copy's data.

**Read:** [common guest update checklist](#common-guest-update-checklist), [APT adapter](../08-subsystems.md#debian-and-ubuntu), [S12](03-distros.md#s12), [E30](../13-scenarios.md#e30).

1. **Revise the design before code.** Update [Guest](../16-updates.md#guest), the checklist above and E30, and record a decision. Settle these points from the current `packages/guest.rs`:
   - The app container keeps running after the app closes, so a running container does not mean the app is in use. Define in-use from the app's own processes.
   - The container is tied to one image and launch refuses any other. Retire the old container together with the old image, and create the new one after publication.
   - Files changed inside the container but outside the mounted home are lost when it is replaced. Decide whether to detect, warn about or keep them.
   - Launch mounts the host `$HOME`, so the private-home checks must become checks that the user's real files are unchanged.
   - Apps installed from a local file through the official repositories have no saved source row. Decide whether they can have an update source or stay manual.
2. Implement shared guest prepare/publish/reconcile and integrate `packages/apt.rs` for Debian only; extend the existing `apt_lab`/DEB tests. Match epoch and full dpkg version, release/architecture, authenticated Release → Packages → `.deb` pin and exact private dependency set. Keep Ubuntu rows read-only here.
3. Exercise old real Debian guest launch, update cancel/in-use, updated GTK/Qt launch and `dpkg-query` + file-owner read-back, with the old image retained through pointer commit. Force unexpected solver change and verify it is blocked. Finish common guest checklist.

**Gate:** E30, X01–X08. A base package or other app named in the transaction, a host package effect or deleting the old image before publication blocks S30.

## S30.a

**Ubuntu APT update · R28/R29 · after S30.** End result: an exact Ubuntu update never picks a Debian offer or retargets to a different suite.

**Read:** [common guest update checklist](#common-guest-update-checklist), [S13 target/source contract](03-distros.md#s13), [E30.a](../13-scenarios.md#e30a).

1. Extend `tests/deb_ubuntu.rs` and the real fixture with installed Debian and Ubuntu copies of the same name. Integrate the Ubuntu profile into S30's APT update path. Validate the existing revision-bound target and Ubuntu Release/key/cache separately. A local newer `.deb` uses the already installed Ubuntu target; if not viable fail without trying Debian.
2. Finish the checklist with native Ubuntu read-back, a higher-version Debian namesake and source/trust/target drift between review and confirmation. Verify Debian copy, suite and cache are untouched.

**Gate:** E30.a, X01–X05, X07/X08; X06 if schema changes. No shared suite/key fallback or reopened install target chooser that can replace a different guest.

## S30.b

**Fedora RPM update · R28/R29 · after S30.a.** End result: the exact newer NEVRA replaces the selected Fedora image through a pinned DNF5 transaction.

**Read:** [common guest update checklist](#common-guest-update-checklist), [Fedora adapter](../08-subsystems.md#fedora), [S14](03-distros.md#s14), [E30.b](../13-scenarios.md#e30b).

1. Extend `packages/dnf.rs` and `tests/dnf.rs`; verify native RPM EVR with epoch/absent, release and `noarch`. Pin and revalidate DNF5 stored transactions, including exact staged bytes and signatures. Carry actual transport-only metadata status into review and do not enable automatic eligibility for it.
2. Run the checklist and independent RPM DB/read-back. Tamper the stored transaction, select another signer, insert an obsolete/removal, and try a tempting version from a different repo; each stops or returns to fresh review before mutation.

**Gate:** E30.b, X01–X05, X07/X08; X06 if schema changes. No repo/NEVRA substitution and no package-signed metadata treated as signed repodata.

## S30.c

**Arch binary update · R28/R29 · after S30.b.** End result: a signed pacman version advances inside a coherent Arch profile, independently of AUR.

**Read:** [common guest update checklist](#common-guest-update-checklist), [Arch adapter](../08-subsystems.md#arch), [S15](03-distros.md#s15), [E30.c](../13-scenarios.md#e30c).

1. Extend `packages/pacman.rs` and `tests/pacman.rs` with `vercmp` cases, full epoch/pkgver/pkgrel, a detached signature and a database generation consistent with the pinned base. Keep native output assertions in the lab. Use the exact pin and existing signed database/review rules.
2. Finish the checklist. Block a moved database/base that would require a partial/full system upgrade and package conflict/replacement. Supply a same-name AUR recipe and demonstrate no recipe execution, same-slot hijack or fallback.

**Gate:** E30.c, X01–X05, X07/X08; X06 if schema changes. No refreshed unreviewed base, binary/recipe substitution or `pacman -Syu` as an application update.

## S30.d

**Deferred on 2026-12-27 ([D42](../02-architecture.md#decision-record)):** outside the Phase 2 scope; do not start before S36.

**Alpine apk update · R28/R29 · after S30.c.** End result: exact native package revision change under the same Alpine branch and musl profile.

**Read:** [common guest update checklist](#common-guest-update-checklist), [Alpine adapter](../08-subsystems.md#alpine), [S17](03-distros.md#s17), [E30.d](../13-scenarios.md#e30d).

1. Extend `packages/apk.rs` and `tests/apk.rs` with native revision order and same-branch noarch/ABI handling. Connect S17's authenticated index, compressed control/data integrity and exact transaction to the replacement path.
2. Finish the checklist and `apk` read-back on glibc host. Try another branch, wrong key, checksum change and Android ZIP with `.apk`; preserve the original app/host and reject generic file fallback.

**Gate:** E30.d, X01–X05, X07/X08; X06 if schema changes. No foreign libc/local tool execution, cross-branch update or unsigned retry.

## S30.e

**Deferred on 2026-12-27 ([D42](../02-architecture.md#decision-record)):** outside the Phase 2 scope; do not start before S36.

**Void XBPS update · R28/R29 · after S30.d.** End result: the selected XBPS `_revision` advances in the same Void ABI with authenticated repodata and package signature.

**Read:** [common guest update checklist](#common-guest-update-checklist), [Void adapter](../08-subsystems.md#void-xbps), [S17.a](03-distros.md#s17a), [E30.e](../13-scenarios.md#e30e).

1. Extend `packages/xbps.rs` and `tests/xbps.rs` with native `_9`→`_10` order, architecture repodata pin, expected native key identity, `.sig2` validation and local one-package repository behavior. Recheck exact snapshot/transaction before apply; reject a different ABI.
2. Finish the checklist and `xbps-query` read-back. Exercise changed repodata/signature during review, a newer remote offer alongside a selected newer **local** package and unintended dependency changes. The chosen local bytes remain pinned.

**Gate:** E30.e, X01–X05, X07/X08; X06 if schema changes. No implicit key import, version substitution or host XBPS invocation.

## S30.f

**Deferred on 2026-12-27 ([D42](../02-architecture.md#decision-record)):** outside the Phase 2 scope; do not start before S36.

**Slackware pkgtools update · R28/R29 · after S30.e.** End result: a verified newer tuple in the same release/series replaces a single app image without introducing a solver.

**Read:** [common guest update checklist](#common-guest-update-checklist), [Slackware adapter](../08-subsystems.md#slackware), [S17.b](03-distros.md#s17b), [E30.f](../13-scenarios.md#e30f).

1. Extend `packages/slackware.rs` and `tests/slackware.rs`; bind signed release tree, detached package signature, full tuple and build order in the supported subset. Rebuild a private image with the single reviewed package atop the same base; check prerequisites, ELF interpreter, file collisions and native pkgtools log. Run no hook before confirmation.
2. Finish the checklist for `.tgz`/`.txz` through the same view, including changed tag, missing prerequisite, altered release and verified guest-only hook marker. A portable namesake and unrelated guest stay put. Unknown version/build ordering remains explicitly unavailable for replacement.

**Gate:** E30.f, X01–X05, X07/X08; X06 if schema changes. No portable fallback, cross-release migration or host hook.

## S31

**Reviewed AUR update · R28/R29 · after S30.c.** End result: a reviewed newer recipe rebuilds one selected output and preserves the previous copy on failed builds.

**Read:** [AUR update](../16-updates.md#aur), [S16](03-distros.md#s16), [recipe input rules](../08-subsystems.md#aur), [E31](../13-scenarios.md#e31).

1. Extend F05/F11 with ordered recipe versions, split outputs, a changed auxiliary file and a pinned selected output. Extend `packages/aur.rs` and `tests/aur.rs`. Check reports recipe review needed, with no build. Plan pins same source/local provenance, package base, version and selected output.
2. Require a fresh graph review and `reviewed_recipe` acknowledgement, run existing isolated builder only after confirmation, and re-inspect output before Arch guest replacement. A changed pin, failed build, missing selected output, different pacman artifact or unreviewed dependency cannot publish. Do not rerun interrupted builds implicitly.
3. Run native recipe update through launch/removal and record old/new graph, output and image digests, meter time/resources and compare original package files, shared base, host and home. Repeat abort/interruption. AUR has no automatic apply flag.

**Gate:** E31, X01–X05, X07/X08; X06 if schema changes. A builder running during a check or a different split output changing the app blocks S31.

## S32

**Authoritative advisory and lifecycle metadata · R31 · after S31.** End result: each applicable installed build and update candidate gets attributable findings and precise unknown/stale coverage.

**Read:** [feed and provenance](../17-advisories.md#feed-and-provenance), [matching](../17-advisories.md#exact-matching), [decision policy](../17-advisories.md#decision-policy), [Q13](../01-requirements.md#decision-checkpoints), [E32](../13-scenarios.md#e32).

1. Identify the authoritative release sources and publisher per Q13. Create F12 and an independent signed-fixture verifier using the exact namespace. Add bounded migration and `services/advisories.rs`, typed `advisory_sync` and guarded refresh. Reuse signature and last-good cache infrastructure after verifying separate roots, high-water marks and safe 304 behavior. A fixture can exercise the implementation while production inputs are pending.
2. Add exact matching to native/version/stream evidence, including source-package mapping and architecture/branch. Show installed vs candidate finding, authority, freshness, dates and fix version only where justified. Enforce known-bad block and advisory acknowledgement at both review and apply, including direct confirmation after a changed feed. Do not send the installation inventory upstream.
3. Run E32 with contract/failure tests plus a clean release-client verified fetch of real advisory/lifecycle data and native display. Exercise a higher-sequence withdrawal or correction, invalid/replayed refresh, unconfigured coverage and offline last-good state. Record public provenance, scopes, caps, expiry and uncovered backends.

**Gate:** E32 and X01–X08. No authoritative claims from a namesake or guessed CVE mapping, fixture-only release acceptance, or treating absent coverage as safe. Missing Q13 input blocks S32 at this point in the plan.

## S33

**Opt-in automatic updates · R30 · after S32.** End result: a saved policy applies one proven eligible per-copy plan; every other copy keeps its own version and policy.

**Before starting:** the owner decides [Q16](../01-requirements.md#decision-checkpoints), whether exact Flatpak refs may update without an advisory feed.

**Read:** [automatic update policy](../16-updates.md#automatic-updates), [advisory policy](../17-advisories.md#decision-policy), [transaction](../16-updates.md#update-transaction), [E33](../13-scenarios.md#e33).

1. Add per-installation policy with manual default on migration, exact revised server input and accessible setting on Installed. Check from forwarded old receipts, fresh install and reinstall; no implicit opt-in. Decide supported auto streams in the release record from verified trust, provider guarantees and real complete advisory coverage. Keep off-list/manual reason clear.
2. Add one tested due-pass service to the ready desktop loop using the existing executor. No scheduled work before recovery or opt-in. Implement persisted due/backoff, bounded coalescing and policy rechecks at claim and commit. Private system-derived approval binds the exact plan; clients cannot request the transition. Leave CLI `maintenance run` to S34.b.
3. Exercise no opt-in, notify only, automatic on two namesake formats with one such copy opted out, metered/offline/unknown connectivity, rate limit, running/concurrent/remove, insufficient disk, changed source/plan/advisory/policy, cancel and restart before/after provider boundary. No job storm on restart or package replay after effect uncertainty. Run real unattended successes for Flatpak and the supported signed portable streams; require equivalent evidence for any advertised guest auto stream.
4. In native UI and Activity verify exact reason and independent state/read-back. Measure timers, network calls, idle CPU/PSS, queries, positive-case work bytes and unchanged startup on S23 and preceding build. Document process must be running, affected default modes, policy revision and actual trust/coverage limitations.

**Gate:** E33 and X01–X08. No daemon, default auto-apply, hidden user prompts or automatic AUR/system/unknown-trust path. Next is [S34.b](07-terminal-intake.md#s34b).
