# Work cards · cross-distribution support

[Order](../README.md#delivery-order) · [Gate](../12-testing.md#card-gate) · [Evidence](../evidence.md#record-template)

## Common adapter checklist

S12–S17 each extend only one real package family or profile. Run this list within each card. Use [guest lifecycle](../08-subsystems.md#guest-lifecycle), [typed sources](../09-repositories.md#source-definitions) and [common journey](../13-scenarios.md#common-provider-journey) as shared contracts.

1. Record supported release and image digest, native manager version, trust evidence and a successful non-executing read of an original test package. Build F04/F05 test data and capture the exact machine-readable output. Missing runtime, wrong architecture, dependency and wrong-signature cases come first.
2. Add one typed adapter/profile, inspector, validated source fields, capability check, sync-to-offers translation, exact plan, resolver comparison, apply, independent observation, entry mapping, remove/reconcile. Reuse guest runner, journal, library and UI. Do not add a new web command route or a manager-specific progress screen.
3. Verify native queries/arguments with fakes and recorded version-pinned outputs. Use the real manager in a disposable guest and compare the native database from an independent inspection. Check that preview makes no live install and no host or unrelated profile config changes. Test from a foreign-family host.
4. Verify local file drag and picker, repository card drag and exact Install, first-use base download, cancel, offline failure, launch of both GTK and Qt, retained documents, original digest, removal, crash and restart. Resolve any missing evidence before the next profile.
5. **Required recurring gate:** card E case + common journey + X01–X05, X07 and X08. Add X06 for a storage change. Report shared base bytes, per-app incremental bytes, idle containers, observations of exact installed identity and comparison with pre-run host inventory.

## S11

**Rootless execution substrate · R01–R04, R12, R24 · after S10.** End result: a test harness can prepare, run, observe and remove an isolated test GUI image without mutating host package state. Settle Q6 before implementing a package manager.

**Read:** [execution model](../08-subsystems.md#execution-model), [bring-up](../08-subsystems.md#profile-bring-up), [launch](../08-subsystems.md#launch-and-remove), [runner](../11-validation.md#process-boundary), [E11](../13-scenarios.md#e11).

1. Record a profile manifest with immutable base, supported rootless runtime range, publisher policy, architecture and test image digest. In the VM prove mapped UID, bounded resource controls, ordinary host user, local engine, no home/session access in the preparation stage and correct displays for both fixture toolkits.
2. Implement `services/runner.rs` supervised typed invocations and `packages/guest.rs` profile/OCI operations. Add capability reasons for missing runtime, unsupported storage, wrong arch and unavailable GUI integration. No global home mount and no automatic host configuration changes.
3. Implement private staged input, pinned base cache, labeled transient container, image publication/observation, exact launch, running-instance check and no-wide-prune removal. Exercise recovery by operation labels and immutable image IDs. Bind the guest locator to `services/launch.rs`.
4. Add `tests/guest_runtime.rs` with argument and label contract, unavailable engine, wrong image identity, deadline, foreign user data and cleanup. Add VM proof of two separately launched instances sharing a base; remove one, then the other. Show no idle containers.
5. Record M1–M4 GUI evidence with file dialogs, observed display backends, runtime grants, base layer cost and the new dependency decision. Expose no arbitrary image-running production UI for this proof.

**Gate:** E11, X01–X03, X05, X07/X08. Block if the real runtime needs administrator access, broad home access or a permanent daemon, or if required sessions fail.

## S12

**Debian DEB and APT · R08, R12, R14–R17 · after S11.** Read [Debian](../08-subsystems.md#debian-and-ubuntu), [E12](../13-scenarios.md#e12), and the [adapter checklist](#common-adapter-checklist).

1. Add `packages/apt.rs`, Debian pinned profile and `tests/apt.rs`. Check Debian package fields, `amd64`/`all`, native version epochs, control/data members, signed suite validity and artifact hash. Define a local-input trust indicator separate from signed APT provenance.
2. Add the constrained APT source editor for Debian. Produce scoped deb822 content in the guest and verify a signed `InRelease` → index → artifact chain. Sync offers and expose an explicit Debian target. A `.deb` filename does not prove compatibility.
3. Solve local and exact repository requests, compare approved dependencies on commit and verify installed `dpkg-query` identity, file ownership and launch entry. Execute the shared steps, including negative tests for cross-suite requests.

**Gate:** E12 and recurring gate. Include real non-DEB host evidence. Stop before adding Ubuntu source definitions.

## S13

**Ubuntu profile · R08, R14, R17 · after S12.** Read [APT profile boundary](../08-subsystems.md#debian-and-ubuntu), [E13](../13-scenarios.md#e13) and the [adapter checklist](#common-adapter-checklist).

1. Extend the APT adapter with a distinct Ubuntu profile, release, source grammar, keys and image. Never clone live Debian repository state. Compare cache and canonical endpoint keys for both profiles.
2. Resolve the target from supported metadata and solver facts. For a local DEB with more than one candidate, show revision-bound target IDs and require a choice; replan with that target. For a remote offer respect its bound profile. Reject incompatible target forgery.
3. Extend `tests/apt.rs` and the review UI cases for zero/one/two matching profiles. Verify user choice persists to image and receipt, and disabling one profile's repository never affects the other. Complete a separate Ubuntu install and removal.

**Gate:** E13 and recurring gate. Re-run the Debian isolation regression. The UI must not infer the target from the host OS.

## S14

**Fedora RPM and DNF5 · R09, R12, R14–R17 · after S13.** Read [Fedora](../08-subsystems.md#fedora), [E14](../13-scenarios.md#e14) and the [adapter checklist](#common-adapter-checklist).

1. Add `packages/dnf.rs`, Fedora profile and `tests/dnf.rs` with binary and source RPMs, epoch edge cases, invalid signatures, incompatible arch and missing dependencies. Capture actual DNF5 query and transaction data.
2. Add type-specific key and repo policy validation, guest configuration, verified package index projection, NEVRA selection and versioned parser. Explain metadata trust correctly. Test that a suite/arch/NEVRA change invalidates a reviewed plan.
3. Implement local and remote native transaction, independent RPM read-back, package-owned entry selection and removal of just that derived image. Complete paired GTK/Qt trials and compare the host inventory.

**Gate:** E14 and recurring gate. Stop on a non-deterministic or localized resolver protocol; obtain a supported structured API or record an adapter decision first.

## S15

**Arch pacman · R10, R12, R14–R17 · after S14.** Read [Arch](../08-subsystems.md#arch), [E15](../13-scenarios.md#e15) and the [adapter checklist](#common-adapter-checklist).

1. Add `packages/pacman.rs`, Arch profile, scoped keyring, generated repository policy and `tests/pacman.rs`. Reuse content classification ahead of tar. Detect mismatched `.PKGINFO`, arch, signature and incomplete compression.
2. Project an authenticated coherent Arch source snapshot and exact version/release. Plan native local-file and repository transactions. Ensure a changed rolling snapshot requests a coherent new plan rather than a partial update.
3. Use the guest runner to apply, observe the package database and verify owned executables. Define the shared Arch ownership slot used by the next card. Exercise the full journey and published format list.

**Gate:** E15 and recurring gate. Ensure an unsupported AUR recipe is still recognized separately and never routed as tar or a binary.

## S16

**AUR reviewed builds · R11, R14–R17 · after S15.** Read [AUR algorithm](../08-subsystems.md#aur), [E16](../13-scenarios.md#e16), [trust](../11-validation.md#trust-policy) and the [adapter checklist](#common-adapter-checklist).

1. Add `packages/aur.rs`, `tests/aur.rs` and isolated F05 recipes. Implement typed AUR service source and bounded metadata sync. Render recipe status and explicit manual selection only. Do not register AUR as a pacman binary mirror.
2. Accept both catalog and native snapshot inputs. Inspect metadata without executing code, bind all reviewable files/source pins to the plan, detect cycles, surface unsupported dependencies and require a selected split output. Add `RecipeReview` to Activity; revalidation must reject changed bytes.
3. Build only after explicit acknowledgement using a separate disposable unprivileged builder. Enforce resource limits and build isolation. Validate output package(s) as new inputs, compare planned identity and dependencies and reuse the Arch installer. Capture recipe and output digest provenance.
4. Verify cancellation before execution, interruption during build, failed build with cleanup, existing pacman slot conflict, no build on metadata sync and no access to the real desktop session during build.

**Gate:** E16 and recurring gate. A mocked success or unsigned substituted output cannot pass. Record build time and peak build resources separately from manager idle cost.

## S17

**Alpine Linux apk · R12, R14–R17 · after S16.** Read [Alpine](../08-subsystems.md#alpine), [E17](../13-scenarios.md#e17) and the [adapter checklist](#common-adapter-checklist).

1. Add `packages/apk.rs`, Alpine profile and `tests/apk.rs`. Pin apk-tools version, native package format, branch, index verification and architecture mapping. Reject Android archives, malformed Alpine payloads and wrong ABI.
2. Add the typed source editor and signed catalog projection. Resolve exact version, install/verify via the profile's `apk` database, launch a musl GTK/Qt fixture on a glibc host, then remove only that image.
3. Complete the shared checks. Compare the change list with the [family extension checklist](../08-subsystems.md#add-a-family). Record any newly discovered cross-cutting assumptions as a decision change; demonstrate no parallel router or dependency solver was required.

**Gate:** E17 and recurring gate. This is the concrete proof for “other distros”. After evidence, next is [S18](04-completion.md#s18).
