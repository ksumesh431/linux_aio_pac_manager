# AIO PAC Manager · implementation plan

**Status: proposed design based on [project_requirements.md](../../project_requirements.md), with the [Phase 2 additions](#phase-2) planned on 2026-12-15 and reordered on 2026-12-27.** This is a build sequence and acceptance contract. Check [AGENT_CONTEXT.md](../../AGENT_CONTEXT.md) for what actually exists and [evidence.md](evidence.md) for what passed.

The product is a lightweight, per-user Linux application. Drop a package on **Applications** or find it by name, see what will be installed and where, then launch or remove it from the same library. A Fedora, Ubuntu or Arch program can run on another distribution without mixing those distributions' package databases. Opening a catalog or inspecting a file never installs it.

**Start with [S00](work/01-foundation.md#s00).** Finish one card, including its failure cases and desktop checks, before starting the next. The first complete user journey is AppImage in S05. Each later format must pass that same journey, including removal, when it is added.

## How to use this plan

For a new coding session, read the root handoff, the product brief, **one** `## Snn` section, and the specific subsections it links. Each `E` number matches its work card. `X` cases are shared cross-cutting tests. Follow the [common gate](12-testing.md#card-gate) and [handoff form](evidence.md#record-template). Use heading search or the links; the rest is reference material. Do not load the entire plan into every session.

From the project root, these optional read-only commands extract just one card and one scenario for a small context window. Replace both IDs with the current pair, including any suffix (e.g. `S17.a` and `E17.a`). For S12–S17.b also read the [shared adapter steps](work/03-distros.md#common-adapter-checklist).

```sh
awk -v id=S00 'FNR==1 {show=0} /^## / {show=($2==id)} show' docs/plan/work/*.md
awk -v id=E00 '/^## / {show=($2==id)} show' docs/plan/13-scenarios.md
```

| Need | Authoritative document |
|---|---|
| What counts as satisfying the original brief? | [01 · requirements, scope, traceability and decisions to confirm](01-requirements.md) |
| Why these components? Where does code belong? | [02 · high-level design, runtime boundaries, diagrams and decisions](02-architecture.md) |
| What persists, in which path, with what constraints? | [03 · SQLite, identities, receipts, ownership and migration](03-storage.md) |
| What happens on a double-click, failure, cancel or restart? | [04 · operation protocol, execution and recovery](04-operations.md) |
| What should the user see, hear and be able to do? | [05 · screens, gestures, states and accessibility](05-experience.md) |
| Which route, data shape, event or error should be used? | [06 · interface contracts and native bridge](06-contracts.md) |
| How do dropped files, portable apps and Flatpak work? | [07 · intake, format recognition and local adapters](07-intake.md) · [portable vs package archives](07-intake.md#archive-dispatch) |
| How do foreign packages and AUR run? | [08 · APX-like runtime, distro profiles and builds](08-subsystems.md) · [Void XBPS](08-subsystems.md#void-xbps) · [Slackware](08-subsystems.md#slackware) |
| How does a source become usable and stay fresh? | [09 · repository lifecycle, sync and signed popular directory](09-repositories.md) |
| How do grouping, icons, search and default selection work? | [10 · catalog algorithms and worked vectors](10-discovery.md) |
| Which inputs or operations must be rejected? | [11 · validation rules, trust, limits and failure codes](11-validation.md) |
| What must be tested and measured? | [12 · test strategy, fixtures, environments and budgets](12-testing.md) · [13 · executable acceptance scenarios](13-scenarios.md) |
| How does a change ship and how is it repaired? | [14 · change control, CI, release, incident and support procedures](14-delivery.md) |
| How could Snap work with a system daemon? | [15 · Snap scope decision, assertions, transactions and recovery](15-snap.md) |
| How does only the intended installed copy update? | [16 · availability, manual replacement, provider rules and opt-in automation](16-updates.md) |
| Where do CVEs, EOL, deprecation and known-bad notices come from? | [17 · advisory provenance, exact matching and update policy](17-advisories.md) |
| How do users automate from a terminal? | [18 · CLI commands, shared lifecycle, JSON and exit codes](18-cli.md) |
| How exactly is the next card built, step by step? | [Implementation guides](guides/README.md) |
| What happens when a package is opened from a file manager? | [19 · Open With registration, native activation and errors](19-open-with.md) |

## Delivery order

The preceding row in the selected track is a hard prerequisite. Insert a corrective sub-card under the current number for a failed gate; do not skip it. Each card gives a limited read set, change locations, ordered work, checks and a stopping condition. A row describes a deliverable, not a claim of completion.

Read S00–S23 in table order. Lettered cards have their own gates and preserve the original IDs. S07.a separates portable bundles from future guest packages **before** catalog intake. The two guest installers follow Alpine. S23 certifies the per-user release. The optional [Snap extension](15-snap.md#scope-gate) still follows S23 and keeps its own scope and real `snapd` gates; see the track selection below.

**Owner decision 2026-12-15:** S18 (Popular directory) is deferred to the final card after S36. S19–S23 proceed with manually configured sources. R18 is excluded from the current and Phase 2 release scopes until S18 is implemented; S23 and S36 must record that deferral rather than claim R18. When S18 resumes, the project owner will be the publisher (Option 1).

| Card | Demonstrable result | Acceptance |
|---|---|---|
| [S00](work/01-foundation.md#s00) | Reproducible SQLite and Linux desktop baseline | [E00](13-scenarios.md#e00) |
| [S01](work/01-foundation.md#s01) | Offline shell and desktop-only capability boundary | [E01](13-scenarios.md#e01) |
| [S02](work/01-foundation.md#s02) | Consistent per-user library, lock and migration safety | [E02](13-scenarios.md#e02) |
| [S03](work/01-foundation.md#s03) | Journaled review, progress, cancellation and restart | [E03](13-scenarios.md#e03) |
| [S04](work/01-foundation.md#s04) | Native drop and file picker reach the same safe inspection | [E04](13-scenarios.md#e04) |
| [S05](work/02-library.md#s05) | AppImage: drop → install → launch → remove | [E05](13-scenarios.md#e05) |
| [S06](work/02-library.md#s06) | Simple removal gesture, conflict and repair UX | [E06](13-scenarios.md#e06) |
| [S07](work/02-library.md#s07) | Portable tar application lifecycle | [E07](13-scenarios.md#e07) |
| [S07.a](work/02-library.md#s07a) | Portable `.tgz`/`.txz` aliases and unambiguous XBPS/Slackware routing | [E07.a](13-scenarios.md#e07a) |
| [S08](work/02-library.md#s08) | Add, edit, disable and remove a typed repository | [E08](13-scenarios.md#e08) |
| [S09](work/02-library.md#s09) | Refresh a verified portable catalog; explicitly install an offer | [E09](13-scenarios.md#e09) |
| [S10](work/02-library.md#s10) | Per-user Flatpak remotes, references and bundles | [E10](13-scenarios.md#e10) |
| [S11](work/03-distros.md#s11) | Rootless managed Linux runtime, verified GTK/Qt test app | [E11](13-scenarios.md#e11) |
| [S12](work/03-distros.md#s12) | Debian APT and local `.deb` | [E12](13-scenarios.md#e12) |
| [S13](work/03-distros.md#s13) | Ubuntu APT and explicit target selection | [E13](13-scenarios.md#e13) |
| [S14](work/03-distros.md#s14) | Fedora DNF5 and local `.rpm` | [E14](13-scenarios.md#e14) |
| [S15](work/03-distros.md#s15) | Arch repositories and pacman binaries | [E15](13-scenarios.md#e15) |
| [S16](work/03-distros.md#s16) | AUR search, reviewed recipe drop, build and install | [E16](13-scenarios.md#e16) |
| [S17](work/03-distros.md#s17) | Another package family: Alpine `apk` | [E17](13-scenarios.md#e17) |
| [S17.a](work/03-distros.md#s17a) | Void Linux: signed XBPS repositories and local `.xbps` | [E17.a](13-scenarios.md#e17a) |
| [S17.b](work/03-distros.md#s17b) | Slackware: verified release tree and pkgtools `.tgz` / `.txz` | [E17.b](13-scenarios.md#e17b) |
| [S19](work/04-completion.md#s19) | Group proven equivalents and toggle sources | [E19](13-scenarios.md#e19) |
| [S20](work/04-completion.md#s20) | Fast, local fuzzy search with icons | [E20](13-scenarios.md#e20) |
| [S21](work/04-completion.md#s21) | Default Install chooses using current network measurements | [E21](13-scenarios.md#e21) |
| [S22](work/04-completion.md#s22) | Installable release artifact, upgrade and recovery rehearsal | [E22](13-scenarios.md#e22) |
| [S23](work/04-completion.md#s23) | Per-user release: full desktop certification and support handoff | [E23](13-scenarios.md#e23) |
| [S24](work/05-snap.md#s24) | Snap scope decision and real system `snapd` feasibility proof | [E24](13-scenarios.md#e24) |
| [S25](work/05-snap.md#s25) | Asserted local `.snap`: inspect, install, launch, remove and recover | [E25](13-scenarios.md#e25) |
| [S26](work/05-snap.md#s26) | Public Snap Store offers, explicit selection and extension release checks | [E26](13-scenarios.md#e26) |

## Phase 2

**Entry gate: verified S23.** S19–S23 keep their existing order and release scope; S18 is deferred to after S36 by the owner decision above. R18 is therefore not in the Phase 2 release scope until the deferred S18 card passes. Phase 2 does not start during the current card or revise evidence from a prior card.

At S23 handoff record one next track in the ledger and root context. Proposed default: if Q11 is open or Snap is deferred, start **S27** after verified S23 and keep S24–S26 dormant. If the owner schedules Snap first, do **S24 → S25 → S26**, then **S27**; S24 retains Q11 and its feasibility gate. An active blocked card stays active until fixed or the owner explicitly changes the plan and records the blocker and disposition. Keep only one track active. If Snap ships before Phase 2, preserve its proved system scope and report its update status as provider-managed; if Snap ships later, rerun relevant Phase 2 compatibility checks before shipping it.

**Owner decisions 2026-12-27 ([D41–D46](02-architecture.md#decision-record)):** follow the table below from top to bottom; card numbers are no longer in numeric order. S27 is closed first, then apps updated outside the manager are fixed and released as `v0.1.1`. `installations.rs` is split before new update code is added. Flatpak is the first real updater, then portable, then host packages, released as `v0.2.0`. Open With and the basic CLI come before guest updates, advisories and automatic updates. The Alpine, Void and Slackware update cards (S30.d–S30.f) are deferred until after S36 and are outside the Phase 2 release scope.

Phase 2 cards use [R28–R35](01-requirements.md#phase-2-traceability). The same `awk` commands above work for a lettered card such as `S30.e` / `E30.e`.

| Card | Demonstrable result | Acceptance |
|---|---|---|
| [S27](work/06-updates.md#s27) | Read-only update availability on exact installed copies | [E27](13-scenarios.md#e27) |
| [S27.a](work/06-updates.md#s27a) | Host packages and Flatpaks changed outside the manager always have a working next step | [E27.a](13-scenarios.md#e27a) |
| [S27.d](work/06-updates.md#s27d) | The same for AppImage, archive and guest apps, and for damaged records | [E27.d](13-scenarios.md#e27d) |
| [S27.b](work/06-updates.md#s27b) | Maintenance release `v0.1.1` | [E27.b](13-scenarios.md#e27b) |
| [S27.c](work/06-updates.md#s27c) | `installations.rs` split by provider with no behavior change | [E27.c](13-scenarios.md#e27c) |
| [S28.a](work/06-updates.md#s28a) | Shared update operation, review and recovery, with no provider enabled | [E28.a](13-scenarios.md#e28a) |
| [S29](work/06-updates.md#s29) | Exact user Flatpak ref/commit update with unrelated copies preserved | [E29](13-scenarios.md#e29) |
| [S28.b](work/06-updates.md#s28b) | Reviewed AppImage and tar updates with stable identity and recovery | [E28.b](13-scenarios.md#e28b) |
| [S29.a](work/06-updates.md#s29a) | Host packages shown as system-managed; a newer local file updates the same entry | [E29.a](13-scenarios.md#e29a) |
| [S29.b](work/06-updates.md#s29b) | Release `v0.2.0` with Flatpak, portable and host package updates | [E29.b](13-scenarios.md#e29b) |
| [S35](work/07-terminal-intake.md#s35) | File-manager Open With into the shared package preview | [E35](13-scenarios.md#e35) |
| [S34](work/07-terminal-intake.md#s34) | Headless read-only CLI and versioned machine output | [E34](13-scenarios.md#e34) |
| [S34.a](work/07-terminal-intake.md#s34a) | CLI plans, confirmation, package lifecycle and recovery | [E34.a](13-scenarios.md#e34a) |
| [S30](work/06-updates.md#s30) | Guest update design revised for persistent containers, then Debian updates | [E30](13-scenarios.md#e30) |
| [S30.a](work/06-updates.md#s30a) | Ubuntu APT updates isolated from Debian | [E30.a](13-scenarios.md#e30a) |
| [S30.b](work/06-updates.md#s30b) | Fedora DNF5/RPM updates for the pinned NEVRA | [E30.b](13-scenarios.md#e30b) |
| [S30.c](work/06-updates.md#s30c) | Coherent signed Arch/pacman binary updates | [E30.c](13-scenarios.md#e30c) |
| [S31](work/06-updates.md#s31) | Reviewed AUR updates with fresh graph and split-output proof | [E31](13-scenarios.md#e31) |
| [S32](work/06-updates.md#s32) | Attributable CVE, EOL, deprecation and known-bad metadata | [E32](13-scenarios.md#e32) |
| [S33](work/06-updates.md#s33) | Saved, opt-in automatic policy for each eligible installed copy | [E33](13-scenarios.md#e33) |
| [S34.b](work/07-terminal-intake.md#s34b) | CLI source/update/advisory parity and one-shot maintenance | [E34.b](13-scenarios.md#e34b) |
| [S36](work/07-terminal-intake.md#s36) | Signed Phase 2 candidate, compatibility matrix and upgrade proof | [E36](13-scenarios.md#e36) |
| [S30.d](work/06-updates.md#s30d) | **Deferred, outside Phase 2 scope:** Alpine `apk` updates in a matching musl profile | [E30.d](13-scenarios.md#e30d) |
| [S30.e](work/06-updates.md#s30e) | **Deferred, outside Phase 2 scope:** Void XBPS updates with exact native revision and signed artifacts | [E30.e](13-scenarios.md#e30e) |
| [S30.f](work/06-updates.md#s30f) | **Deferred, outside Phase 2 scope:** Slackware pkgtools updates with exact release/tree/build tuple | [E30.f](13-scenarios.md#e30f) |
| [S18](work/04-completion.md#s18) | **Deferred final card:** fresh, signed, editable one-click popular repositories | [E18](13-scenarios.md#e18) |

## Coding-agent prompt

Copy this with the active ID. The same prompt works after a session interruption.

```text
Implement only S__ in docs/plan. Read AGENTS.md, AGENT_CONTEXT.md,
project_requirements.md, the matching card, its guide in docs/plan/guides,
its linked sections and E__. If the card has a guide, follow it step by step.
If the guide table says "Guide needed", stop: write the guide first.
Check previous gate evidence and actual files before making changes. Use the
installed version's docs and project skills. State the first unchecked step.
Keep the existing stack. Follow the exact invariants, names, failure cases and
acceptance tests; add only the subset of the design required for this card.
If an assumption fails, stop at that boundary, record the blocker and the
smallest reproducible observation. Do not fabricate support or a passing check.
Run the card gate. Update the living context at each material change, and append
an evidence record before handoff. Report changed files, passing and outstanding
checks, and the next single action. Do not implement the following card.
```

## Rules for resolving uncertainty

1. The brief defines the product. New explicit product decisions can change it; record the change and update traceability. The plan's proposed defaults are not user approvals.
2. The checked-out source, lockfiles, installed framework documentation and measured provider behavior decide what APIs actually exist. Examples here are data contracts or pseudocode, not paste-ready framework calls.
3. Preserve the three invariants even in a prototype: a browser cannot manage the machine; a preview cannot install; removal can affect only a verified, manager-owned installation. A failed invariant blocks the card.
4. New scope gets a requirement ID, a design delta, a work card and observable test evidence. The active card stays small. Use [delivery controls](14-delivery.md#change-control) for conflicts and changes.
5. A decision that changes how apps are installed, stored, launched, updated or removed is not finished until every later card that relied on the old behavior is fixed or marked **Revise before use**.
