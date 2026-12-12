# 15 · Snap applications and the system boundary

[Scope and Q11](01-requirements.md#decision-checkpoints) · [Work cards](work/05-snap.md) · [Common provider contract](07-intake.md#shared-provider-contract) · [Acceptance](13-scenarios.md#e24)

**Proposed after S23 · R27 · D18 · Q11 open.** The target is a desktop app installed from an asserted `.snap` or an exact public Snap Store offer. A successful result includes independent launch, safe removal and restart recovery. The following design depends on proving what the installed daemon can actually guarantee.

## Scope gate

**S24 · [daemon](https://snapcraft.io/docs/tutorials/install-the-daemon/) · [authorization](https://snapcraft.io/docs/explanation/security/api-authentication-and-authorization/) · [REST API](https://snapcraft.io/docs/reference/development/snapd-rest-api/)**

1. **Record the owner decision first.** The proposed exception allows an unprivileged desktop client to request specific system-wide changes through an existing, OS-authorized `snapd`. The per-user receipt does not make a snap private to one user. Document supported hosts, who can authorize installation/removal, visibility to other users and the retention policy. If Q11 is open or declined, stop S24. No change to the per-user release follows from a missing decision.
2. **Use a disposable lab machine.** Pin OS, snapd/API versions and desktop session. Probe the local system socket, daemon readiness, architecture, actual confinement, authorization mechanism and supported change/observation APIs. Use the documented local client protocol only. No remote socket, general-purpose proxy, manager elevation, password entry in the WebView, daemon installation or changes to OS policy. Do not assume the S11 Podman guest provides a working snapd.
3. **Narrow the first supported set.** Public Store-asserted `amd64` desktop applications with full [strict confinement](https://snapcraft.io/docs/explanation/security/snap-confinement/), an ordinary single instance and a validated GUI command. Require compatible base and content snaps already present. Exclude classic/devmode, unsigned sideloads, services, system snaps, parallel instances, paid/private flows, unsupported interfaces and additional installs or refreshes outside the reviewed set.
4. **Prove both directions before enabling writes.** With an OS-authorized lab operator, demonstrate the exact install, menu entry, launch, retention and removal sequence below. Capture what can be observed without mutation, which changes require authorization, when a request becomes irreversible and how an interrupted change is identified. Test an external removal and reinstall of **the same revision**. A name, revision, time or stale receipt alone cannot prove continuous ownership.
5. **Stop condition.** If an exact install, conflicting-client exclusion, identifiable installation generation, reliable in-use check, data preservation or copy-specific removal cannot be demonstrated, record the missing guarantee and block S24. Never simulate a snap by unpacking SquashFS, assume a daemon feature, or replace a failed proof with a name-only operation. An approved design revision and a new lab run are needed to proceed.

Record the following contract against the pinned version. These are daemon resources on the local Unix socket, **never** routes exposed to the page. A resource's existence does not establish a particular guarantee.

| Native resource to check | Evidence required before S25 |
|---|---|
| `/v2/system-info`, `/v2/snaps`, `/v2/connections` | Supported daemon, full confinement, active and inactive revisions, exact instance identity and granted interfaces before and after the operation. |
| `/v2/assertions`, `/v2/snaps` | Distinguish offline verification from accepting assertions. Prove the authorized file install consumes the exact staged bytes without unreviewed side effects. |
| `/v2/changes`, `/v2/changes/{id}` | Correlation to this operation, terminal success/error, tasks, history lifetime and recovery when the response was lost. |
| `/v2/snapshots`, `/v2/snaps/{name}` | Recoverable retained data and proof the daemon can restrict removal to the reviewed installation. An earlier lookup followed by unconditional removal by name fails the competing-client test. |

## Local intake

**S25 · [snap format](https://snapcraft.io/docs/reference/development/yaml-schemas/the-snap-format/) · [assertions](https://snapcraft.io/docs/explanation/security/assertions/) · [revisions](https://snapcraft.io/docs/explanation/how-snaps-work/revisions/)**

An assertion is a signed statement. The declaration connects a name and publisher to the snap ID. The revision assertion connects that ID and a Store revision to specific bytes. A `.assert` file can carry the set of statements needed to verify a `.snap` offline.

1. Stage each selected item via [native intake](07-intake.md#intake). Use a bounded, read-only SquashFS reader on a standalone image. Read `meta/snap.yaml` as data: name, version, package type, architecture, confinement, base, apps, plugs, slots and declared services. Limit decoded metadata, reject duplicate keys, aliases and unsafe paths. No mount, execution, hook, assertion import or network call on drop. Ordinary SquashFS, an AppImage with embedded SquashFS and a snap component are distinct cases.
2. Compute the manager's SHA-256 and the native SHA3-384 over the staged snap. A `.snap` can use an already trusted matching assertion chain or a `.assert` explicitly supplied in the **same** picker/drop batch. Handle either order: stage both before pairing, associate by verified digest and size, never by basename or by reading neighboring files. An assertion is an inert companion result, not a second install. Retain the matching proof with the snap operation before cleaning the batch.
3. Verify the account/key chain, snap declaration and revision against the pinned Store authority with a maintained verifier. Cross-check publisher, canonical name, snap ID, native revision, byte count and digest. Compare native hash bytes after the documented decoding. The publisher's display version is not the revision. Do not infer a tracking channel from a local filename or assertion. Block missing, ambiguous, mismatched, expired or invalid proof. Offer **Select the snap and its assertion together** if the companion is missing.
4. Query current provider state without prompting for authorization. Existing instances or revisions without an exact owned receipt show **Managed elsewhere**. A running change, absent prerequisite or insufficient confinement disables the action with a reason. With several eligible GUI apps use revision-bound entry choices. Reject unexpected interface grants, implicit aliases, name collisions or daemon side effects that cannot be bounded before confirmation.

## Store input

**S26 · [Store API](https://api.snapcraft.io/docs) · [source policy](09-repositories.md#source-definitions) · [selection](10-discovery.md#eligibility-before-measurement)**

1. Start with at most 50 release-reviewed public name/snap-ID pairs for `amd64`, `latest/stable`. A refresh queries the supported Store info/channel metadata for that list under the existing source limits. Report the catalog as the supported subset. Do not send the user's search terms to the Store, scrape listings or treat arbitrary websites as Snap remotes.
2. Check channel and architecture against the Store channel map. Match name, ID, publisher, revision, size and SHA3-384 to the native assertions. Reject a fallback channel, unverified response or incomplete generation. Record the generation and a versioned SHA-256 offer pin over the exact native identity, channel, size and decoded digest. Preserve the verified last-good catalog on failure.
3. Only **Install from Snap Store** or dragging that offer starts the plan. Pin the selected revision, not the latest by name. If metadata review requires the full artifact, disclose the cost and require an explicit **Download for review** choice before staging it in private scratch. Otherwise fetch at I2. In both cases enforce [network limits](11-validation.md#network-boundary), verify the staged bytes and assertions, and compare the S25 inspection to the approved facts before any daemon effect.
4. Revalidate the channel mapping before commit. Record the offer's source channel separately from the tracking channel reported by snapd. Installing a local file does not prove channel enrollment. A moved channel, unavailable revision or different digest requires fresh review. Do not fall back to a different release, publisher or provider.

## Review and install

**S25–S26 · [operation protocol](04-operations.md#install) · [daemon requests](https://snapcraft.io/docs/how-to-guides/snap-development/use-the-rest-api/)**

1. Show **System · all users**, publisher, snap name/ID, version and revision, source/channel if known, confinement, relevant interfaces, required existing runtimes, selected app, bytes and automatic-refresh behavior. State that OS authorization may follow. Bind the `system_snap` acknowledgement to the exact install plan. A source add, search, preview or acknowledgement alone never authorizes an OS change.
2. Reserve the system instance slot under the normal installation lock. Recheck absence, provider version, preexisting bases and connections, proof chain, source revision if applicable and staged hashes. Use only the request sequence proved at S24. If accepting assertions changes the system assertion database, explicitly include that effect in review and journal it separately after confirmation. Never remove shared assertions to simulate rollback.
3. Journal intent before each daemon mutation. Allow the **OS** to handle authorization at this boundary. On denial or dismissal re-observe before reporting failure or cancellation. Record the daemon change ID durably as soon as returned, follow it to a terminal result and capture the actual affected objects. An accepted request is not completion. Do not automatically resubmit after timeout or lost response.
4. Read the installed instance independently. Match snap ID, revision, content proof, observed install generation, selected app, active state, required confinement and the approved change set against the before-inventory. Check the native desktop export. Only then publish the [receipt](03-storage.md#receipt), private launcher and installed row. Disagreement or uncertain external effects → `needs_repair`, retaining the slot and evidence.

## Launch and removal

**[Data locations](https://snapcraft.io/docs/reference/administration/data-locations/) · [snapshots](https://snapcraft.io/docs/how-to-guides/manage-snaps/create-data-snapshots/) · [updates](https://snapcraft.io/docs/how-to-guides/manage-snaps/manage-updates/)**

1. Keep the common manager directory. Let snapd own its mounts, data and exported menu item. Recheck identity for **Open**, launch the recorded app through the native Snap launcher as the user, and verify the system menu also works with the manager closed. Never run an executable from a mounted image directly or create a second menu entry.
2. A refresh, reinstall, disabled instance, different revision, new unreviewed retained revision or unprovable continuity is drift. Show the expected and observed facts. Block managed launch/removal on mismatch, preserve the receipt and offer **Check again**. Do not take over an external copy, suppress refreshes or change system-wide update settings.
3. Removal affects **all users** and ordinary snap removal can delete live snap data. Show the exact instance, affected revisions, retained snapshot and restore procedure. Require a fresh `system_snap` acknowledgement and normal OS authorization. Check ownership, exclusive targeting, all-user activity and running changes again. A busy instance is `in_use`; inability to prove the scope blocks removal.
4. Before withdrawal, journal a provider-managed, explicitly retained snapshot for the target instance and verify its completeness, integrity and recoverability under the approved policy. The automatic snapshot can expire or be disabled. If protected data would be lost, the snapshot fails or other users' data cannot be handled correctly, **stop before removal**. Do not copy other users' data into the manager, purge data, forget snapshots or remove bases and content providers.
5. Revalidate ownership and activity immediately before the proved daemon action. Withdraw only manager-owned projections. Track the removal change and independently verify absence of the exact instance and its daemon export, preservation of the snapshot and unchanged unrelated objects. Finish the tombstone with the retained-data reference. A replacement under the same name is never a cleanup target.

## Recovery decisions

| Last confirmed fact | After interruption |
|---|---|
| No daemon request submitted | Discard expired consent. Replan from intact staged input or ask for reselection. |
| Intent recorded, response or change ID lost | Reconcile against the before-state and authoritative change history. If uniquely attributable, follow that change; otherwise hold the slot for repair. No second request. |
| Change still running, including snapshot work | Observe the same ID. A client disconnect or late Cancel does not stop daemon work. |
| Only assertions or a snapshot were accepted | Record those residual effects. Preserve them and the live app if present. Never infer that the following install or removal also happened. |
| Matching owned installation or proved removal | Finish only the missing projections or cleanup in the [restart matrix](04-operations.md#restart-reconciliation). No new provider mutation on restart. |
| Daemon unavailable, history incomplete, external refresh or uncertain owner | `Unknown` or `Different`, never `Absent`. Preserve the evidence and explain what to recheck. |
