# 14 · Delivery, change management and operations

[Work sequence](README.md#delivery-order) · [Test strategy](12-testing.md) · [Evidence](evidence.md)

## Change control

Run this cycle once per card. The aim is reliable small releases without adding production services. A person may cover multiple roles on a small team; record who made the decision and what evidence they used.

| Stage | Responsible role | Required output / exit condition |
|---|---|---|
| Requirement | Product owner | Affected `R` IDs, user outcome, acceptance and constraints. Resolve or record the [decision checkpoints](01-requirements.md#decision-checkpoints). |
| Design | Technical owner | Relevant decision ID, interface/storage changes, failure handling, dependencies, budget impact and affected profiles. Check the installed framework version. |
| Implementation | Coding agent/engineer | One card, focused diff, tests for observable changes, no unrelated starter cleanup. Update context at material changes. |
| Verification | Test owner | G1–G4 evidence, negative and interrupted cases, actual provider and desktop cells, performance deltas. Failed tests get a reproducible defect. |
| Review | Maintainer | Check authorization, irreversible effects, dependency provenance, recovery, documentation and compatibility. For destructive changes independently inspect the ownership and cancellation cases. |
| Release | Release owner | Immutable signed artifact, provenance, SBOM, install/upgrade report, matrix and go/no-go. |
| Operations | Support owner | Known issues, redacted diagnostics, incident triage, directory/key lifecycle, rollback/repair and next maintenance date. |

New requests enter the trace table first. Record impact on previous receipts, migrations, profile pins, test cells, UI and installed applications. Amend the relevant design section and add a decision revision; split a large card into `Snn.a`, `Snn.b` with independent gates and preserve the parent ID. Change only one active scope at a time. If a later feature breaks a verified one, reopen the failing gate or add a corrective sub-card before continuing.

**Impact check ([D46](02-architecture.md#decision-record)).** When a decision changes how apps are installed, stored, launched, updated or removed:

1. Search the plan for every later card, contract, scenario and requirement that relies on the old behavior. Search for the old terms as well as the new ones.
2. Fix each one now, or mark it **Revise before use** with the open points.
3. List them in the decision's validation column. If there are none, say that you checked.
4. Do this in the same session as the decision. The card stays open until it is done.

**Definition of ready:** previous gate link; exact behavior and exclusions; design defaults or recorded decision; fixture and real lab available; tests, negative cases and rollback identified; no unknown privileged operation hidden in the task. **Definition of done:** G0–G5 passed, artifacts recorded and repeatable, no required skipped test or open high-severity issue, current state and next action updated. “Code generated” is not done.

## CI and test environments

### Per change

1. Fix the existing [workflow](../../.github/workflows/ci.yml) at S00 to align with SQLite-only Cargo features. Use a unique disposable SQLite URL and test app key per job. Verify the pinned framework's test DB behavior with an actual isolated test. Remove the unused PostgreSQL service/URL after confirming there is no other consumer.
2. Start from a pinned supported Linux runner image. Record Rust ≥1.99, a supported Node version, system libraries and mirrors. Install the distro equivalents of the [documented system prerequisites](../../DEV_ENV.md), especially WebKitGTK 4.1, GTK 3, Soup 3, tray/AppIndicator, DBus, X11 and build tools. Resolve actual package names on the runner. Full S10+ jobs also need Flatpak development/runtime libraries. Keep the Cargo build-dir override appropriate for CI.
3. Use the committed Cargo/npm locks, clean `npm ci`, and caches keyed by runner image, profiles, compiler and lockfile. No credentials, generated desktop state, production DB, shared user paths or signing keys in caches. Keep framework docs version-matched.
4. Run [Rust and frontend checks](12-testing.md#commands). Compile release assets before native smoke; share the matching manifest and assets explicitly between jobs, never rely on `public/hot`. Fail on denied warnings, mismatched props, failing tests, unexpected external calls or missing required artifacts.
5. Run desktop WebDriver smoke against an isolated temporary user/data directory with WebKitGTK and an isolated display session. Validate real guards and navigation. Xvfb can cover headless app boot and keyboard actions. It cannot close the compatibility matrix. Save sanitized failure artifacts only.
6. Check plan links, affected IDs, evidence status and handoff. A documentation-only change verifies references, example data and trace coverage; it does not certify application behavior.

### Provider and release lanes

| Lane | Trigger and isolation | Output |
|---|---|---|
| Deterministic | Every app change. No public internet dependence after dependency setup. SQLite fakes, isolated files, signed fixtures and controlled clocks. | Format, lint, unit, HTTP, I/O, worker and UI results. |
| Provider integration | Each affected provider before its card passes. Disposable VM images and named isolated mirrors. Never run live package mutations on a developer workstation or shared CI host. | Before/after package DB, verified commits/digests, resource delta, restart and uninstall. |
| Snap extension · after S23 | Only after the [scope decision](15-snap.md#scope-gate). Dedicated disposable OS images with preconfigured snapd and a separate no-daemon regression image. | OS authorization outcomes, exact changes, concurrent ownership, refresh, snapshot restore and unrelated-user evidence. |
| Desktop matrix | Each changed native/UX behavior and each format. Use actual M1–M4 distributions or equivalent physical machines. | Per-cell keyboard, drag, launch, remove and scaling evidence. |
| Maintenance | Scheduled by the project after CI is available: check upstream repository formats, supported releases, directory freshness, image pins and tool-version changes using dedicated lab infrastructure. | Compatibility report and a bounded corrective card, never auto-publish refreshed pins. |
| Candidate | Clean artifacts only. Full tests including restore, privacy, soak and N−1. No untrusted pull-request process has publishing access. | Checksums, SBOM, provenance, matrix, release record and recovery package. |

Provider and matrix work is part of the **current** card's evidence even when CI cannot automate it. Do not mark complete and hope a later nightly run passes. Use dependency and license reports for Rust, npm, native dependencies, distributed assets and guest bases. Check advisories against the resolved versions and record remediation decisions. Document any vendor delta in `crates/laravel-rust-tauri/VENDORED.md` if one becomes necessary.

## Packaging

1. Set the product identifier and stable installed executable path once. Align release versions in `Cargo.toml`, the lockfile and `tauri.conf.json`. Capture build revision, dependency manifests, supported host ABI, profiles and enabled features. Build on the oldest supported compatible ABI or separate host-family builders; do not assume a Debian sid binary runs on all target distros.
2. Generate production CSS/JS and the Vite manifest. Package `public/build/`, required local public assets, `resources/views/` and any compiled profile resources with the binary. The vendored runner uses a loopback server, not a Tauri `frontendDist` directory. Include only runtime files. No `.env`, dev server marker, development tooling, personal state or test fixtures.
3. Resolve Laravel's base directory explicitly **before** framework boot, e.g. an installed launch entry with a validated application resource base per the pinned `configuration.md` and `deployment.md`. Route mutable storage/logs to a writable per-user path through supported configuration. Verify read-only install directories. If the pinned runtime cannot split base/storage as required, use a versioned private runtime resource layout with verified immutable inputs and a separate writable storage directory. Record the selected mechanism; do not depend on current working directory.
4. Install a stable manager `.desktop` entry, icon and launcher executable; ensure `--launch <key>` resolves that stable path. Full distribution packages declare system WebView and Flatpak runtime libraries and graphics integration requirements. Podman is an optional external capability, with versions and disk costs visible. Build a Debian-family reference artifact, then validate native package variants for the advertised Fedora/Arch host channels. Tauri's `targets: all` alone does not provide this assurance.
5. Verify launch from menu, arbitrary directory and offline login without Rust, Node, Vite or source checkout. Test no-tray, first migration, system-theme changes, crash recovery, file picker, real drop, installed launcher after closing the manager, manager upgrade and removal. Verify the candidate does not enable development endpoints or inherit an external dev URL.
6. Publish versioned artifacts with hashes, signatures, build provenance, SBOM, release notes, known limitations, upgrade requirements and tested matrix. Ship the manager separately from packages it can manage: supporting installation of `.rpm`, for example, is not proof an RPM build of the manager itself was tested.

**S22 implementation.** `packaging/build-release.py` stages the stripped `--features flatpak` desktop binary, generated `public/build`, required `public/favicon.ico` and `resources/views`, desktop/icon/AppStream metadata, license, release notes, build-info and CycloneDX SBOM under the immutable `/usr/lib/aio-pac-manager` layout plus `/usr/bin/aio-pac-manager`, then builds the Debian reference package. `packaging/package-rpm.sh` and `packaging/package-arch.sh` consume the same deterministic root tarball in Fedora 43 and Arch builders. `packaging/finalize-release.py` writes provenance, SHA-256 checksums and detached OpenPGP signatures with the candidate rehearsal key; only artifacts actually installed/checked are listed in the candidate matrix.

## Upgrades and recovery

**Schema migration:** hold UI lock, stop new mutations, verify a consistent backup before automatic migrations begin, and persist its schema ID and receipt-inventory checksum. Run forward migrations transactionally. Prefer additive schema changes, read old and new receipt versions during transition, migrate bounded batches with checkpoints, and remove compatibility fields only after proving the prior supported upgrade path. Never edit a published migration, run a fresh rebuild against user data or assume a `down` operation exists.

**Receipt changes:** add a versioned reader before writing a new format. Keep backup bytes and old digest until a staged new receipt, SQL digest and launcher agree. Unknown schema version disables mutation for that copy. A change in catalog or directory schema invalidates only rebuildable data; preserve trust high-water marks and the installed registry.

#### Failed startup / DB restore

1. Stop all manager writers. Preserve the damaged database, relevant SQLite side files, receipts and manager-owned logs in a private recovery area. Do not touch provider storage.
2. Identify the last verified backup compatible with the selected manager build. Validate integrity and metadata in a separate directory. If no trustworthy backup exists, offer read-only receipt discovery and explicit reconciliation; never initialize an empty registry over unknown apps.
3. Compare backed-up installation keys with current manifests, provider inventory and operation labels. New or changed external state is not undone by restoring SQLite. Mark unmatched entries for review, not deletion. Restore with writers stopped and an atomic replacement with a retained copy of displaced state.
4. Start a compatible build, apply only required forward migrations, run reconciliation, verify launch and duplicate prevention for a known app, then reopen writes. Record affected IDs, outcomes and any missing evidence.
5. Target zero loss of a **confirmed, observed** installation identity after a routine crash. For manual restore aim for a usable read-only library within 15 minutes on the documented reference fixture. Measure the rehearsal and record exceptions. A backup is not a remote copy of package bytes or user documents.

**Release rollback:** stop rollout. Reinstall the last signed working binary only when its schema/receipt compatibility is demonstrated. Otherwise roll forward with a fix. A backup restore requires reconciliation above and explicit handling of post-backup installs. Roll back a bad directory by publishing corrected data at a higher sequence. Retire a bad profile for new installs without silently destroying working copies.

### Release and incident runbook

1. **Freeze and verify.** Record `git rev-parse HEAD`, build revision, artifact SHA-256/bytes, signer fingerprint, SBOM and provenance. Verify `sha256sum -c SHA256SUMS` and `gpgv` against the authorized public key. A code change produces a new candidate hash; do not mix evidence across hashes.
2. **Provision the matrix.** Prepare maintained clean images for M1–M4 and supported foreign-family hosts, pinned guest bases/test images with exact digests, fixture branches/files and isolated XDG roots. Record what is present and the exact rebuild command for anything absent; never shrink the matrix to hide an unavailable cell without an explicit owner decision.
3. **Run and record the candidate cells.** Execute R01–R26/E23 and X01–X08 with the commands in [12-testing](12-testing.md#commands) and the scenario definitions. Record per-cell result, environment, command and sanitized log/screenshot reference; reuse prior evidence only for identical artifacts/environments. Required failures block release and are recorded in the ledger with a remediation card or owner decision.
4. **Verify budgets and recovery.** Run X05 (cold/warm launches, fresh-session idle series, loaded-catalog search, 50-cycle per-adapter soak with sentinel/orphan/residual-structure and PSS checks), X06 migration/restore/reconciliation and redacted support diagnostics. Record raw sample counts/medians/p95, disk/user-data retention and stop triggers.
5. **Second-operator handoff.** An operator who did not author the candidate starts from `AGENTS.md` and `AGENT_CONTEXT.md`, verifies the frozen hashes and reproduces the handoff/runbook without rereading the full plan. Record the operator identity (disclosing automated sessions), faults found, fixes and repeat result.
6. **Owner release inputs.** The release owner supplies the authorized distribution channel(s), supported CPU/distro/desktop/toolkit/profile host matrix, production signing key/fingerprint/custody/rotation and verification root, named release owner and support owner/contact, pilot scope/results, and decisions for any open waiver/ceiling (X07, D14/D15). Candidate rehearsal keys or builder assumptions are not production authorization.
7. **Go/no-go and publication.** Record the completed [release record](#release-record-template). Publish only the frozen verified artifacts through the authorized channel with checksums, signatures, provenance, SBOM, release notes, known limitations, tested matrix, upgrade requirements, support contact and rollback/forward-repair instructions. Stop rollout on any severity 1/2 regression.
8. **Incident and recovery drill.** Follow [failed startup/restore](#failed-startup--db-restore) and [release rollback](#upgrades-and-recovery): stop writers, preserve damaged/backup state, classify severity, reproduce in a disposable fixture, repair or roll forward, reconcile external app state without deleting unmatched copies, record affected IDs and restart rollback if the same failure recurs. Never distribute a replacement hash as if it were the tested candidate.

### Production signing (CI, D38)

The operational guide is [docs/RELEASING.md](../RELEASING.md). The production channel is **GitHub Releases** for `github.com/ksumesh431/linux_aio_pac_manager`. Signing is **CI-only** and uses the tag-only [release workflow](../../.github/workflows/release.yml). The owner added the three environment secrets on 2026-12-15; the first production workflow run is pending.

1. **Create the key offline.** On a trusted machine, generate a dedicated release key (do not reuse the candidate rehearsal key or the S18 directory key), export the private key, public key and a revocation certificate, and keep offline backups. Publish the public key and full fingerprint in the repository and release notes.
2. **Protect the workflow.** Create a GitHub Environment named `release` with required reviewers (the release owner), and add `RELEASE_GPG_PRIVATE_KEY`, `RELEASE_GPG_PASSPHRASE` and `RELEASE_GPG_KEY_ID` as environment secrets. Protect the release tags and `main`; the workflow runs only on `v*` tags, never on pull requests; manual dispatch was deliberately removed. Pin third-party actions and keep the signing job minimal.
3. **Sign the tested artifact.** The workflow builds from the tagged commit, packages the `.deb`, RPM and Arch artifacts, then signs the exact files with `packaging/finalize-release.py`. It verifies `SHA256SUMS` and every detached signature before publishing. A code change produces a new tag and a new release; never replace an artifact under an existing tag.
4. **Publish.** `gh release create` uploads the packages, SBOM, provenance, release notes, `SHA256SUMS`, public key and signatures to GitHub Releases. Users verify the checksums and signatures against the published public key.
5. **Rotate and revoke.** Publish the next public key in a signed release before switching the signing key; accept either key during the documented overlap. If a key is compromised, revoke it, publish a security notice, re-sign the affected release with the new key and keep the old artifacts for audit. Never lower a sequence or silently replace a hash.

**Caveat:** a GitHub Actions secret is storage plus a protected workflow, not hardware custody. The private key is decrypted in the runner while signing. For stronger custody, switch to offline signing on a trusted machine and upload the signed files to the same GitHub Release. Do not describe CI signing as hardware-backed custody.

## Risk register

Review at each relevant card. `H/M/L` are initial qualitative likelihood and impact, not observed rates.

| Risk | Likelihood / impact | Owner and early signal | Mitigation / stop condition |
|---|---|---|---|
| Confusing common directory with relocated native bytes | M/H | Product, Q2 unresolved | Demonstrate Show in folder for three providers; reject unsupported physical relocation expectations before coding that path. |
| GTK WebView integration differs on KWin, X11 or Wayland | H/H | Desktop, missing/duplicate native drop or wrong backend | Native window event proof at S04; X01 per adapter. Picker is recovery, not a drag pass. |
| Guest cannot run a real desktop workload | M/H | Runtime, missing portals or unbounded grants | S11 proof before further profiles. Restrict published support to proven workload and amend design if needed. |
| Distro archive mistaken for portable app | M/H | Intake, same suffix or a late marker | Require [E07.a](13-scenarios.md#e07a) before catalog work and repeat on each new tar-based provider. Fail closed on ambiguous metadata. |
| Snap cannot preserve ownership or data across system-wide changes | H/H | Product/runtime, Q11 unresolved or native generation proof missing | Block S24–S26 until [E24](13-scenarios.md#e24) proves the entire approved scope. Never count a detected file as support. |
| Storage/idle cost exceeds lightweight goal | H/M | Performance, increasing PSS or layers | Lazy optional providers, deduplicated bases, measured per-app delta, X05. Stop on unexplained growth. |
| Provider metadata or upstream tool changes | H/H | Adapter maintainer, contract fixture mismatch | Pin versions, test supported ranges and fail closed. Publish a revised profile after evidence. |
| Untrusted files or build inputs affect user state | M/H | Runtime, changed external sentinel | Bounded non-executing preview and isolated build. Any unexplained host mutation blocks release. |
| Interrupted transaction leads to duplicate or false ownership | M/H | Storage, orphaned ref/image or mismatched receipt | Durable checkpoint, ownership read-back and crash matrix. No blind retry. |
| Directory publisher unavailable or key changes | M/H | Release owner, expiry or invalid envelope | Last-good browse, disabled stale Add, rotation drill, separate native verification. |
| False app match or misleading fastest choice | M/H | Catalog, mismatched provider identity | Reviewed registry, deterministic vectors, no automatic recipes and no fallback after confirmation. |
| Artifact works only in checkout | M/H | Packaging, missing view/manifest or write errors | Clean VM native install and arbitrary-CWD boot at S22. |
| Low-context agent implements multiple incomplete features | M/H | Maintainer, missing previous evidence | Enforced single-card handoff, bounded read list and X08. |

## Release decision and support

- **Severity 1:** data loss, unintended host mutation, execution during preview, wrong package installed or trust boundary failure. Stop distribution, preserve evidence, disable affected action through a reviewed fix and verify a recovery procedure.
- **Severity 2:** required desktop/provider journey broken, app fails startup, persistent unreconciled state, serious regression or loss of accessibility to a required action. Block affected release, isolate a minimal fixture and add a regression test.
- **Severity 3:** recoverable noncritical issue outside a required acceptance. Record owner, workaround and fix target. A failed required acceptance stays blocking regardless of severity.
- **Per-user release gate (S23):** R01–R26 mapped to current candidate evidence, including E07.a, E17.a and E17.b. All required cells pass; budgets, ownership, backup/restore and new-user install verified; no open severity 1/2; release and support owners recorded. Start with internal fixture users, then opted-in pilot machines, then general availability. Advance only after the same artifact hash passes, not after rebuilding an untested candidate.
- **Snap extension gate (S26):** repeat packaging, upgrade and release checks on the new artifact for R01–R27. Require the Q11 decision, E24–E26, real desktop and data restore results, working per-user providers with snapd absent and an explicit supported-host table. A blocked extension confers no Snap claim on the S23 artifact.
- **Interim release gate (S27.b `v0.1.1`, S29.b `v0.2.0`):** ship only finished cards. Prove upgrade from every published version with real receipts, one lifecycle run per officially supported format, and the affected E and X cases on the exact candidate. The release notes name what was not re-run. The owner gives go/no-go, and **Required reviewers** must be enabled on the `release` environment before tagging.
- **Phase 2 gate (S36):** repeat signed native packaging on one candidate with CLI and Open With installed. Prove R28–R35 and earlier advertised workflows with E27–E36, including each lettered case except the deferred E30.d–E30.f, and X01–X08. Record N−1/legacy receipt evidence, installed-copy isolation, manual/automatic/provider-managed support by format, advisory publisher/coverage/expiry maintenance, CLI schema/exit compatibility and file-manager association results. Rehearse restore/roll-forward with actual old and new provider state; a DB restore does not roll back app bytes. If Snap is shipped on this candidate, include Q11 and Snap compatibility/upgrade/restore evidence.
- **Incident triage:** get version, OS/session, provider version, operation reference and sanitized last phase. Reproduce from a disposable fixture. Classify before proposing recovery. Never ask for raw application keys, user home archives, complete DB dumps or unredacted launch URLs. Write an incident note with observable impact, timeline, repair evidence and a prevention card.
- **Maintenance:** review stale profile releases, package-manager compatibility, certificate/verification roots and popular presets on a regular release cadence. Re-test oldest supported Xorg and current Wayland combinations after WebView/runtime changes. Remove an advertised configuration only through an explicit product decision and a migration/support note.

### Release record template

```text
Version / revision / artifact SHA-256 / signer / channel / date:
Host packages and supported CPU, distro, desktop, toolkit and profile versions:
Build toolchain, lockfiles, SBOM and provenance references:
E00–E23 including E07.a, E17.a, E17.b; X01–X08 evidence by candidate and environment:
For a Snap candidate: Q11 decision, E24–E26, supported snapd range and retention proof:
For an interim release: cards shipped, affected cells re-run, cells not re-run, upgrade sources tested:
For a Phase 2 candidate: E27–E36 incl. suffixes except deferred E30.d–E30.f, update support and policy, advisory coverage/owner, CLI schema and packaged Open With evidence:
Performance vs B0 and previous release; disk cost of each provider:
Schema + receipt versions, oldest supported upgrade, recovery rehearsal:
Open issues and mitigations; stop/rollback triggers and responsible owner:
Release decision, pilot result, support contact and next review:
```
