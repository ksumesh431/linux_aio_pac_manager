# Work cards · library and first sources

[Order](../README.md#delivery-order) · [Gate](../12-testing.md#card-gate) · [Provider journey](../13-scenarios.md#common-provider-journey) · [Evidence](../evidence.md#record-template)

Each format is one vertical feature: local intake and/or verified offer, useful review, install, independent observation, launch, safe removal and recovery. A format is not complete at recognition or copying.

## S05

**First full lifecycle: AppImage · R07, R14–R16 · after S04.** Deliver a usable installation and its inverse before adding another format.

**Read:** [AppImage](../07-intake.md#appimage), [receipt](../03-storage.md#receipt), [launch](../03-storage.md#launch-integration), [install](../04-operations.md#install), [remove](../04-operations.md#remove), [E05](../13-scenarios.md#e05).

1. Prepare F01/F02 known image fixtures and expected digests. In `tests/appimage.rs` prove preview does not execute the sample, non-executable original stays unchanged, and the invalid/missing runtime cases produce distinct outcomes. Add a real image launch case in the lab.
2. Split the provider module as needed, implement `packages/appimage.rs`: validate data layout and CPU, compute slot, report capability and trust, choose safe metadata/icon or fallback. Map the real plan and observation to S03. Keep receipt and provider logic independent of page data.
3. Implement I1–I6 using `actions/installations.rs`, `services/library.rs`, `services/launch.rs` and the early CLI dispatch in `src/bin/desktop.rs`. Handle atomic publication, desktop entry encoding and installed-copy permissions. Ensure packaging has a stable executable path in the test layout.
4. Wire only the owned-copy launches, reveals and removal-plan resources. Add Review → Install → Activity → Open / Show in folder and a functional Remove button. Implement per-app locking, provider observation, withdrawal, inventory cleanup and independent absence check. Preserve user data and original.
5. Add crash/duplicate tests around publish and removal. Validate first install offline, desktop menu launch without manager, intentional restart, duplicate, conflict and clean removal. Record binary/idle delta for any parser or digest dependency.

**Gate:** E05 plus X01–X03, X05, X07, X08. A launcher that only works with the manager open or a copy without verified removal blocks the feature.

## S06

**Simple uninstaller and repair UX · R16 · after S05.** End result: button and drag-to-remove have identical scope; changed files survive.

**Read:** [removal UX](../05-experience.md#installed-and-removal), [gesture rules](../05-experience.md#intake-and-gestures), [recovery](../04-operations.md#restart-reconciliation), [E06](../13-scenarios.md#e06).

1. Extend `tests/installed.rs`/`tests/recovery.rs` with two distinct copies, external lookalike, mutated export, extra user document, running app, missing provider and proved missing copy. Assert the exact target by key, not by name.
2. Add `InstallationRow` and `RemovalTarget` to `Installed/Index.tsx`. Implement pointer capture, threshold, cancellation and focus restoration. Route button and completed internal gesture to the same removal-plan action. Native external drops can only create intake.
3. Add a short review with the precise provider and preserved data, and separate safe **Keep app** action. Implement [installation checks](../04-operations.md#checking-an-installed-copy) through `installation_checks::store`. Surface `in_use`, `needs_repair`, **Check again** and proved metadata-only cleanup. Never offer destructive cleanup for `Unknown` or `Different`.
4. Test interrupted removal at both sides of withdrawal, provider and DB boundaries. Assert old key reuse cannot remove a later reinstall. Verify post-removal UI focus, Activity history and absence in real desktop menus.

**Gate:** E06 plus X01–X03, X07 and X08. Stop on any file outside the exact ownership inventory changing.

## S07

**Portable tar lifecycle · R13–R16 · after S06.** Deliver extraction of prebuilt apps with an explicit entry-selection workflow.

**Read:** [tar](../07-intake.md#tar-applications), [file boundary](../11-validation.md#filesystem-boundary), [limits](../11-validation.md#limits), [E07](../13-scenarios.md#e07).

1. Prepare F02 compression, layout, ambiguous and unsafe fixtures with expected inventory. Lock down detection before extraction. Verify tar-as-pacman, tar-as-AUR and Alpine identification take precedence even while those backends are unavailable.
2. Implement bounded streaming inspection and extraction in `packages/archive.rs`. Validate effective metadata names, wrapper rules, permissions, duplicate names, expansion and private roots. Add only necessary compression support with measured cost. No `tar` shell command or arbitrary installer.
3. Resolve executable candidates and persist revision-scoped choice IDs. Extend review only for the entry-point choices. Assemble the private payload and verify the deterministic inventory before using the common publication/launcher code.
4. Use the existing uninstaller and recheck portable tree ownership. A new file in the installed tree produces visible drift. Test changed bytes between inspection and extraction, cancellation, low disk and interruption.

**Gate:** E07 and common journey per decoder; X01–X03, X05, X07 and X08. Record any unsupported archive layout precisely instead of routing it to a shell.

## S07.a

**Archive routing and portable aliases · R13–R16, R25, R26 · after S07.** End result: ordinary `.tgz` and `.txz` apps complete the portable journey. Void and Slackware packages have a distinct, non-installable preview until their own cards.

**Read:** [S07 evidence](../evidence.md#s07-01--portable-tar-lifecycle), [archive dispatch](../07-intake.md#archive-dispatch), [tar rules](../07-intake.md#tar-applications), [limits](../11-validation.md#limits), [E07.a](../13-scenarios.md#e07a). Gzip and xz are already detected by content; the gap is family selection.

1. Add F09 paired examples to `tests/fixtures/`, `tests/archive.rs` and `tests/intake.rs`. Reproduce the same suffix with two different meanings. Put a valid `AppRun` first and a decisive package marker after entry 2,001, beyond S07's early scan. Record the observed result before changing the classifier.
2. In `src/services/packages/archive.rs` reuse the S07 decoders and name normalization. Replace first-match and prefix-only decisions in `markers` with a complete bounded scan. In `src/services/intake.rs` ensure `refine_tar` never turns a scan error into a portable result. Match the picker and drop paths.
3. In `Intake/Preview.tsx` and its typed props show **Void Linux (XBPS)** or **Slackware** and the unavailable reason. Check `src/http/handlers/intake_installations.rs` and the planning and apply paths in `src/services/installations.rs`. Recheck staged bytes even for a stale preview that previously said `tar`. Prove a direct request cannot reserve a portable slot or reach extraction in `tests/installations_http.rs` and `tests/installations.rs`.
4. Exercise portable aliases through the existing install, entry choice, launch and removal paths. Confirm naming the same bytes `.tar.xz` or `.txz` cannot create a second slot. Reopen an S07 installation and check its original receipt and launcher. Repeat Alpine, Arch and AUR rejection cases. Leave source configuration and guest installation to S17.a/S17.b.

**Gate:** E07.a, common journey for both portable aliases, X01–X03, X05, X07 and X08. Stop on any package reaching portable extraction, even with its provider missing. After evidence, next is [S08](#s08).

## S08

**Repository management · R17 · after S07.a.** End result: add/edit/enable/disable/retire the first real typed source. Begin with `portable` only; each provider card adds its own variant.

**Read:** [source schema](../03-storage.md#source-tables), [definitions](../09-repositories.md#source-definitions), [mutations](../09-repositories.md#mutations), [signed documents](../09-repositories.md#signed-documents), [E08](../13-scenarios.md#e08).

1. Add a `sources` forward migration with uniqueness and `models/source.rs` with active, disabled and retired factory states. Add `tests/repositories.rs` for canonical endpoints, incompatible targets, duplicate keys, stale revisions, detached requests and source retirement.
2. Implement `services/sources.rs` typed normalization, public key validation, bounded transport and signature verification using F06/F07. Support manual creation of a disabled draft, and validate a known fixture index before enabling. No arbitrary endpoint/code execution via UI.
3. Add `actions/repositories.rs` and the `source_change` execution branch. Add repository CRUD handlers and routes. Enqueue reviewed diffs, compare revision at publish, and record provenance. Enforce in-use and unmanaged rules even with direct requests.
4. Add `Repositories/Index.tsx` and a typed source editor. Show normalized diff, key, state, safe errors and disabled/unverified status. Omit unsupported profile options. Validate edit conflict behavior and offline disable/retire.

**Gate:** E08, X01/X02, X03 source, X04, X06 migration, X07/X08. The card passes when source state is correct and verifiable; offer visibility is S09.

## S09

**Verified portable catalog and exact install · R14, R17, R19 · after S08.** End result: an enabled source can populate Discover and supply an exact install by button or in-app drag.

**Read:** [sync](../09-repositories.md#catalog-sync), [portable payload](../09-repositories.md#portable-index), [icons](../10-discovery.md#icons), [identity](../10-discovery.md#identity), [E09](../13-scenarios.md#e09).

1. Add `catalog_state` and `offers` migrations, model(s), indexes and stable offer IDs. Add `tests/catalog_sync.rs` for valid generation, invalid partial replacement, stale revision and restart. Build a bounded, typed portable-index parser reusing S08 signature policy.
2. Implement `catalog_sync` in the executor with batches, pointer swap, revision bump and cleanup. Add refresh and icon routes, `services/catalog.rs`, normalized raster handling with fallback, and deterministic paginated reads. Verify disabled/retired sources disappear immediately.
3. Render real `Catalog/Index` rows, source label, freshness, explicit **Install from [source]** and pointer gesture. Add `install_plans::store` accepting `policy=exact` only at this point. Revalidate offer, source revision and artifact pin; hand verified staged downloads to the existing AppImage/tar actions.
4. Test last-good browse offline, stale or changed artifact refusal, malformed icon, signed empty list, cancellation and generation swap. Repeat the [S07.a dispatch cases](../07-intake.md#archive-dispatch) with a signed portable offer. Complete installed launcher and removal proof from each available portable offer.

**Gate:** E09, X01–X07 as applicable and X08. No recommendation or switching by package name. Inspect memory/DB cost with a large generation.

## S10

**Flatpak · R06, R14–R17 · after S09.** End result: user-scoped signed remote, local ref and bundle can all install and remove without disturbing other apps.

**Read:** [Flatpak](../07-intake.md#flatpak), [source policy](../09-repositories.md#source-definitions), [Q5](../01-requirements.md#decision-checkpoints), [E10](../13-scenarios.md#e10).

1. Prove `libflatpak` binding, GLib compatibility, transaction resolution/abort and no preview side effects with F03. Capture actual versions in the decision log. Add `flatpak` feature, native CI prerequisites and stripped/full jobs only after this proof.
2. Add `packages/flatpak.rs` and `tests/flatpak.rs`. Implement capability, full ref/commit parsing, `.flatpakrepo` review, `.flatpakref` new-remote workflow and bundle reader. Add user-remote source schema, controlled edits and unmanaged status. Query actual typed refs and runtime costs for catalog.
3. Verify planned transaction including dependencies and origin; on confirm authorize only the matching resolved set. Expose progress and postcondition observation. Integrate the private launch entry while respecting the native Flatpak menu export. Implement exact user-ref uninstall with shared runtime and data retention.
4. Test branch collision, existing system copy, altered remote, failed signature, lost runtime, unknown result, cancellation and external drift. Record before/after user and system remote/ref inventories and real menu counts.

**Gate:** E10, common journey, X01–X05, X07 and X08; X06 if schema changed. A disabled-only build or fake transaction cannot pass. After evidence, next is [S11](03-distros.md#s11).
