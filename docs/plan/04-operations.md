# 04 · Operation executor, lifecycle and failure recovery

[Storage](03-storage.md) · [Interface](06-contracts.md) · [Failure codes](11-validation.md#failure-catalog) · [Crash tests](13-scenarios.md#x03)

## Invariants

1. A preview may inspect, hash, query, download verified metadata and write disposable scratch. It cannot install an application, run package code, enable a repository, publish a launcher, or remove anything from the live library.
2. Every durable effect has a committed **intent before** and an **observation after**. A process exit code is not an observation of the resulting installed state.
3. Only one executor changes provider/library state. Claim work with a conditional DB update even when it appears to be the sole worker. Short read-only lookups do not join the writer queue.
4. A confirmation binds one operation, revision, plan digest, choices, dependencies, trust facts and expiration. Any material change clears approval. The UI cannot construct or modify executable actions.
5. Report success only after the postcondition is observed and the durable row matches it. Never promise atomic rollback of a package tool together with SQLite. Quarantine uncertain work rather than replaying it.
6. `failed` means no unaccounted external change. `cancelled` means known safe stop. `needs_repair` means reconcile before a conflicting change. There is no silent “probably installed” state.

## Domain interfaces

Pseudocode denotes ownership and results, not an extra framework. Implement plain functions and a closed `match` over providers. Extract a runner or network seam only where a real side effect needs a fake. Avoid one trait per table or use case.

The closed provider set grows on the owning cards: `appimage`, `tar`, `flatpak`, `apt`, `dnf`, `pacman`, `aur`, `apk`, `xbps` (S17.a), `slackware` (S17.b) and conditionally `snap` (S25). A recognized family alone cannot create an executable plan. Both new distro providers use the existing guest transaction.

```text
Intent = Install(LocalInput | Selection) | Remove(installationKey, revision, mode)
       | Check(installationKey, revision)
       | SourceChange(change) | CatalogSync(sourceKey, revision) | DirectorySync
LocalInput = NativeItem(batchKey, itemIndex, safeLabel, stagedDigest?)
Selection = Exact(appKey, offerKey, generation, sourceRevision) | Auto(appKey, catalogRevision)
Planning = Choice(allowed ids) | Review(Plan) | Rejected(Failure)
Observation = Absent | Exact(ObservedIdentity) | Different(summary) | Unknown(reason)
Effect = NotStarted | Staged | MayHaveChanged | Verified

submit(intent, requestKey)                  -> operationKey or existing operation
inspect(stagedHandle, limits)               -> ClassifiedArtifact
resolve(intent, facts, optionalChoice)      -> Planning
confirm(operationKey, revision, digest)     -> queued or current state
execute_claimed(operationKey, cancellation) -> next durable state
observe(expectedIdentity)                   -> Observation
publish(receipt, ownedExports)              -> verified inventory
reconcile(operationKey)                     -> verified result or repair options
```

`Plan v1` is immutable and contains: kind, operation key, proposed installation key if applicable, selected exact provider/profile, source key/revision/generation or staged input digest, provider pin, proposed ownership key, version/arch/channel, dependency identities and sizes where available, expected prior state, required choices, trust classification, warnings, affected resources, download estimate, free-space requirement, and expiry. Store the actual plan privately; [review props](06-contracts.md#review-contract) are a projection. The digest excludes progress/activity timestamps but includes all material fields and expiry.

An actionable dependency must not be hidden by truncating a list. Persist a digest of the canonical full closure and a count plus bounded paginated details for large plans. If the native tool cannot describe a change accurately, identify what is unknown and block automatic eligibility. Never allow an unknown destructive dependency change.

## State machine

`kind` is `install`, `remove`, `check`, `source_change`, `catalog_sync` or `directory_sync`. Interrupted work is reconciled on its original operation. A new check of a previously successful installation has its own identity. `phase` describes current work, such as `copy`, `inspect`, `resolve`, `measure`, `download`, `build`, `provider`, `export`, `cleanup`; phase is not authority to run the next step.

```mermaid
stateDiagram-v2
    [*] --> queued_plan
    queued_plan --> planning
    planning --> awaiting_choice
    awaiting_choice --> queued_plan
    planning --> awaiting_review
    awaiting_review --> queued_apply
    planning --> queued_apply: preauthorized refresh or verified preset
    queued_apply --> applying
    applying --> verifying
    verifying --> publishing
    publishing --> succeeded
    applying --> needs_repair: unknown effect
    verifying --> needs_repair
    publishing --> needs_repair
    needs_repair --> queued_reconcile
    queued_reconcile --> reconciling
    reconciling --> needs_repair
    reconciling --> succeeded
    reconciling --> failed
    planning --> failed
    awaiting_review --> cancelled
    succeeded --> [*]
    cancelled --> [*]
    failed --> [*]
```

The diagram shows the main paths. The following transition table is normative, including shortcuts and error paths. Anything else is a stale request or internal invariant failure.

| From | Allowed next state | Actor and condition |
|---|---|---|
| none | `queued_plan` | Submit after request validation and native capability check. |
| `queued_plan` | `planning` | Worker claims by key, state and revision. |
| `planning` | `awaiting_choice`, `awaiting_review` | A choice from a finite set is needed, or return a bounded immutable review. |
| `planning` | `succeeded` | A requested `check` completed with an exact match and no repair required. Record the observed health. |
| `planning` | `queued_apply` | Only requested refreshes or a verified, fresh, unedited, one-click preset whose displayed revision matches. Record authorization basis. No package shortcut. |
| `awaiting_choice` | `queued_plan` | User selects an allowed ID from this revision; resolve again with it. |
| `awaiting_review` | `queued_apply` | Explicit confirmation of current unexpired digest and required acknowledgements, one conditional update. |
| `awaiting_review`, `queued_apply`, `applying` | `queued_plan` | Material change or expired plan **before** first external effect. Release any still-private, never-published slot reservation and clear approval in one transaction. When input bytes changed discard them and fail with reselect instead. |
| `queued_apply` | `applying` | Worker rechecks capability, slot, locks and authorization, reserves row if needed. |
| `applying` | `verifying` | Effect requested and returned; journal exact provider result. |
| `verifying` | `publishing` | Observed required result: exact identity for install, absence for remove, verified staged generation/config for sync. |
| `publishing` | `succeeded` | Owned projections verified; SQL result and terminal event committed together. |
| Pre-effect or fully compensated work | `failed`, `cancelled` | Verified no live effect remains. A cancelled review or expired untouched intake is safe. Include reason. |
| Any in-flight effect with ambiguous result | `needs_repair` | Preserve observations and exclude conflicting slots. Other unrelated operations can proceed. |
| `needs_repair` | `queued_reconcile` | Startup or **Check again** requests read-back; no implicit retry. |
| Interrupted nonterminal row | `queued_plan` or `queued_reconcile` | Startup only: a verified pre-effect input can be replanned without approval. Any possible external effect must be observed via reconciliation. A lost private handle can instead fail safely. |
| `queued_reconcile` | `reconciling` | Worker acquires applicable locks. |
| `reconciling` | `succeeded`, `failed`, `needs_repair` | Prove the result, prove no effect, or keep it unresolved. Only complete missing, provably owned projections of a previously confirmed change. Any different destructive action requires a new reviewed plan. |
| `failed`, `cancelled`, `succeeded` | none | A new retry is a new request linked to its predecessor, never a reset of history. |

**Phase 2 deltas apply on their owning cards:** [S27](work/06-updates.md#s27) adds `update_check`, [S28.a](work/06-updates.md#s28a) adds `update` and [update recovery](16-updates.md#interruption-and-recovery); S32 adds `advisory_sync` as a metadata refresh. Only [S33's journaled policy](16-updates.md#automatic-updates) permits automatic authorization for a narrowly eligible `update`; all install/remove confirmations retain their original rules. [CLI review handoff](18-cli.md#execution-and-locks) preserves an untouched unconfirmed plan between invocations, without replaying confirmed effects.

## Scheduling and contention

1. Use one UI process lock and one worker task in its Laravel application scope. Create the wake primitive before accepting requests; coalesce wake-ups. The **row** is the work; a notification is just a hint. Startup drains recovery before enabling new changes. Do not depend on `laravel dev`'s separate queue process.
2. In `submit`, normalize intent, hash it, insert `request_key` with a unique constraint, and attach an `accepted` event. A matching duplicate returns the same operation without another effect. A different payload with the same key returns `request_conflict`. A native multi-drop creates a separate request and outcome per accepted item.
3. Commit, then wake. Prepare to receive the next notification **before** checking for claimable rows so a wake cannot get lost between a scan and wait. Pop oldest queued reconciliation first, then oldest apply, then oldest plan; use `created_at, id`. Bound apply preference to four consecutive claims if other work waits. `awaiting_*` holds no worker, external lock or DB transaction.
4. Claim with a conditional transition, execute outside the transaction, then append outcome and update revision in a short transaction. Re-read eligibility at claim. Reject concurrent review submissions with incompatible revisions; an identical repeated confirmation returns the existing progress page. Never hold a Rust mutex across an await.
5. Use `task::spawn_blocking` for CPU-heavy archive, hashing or synchronous library calls with a bounded semaphore. Test for cancellation between chunks; dropping an async wait does not cancel a blocking closure. Use application scope from native callbacks. No detached task may outlive an operation without journaled recovery.
6. Progress uses the provider's reported totals or a stage label with `null` progress. Coalesce writes and UI notices to at most four per second per active operation; commit every boundary synchronously. Silence or a timeout is never reported as 100%.
7. Bound outstanding work, staging space and time using [limits](11-validation.md#limits). Yield between catalog batches and avoid occupying the only worker during a human prompt. A maintenance trigger submits at most one refresh per source. Coalesce identical queued syncs.

## Planning and confirmation

1. Resolve the private input handle or active offer. Validate size/type/architecture and classify before generic extraction. A missing provider returns `provider_unavailable` with the applicable feature, never a different installer.
2. For an explicit choice load only that offer. For auto, apply [selection](10-discovery.md#selection). Re-read current source eligibility and provider prerequisites. Inspect the installed slot, including unmanaged copies known to the provider. A change of version is not an implicit upgrade.
3. Return opaque choice IDs for ambiguous Debian vs Ubuntu targets, archive entry points, or AUR split outputs. Only IDs generated for that operation and revision are acceptable. Never take paths or CLI flags from a choice form.
4. Generate a review with the exact source, dependencies, target, trust, transfer estimate, managed path and retained data. A plan expires in 15 minutes; display elapsed/expiry and re-resolve on demand. A network measurement's freshness is separate from approval of a frozen choice.
5. Confirmation rechecks expected revision, stored digest, expiry and required trust/recipe acknowledgements in the DB. The worker repeats the material checks immediately before mutation: bytes, provider slot, image pin, source signature/revision, dependency snapshot, authorization, disk space and launchability. Changed facts return to review with a visible diff. Never substitute an unreviewed source after confirmation.

## Install

| Step | Durable checkpoint | Effect and verification |
|---|---|---|
| I1 reserve | `slot_reserved` | Under exclusive app lock, insert `pending` for the reserved key and unique ownership slot. Store pre-install observation of absence. If occupied, return existing managed copy or conflict. |
| I2 prepare | `input_verified` | Re-hash staged bytes or fetch exact signed content. Resolve required dependencies as specified by the adapter. Check available space per relevant filesystem. No public launcher yet. |
| I3 apply | `provider_intent` → `provider_observed` | Record stable locator or operation label before invoking the provider. Portable: assemble private entry. Flatpak: approved user transaction. Guest: prepare exact derived image. Record returned locator and any created resources. |
| I4 check | `identity_verified` | Read back independently: digest, user ref/commit, or labeled image and package version. Compare all material fields. If uncertain, preserve the slot and mark `needs_repair`. |
| I5 publish | `publish_intent` → `entry_present` → `exports_present` | Construct and sync receipt and launcher in stage. Publish entry no-replace. Publish verified external exports only when required. Log intent per export. A launcher refuses a non-installed SQL row. |
| I6 finish | `installed` | One transaction stores locator, receipt bytes/digest, `installed` state, timestamps, `succeeded` and visible result. Clean unneeded scratch; retain failed cleanup as a visible maintenance item. Signal the UI. Never auto-run the new app. |

**Snap extension only:** [S25's reviewed daemon sequence](15-snap.md#review-and-install) runs inside I3–I4. Keep intent, daemon change ID where provided and independent observation **per effect**, including assertion acceptance. A client timeout or OS authorization dismissal after an earlier effect requires [provider reconciliation](15-snap.md#recovery-decisions), never a repeated install.

If preparation fails before any external effect, remove only private stage data, close the reservation as `removed` with no `installed_at`, and report failure or cancellation. A confirmed install that succeeded externally but lacks its receipt must be reconciled, not reinstalled.

## Remove

1. Create a removal plan for one `installationKey` and expected revision. Read the immutable locator and inventory, observe the provider, list owned exports and preserved data. A missing copy is a reconciliation case. An unmanaged or mismatched copy is not a removal candidate.
2. On confirmation, take the exclusive per-app lock without waiting indefinitely. If launched/running, show `in_use` and let the user close it. Recheck SQL revision, provider identity, inventory and export digests. A changed or extra file halts before deletion. Never terminate arbitrary user processes.
   - S25 only: complete the [Snap retention and activity checks](15-snap.md#launch-and-removal) before step 3. An already-created snapshot must be accounted for even if removal does not proceed.
3. Commit `removing` and `withdraw_intent`; the fast launcher now refuses the copy. Withdraw verified manager-owned exports and atomically move the entry to `retired/<operationKey>`. Never traverse a link to another tree. A verified failure before provider mutation can restore unchanged artifacts without overwriting new files.
4. Write `remove_intent`. For a portable app the withdrawn tree contains the payload. For Flatpak remove the exact owned user app ref and its own extensions (`<app id>.…`), excluding unrelated runtimes, other branches and user data. For a guest remove only its owned derived image and owned inactive transient resources; refuse external consumers. Do not prune base layers globally.
   - S25 only: recheck the same system instance and ownership generation, then follow the authorized removal change to its observed result. Leave the system export and retained data to snapd.
5. Check absence from live `apps/`, owned exports and the exact provider. Finish verified private cleanup (file-by-file from inventory for portable content), then commit `removed`, `removed_at` and `succeeded`. Retain `user-data/`, external settings and documents. Record residual cleanup separately if it cannot be proven safe; show `needs_repair` until required cleanup is complete.
6. A second removal of a successfully removed key reports **Already removed** from its tombstone with no new effect. Never use the latest copy of the same app as a replacement target. An interrupted removal cannot authorize a new provider uninstall on restart.

## Checking an installed copy

S06 adds **Check again** on an already installed row. It submits a new `check` operation, not a replay of a terminal install. If an unresolved operation already owns the slot, direct the user to that operation's reconciliation instead. Read the expected receipt and observe the provider under the app lock:

- Exact match and intact projections: update observation time and health, then succeed with no provider change.
- Exact payload and matching receipt, but a provably missing manager-owned launcher or export: offer a scoped **Repair entry** review. On confirmation recheck the problem, regenerate only the missing file, refuse overwrite, verify its digest and publish the new observation. Never reinstall the package.
- Verified absence: mark the installation `needs_repair` with the absence reason. Allow a new `missing_entry` removal plan, comparing revision and proving absence again at commit. Remove only verified manager metadata. Retain user-created files.
- **S27.a, not implemented:** the same user Flatpak ref and origin, or the same host package, at a different commit or version is `updated`, not drift. Record it under the [outside-update contract](16-updates.md#updates-made-outside-the-manager). Verified absence of the ref or package gets the same `missing_entry` cleanup as a missing portable copy.
- Different or unknown state: show drift/unavailable reason and record it. No ownership transfer. The user can resolve the external problem and repeat observation. A changed export cannot be classified as missing.

### Every state has a way out

**[D45](02-architecture.md#decision-record) · S27.a and S27.d, implemented on `main`, not released.** After any Check, the row offers at least one next step that works from that exact state. A button that is refused every time does not count.

| What Check finds | Next step that must work |
|---|---|
| Same Flatpak ref and origin, or same host package, at another version | Open and Remove, under the [outside-update contract](16-updates.md#updates-made-outside-the-manager). |
| Files, Flatpak ref, host package or guest image gone | Record-only cleanup. It removes the manager's record and leftovers and calls no package manager. |
| Same name but another origin, package manager or architecture | Record-only cleanup. The app itself stays installed. |
| Portable files changed or added | Remove, after a review that lists the changed and added files and needs its own acknowledgement. Added files are kept and their folder is shown. Or [accept the changes](#accepting-changed-portable-files) and open it again. |
| Only the menu entry was edited | Open and Remove. The edited entry is never overwritten or deleted without its own confirmation. |
| Guest image present, but its package or entry differs | Remove the exact image and container this installation owns, by ID and labels. |
| Stored receipt damaged | Record-only cleanup that moves the files to `user-data/<key>/kept-files` and names that folder. |
| Installed host package has no app to open | Listed with the reason; Remove. |
| An install or removal was interrupted | The operation's own check ends it as installed or removed. An install that did nothing frees its slot. |
| Flatpak, Podman or the package manager cannot be read | Check again, naming the missing tool. Nothing is treated as gone and nothing is cleaned up. |

### Accepting changed portable files

**[D48](02-architecture.md#decision-record) · S27.d, implemented on `main`, not released.** After Check reports changed files, an AppImage or tar app offers **Accept changes…** next to Remove.

1. The review lists changed, added and deleted files and changed permissions, and needs its own checkbox. It says that the manager cannot tell who made the change.
2. The plan pins the digest of a new inventory of the whole payload. Apply reads every file again under the app lock. Any difference ends as `changed` and accepts nothing.
3. Links and special files, a missing or non-executable main file, and an unreadable original file list cannot be accepted. The operation says so; Remove still works.
4. Write order: `inventory.next.json`, `manifest.json`, the SQL row, then rename to `inventory.json`. The SQL row decides. After a stop, the operation's own check finishes an acceptance the row contains and undoes one it does not.
5. Inventory entries carry `sinceInstall: added | changed`, so removal treats accepted files like unaccepted ones. Old inventories have no such field and keep their digest.
6. The version, artifact pin, installation key and `installed_at` stay. Launch never accepts anything.

## Cancellation and retry

- Before confirmation: release handles, clear only owned scratch and mark `cancelled`. During reversible preparation: set `cancel_requested`; worker stops at the next chunk boundary and verifies no external changes. Idempotent repeated requests return the same status.
- During provider commit, non-interruptible verification or publication: display **Finishing safely** and disable Cancel. A late cancellation request records the request, not a fictitious cancellation. Await the provider, observe, and report the actual result. A timeout with uncertain effects is `needs_repair`.
- Automatically retry at most two transient **read-only** network requests with capped backoff and `Retry-After` handling, respecting the overall deadline. No automatic retry of package mutations, uninstalls, signature failures, build scripts or source edits. A failed read can be retried by the user with a new request key.

## Restart reconciliation

Acquire the UI lock before recovery. Inspect only known manager-owned paths and labeled resources. For each nonterminal row snapshot the last intent and observation, then reacquire the app lock. If an external tool may still be active, leave a visible busy/repair state. A process ID by itself is insufficient proof of ownership or completion.

| Last durable information | Observation | Required result |
|---|---|---|
| Queued or planning; private handle lost | No complete verified staged copy | Fail `input_expired`, ask to reselect. Original file untouched. |
| Valid staged copy or awaiting review | No effect and complete bytes | Recover preview only, revalidate or expire. Clear unconsumed approval from a previous launch. |
| Confirmed/queued, no provider intent | No effect | Return through planning for fresh review. Do not silently resume an install or removal. |
| Install intent without recorded completion | Exact **and provably owned** resource | Reconstruct missing receipt/export from the approved plan and observation. Commit once. A matching name alone is insufficient. |
| Install intent, verified absent everywhere | No partial state | Clean private stage and reservation; `failed`, explicit retry possible. |
| Entry published but SQL incomplete | Matching receipt, provider and export inventory | Complete missing owned projection if safe, then commit `installed`; never call install again. |
| Removal withdrew entry, provider still exact | No removal effect proven, no conflicting export | Restore withdrawn artifacts if unchanged and mark interrupted failure. Otherwise require inspection. |
| Removal intent, exact target absent | Only verified owned leftovers | Finish authorized cleanup and mark `removed`. If provider is unavailable, absence has **not** been established. |
| Repo update / sync interrupted | Old pointer live, incomplete new generation | Keep old, discard invisible scratch. Read back external remote before deciding whether to restore or complete an edit. |
| Different owner, changed files, mismatched commit, unknown image, DB/manifest divergence | Any ambiguity | `needs_repair`; preserve both sides. Offer **Check again**, **Show details**, and bounded projection repair only with proof. No delete-by-name or automatic adoption. |

`Check again` on such a row performs observation. If only a known unmodified projection is missing, restore it from the matching authoritative receipt. To handle an externally removed app, first show the absence; then present a fresh, explicitly reviewed **Remove missing entry** plan limited to its own unchanged metadata, never the provider. A corrupt or missing registry enters [recovery mode](14-delivery.md#upgrades-and-recovery).
