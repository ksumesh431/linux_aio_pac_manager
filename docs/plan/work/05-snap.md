# Work cards · Snap extension

[Order](../README.md#delivery-order) · [Gate](../12-testing.md#card-gate) · [Provider journey](../13-scenarios.md#common-provider-journey) · [Evidence](../evidence.md#record-template)

These are sequential **post-S23** cards. Start each with its predecessor's evidence. Use the native provider contract and the existing journal, never the distro adapter checklist. Q11 is a product decision, not a flag a coding agent may enable.

## S24

**Snap scope and real feasibility · R15, R16, R24, R27 · after S23.** End result: a recorded decision and reproducible evidence that a specific snapd version can honor the product's ownership and retention rules. This lab gate does not enable a production installer.

**Read:** [Q11](../01-requirements.md#decision-checkpoints), [scope gate](../15-snap.md#scope-gate), [review and install](../15-snap.md#review-and-install), [launch and removal](../15-snap.md#launch-and-removal), [E24](../13-scenarios.md#e24).

1. Locate the explicit Q11 decision and the S23 record. Without both, report the missing input and stop. In the decision record identify supported hosts, OS authorization, permitted changes, how to preserve data, and who can approve a change in scope.
2. Prepare F10 in a disposable VM with existing snapd, two OS users and known unaffected snaps. Record API/tool versions, confinement support and behavior on a host without snapd. Use upstream documentation and observed structured results to identify the exact operations, fields and failure cases needed by the adapter.
3. In the lab demonstrate an asserted install and removal, authorization denial, change tracking after a disconnect, menu launch and verified data restore. Check installed generations, competing operations, external refresh, same-revision reinstall and a busy second user. Prove the operation can be limited to the reviewed object even when a different client intervenes.
4. Record the sanitized before/after inventories, reproducible fixture instructions, versions, supported request sequence, missing capabilities and resource costs in the ledger. Update [D18](../02-architecture.md#decision-record) by dated revision with the outcome and supported range. Keep only bounded public fixture material in `tests/fixtures/`.

**Gate:** E24, X01–X05, X07 for authorization/dialogs and X08. An unapproved scope, a mock daemon, a name-only uninstall, an unproved restore or an unbounded host effect blocks S24. Only a positive decision **and** real successful evidence allow [S25](#s25).

## S25

**Local asserted Snap lifecycle · R14–R16, R27 · after S24.** End result: a supported `.snap` and its proof can be selected locally, installed through the approved daemon, opened and removed with retained data.

**Read:** [local intake](../15-snap.md#local-intake), [review and install](../15-snap.md#review-and-install), [launch and removal](../15-snap.md#launch-and-removal), [recovery](../15-snap.md#recovery-decisions), [receipt](../03-storage.md#receipt), [E25](../13-scenarios.md#e25).

1. Start with S24's recorded capability range and F10. Add `tests/snap.rs` cases for missing daemon, partial confinement, false SquashFS matches, reversed file order, wrong digest, unsupported snap type, existing external instance and denied authorization. First show intake cannot install the valid fixture yet.
2. Add the `snap` provider in `src/services/packages/snap.rs`. Implement lazy capability and read-only metadata inspection. In `services/intake.rs` stage and pair assertions by content within a single selection. Keep local preview offline. Surface the exact unavailable or verification reason and entry choices in `Intake/Preview.tsx` and `Activity/Show.tsx`.
3. Extend the closed provider/locator readers, review projection, confirmation checks and operation executor. Use the S24-proved local daemon client. Bind `system_snap` to the exact instance, permissions, revision, approval and effects. Reject a direct request missing that scope. Journal each external effect and backend change ID; prove the installed state before publication.
4. Wire `services/launch.rs`, `services/installations.rs` and `Installed/Index.tsx` to the private launcher, provider-owned menu export, system scope, drift checks, snapshot and removal rules. Keep the snapshot reference after removal. Test restart at each daemon and publication boundary in `tests/recovery.rs` and verify no blind retries.
5. Run the common journey via picker and file-manager drop on supported hosts. Include the changed-host inventory allowed by Q11, the second user's observations and restore proof. Repeat the S23 per-user paths on a clean machine without snapd.

**Gate:** E25, common journey and X01–X08. Block on an unexpected system change, double launcher, silent update, lost user settings or uncertain removal. S25 claims local files only. Next is [S26](#s26).

## S26

**Public Snap Store offers · R14–R17, R19–R21, R27 · after S25.** End result: users can find a supported public Snap Store offer locally and explicitly install the exact reviewed revision through the S25 lifecycle.

**Read:** [Store input](../15-snap.md#store-input), [source definitions](../09-repositories.md#source-definitions), [catalog sync](../09-repositories.md#catalog-sync), [selection](../10-discovery.md#eligibility-before-measurement), [E26](../13-scenarios.md#e26), [release gate](../14-delivery.md#release-decision-and-support).

1. Prepare a bounded list of reviewed public app identities and F06/F07/F10 responses. In `tests/catalog_sync.rs` exercise valid and invalid assertions, a moved channel, missing architecture, changed publisher and partial refresh. Document the public Store API version and request limits used in the live trial.
2. In `services/sources.rs`, `services/catalog.rs` and `Repositories/Index.tsx` expose the fixed `snap_store` definition. Cache a complete verified generation. Support enable/disable, refresh and retirement without editing snapd settings. Never turn an arbitrary custom URL into a Snap Store endpoint.
3. In `Catalog/Index.tsx` and `services/selection.rs` show system scope, publisher, channel and revision. Test local fuzzy search, source toggle and in-app drag. Enforce explicit selection in the backend even when this is the only offer or the fastest download. No automatic network probes for Snap.
4. Fetch and verify the chosen bytes and assertions. Use the same S25 transaction, ownership slot and removal logic. In `tests/snap.rs` prove that a local copy collides with the same Store instance, a changed offer requires review and source retirement leaves installed copies usable.
5. Complete the live Store journey and local regression on a clean candidate. Repeat [S22 packaging](04-completion.md#s22) and [S23 certification](04-completion.md#s23) for the extended scope, including upgrade from the per-user release, an offline launch and a supported host with no daemon.

**Gate:** E26, common journey and X01–X08. An index-only demo or a download that launches a different revision fails. Require candidate evidence for R01–R27 before shipping Snap; record remaining limitations and the release decision in the ledger.

If this track is scheduled after verified Phase 2, preserve the earlier release scope too: re-run the affected S27–S36 checks (including provider-managed update status, CLI capability and Open With for asserted inputs) on the Snap candidate. [Phase 2 track order](../README.md#phase-2) does not change Q11 or grant authority for system refresh.
