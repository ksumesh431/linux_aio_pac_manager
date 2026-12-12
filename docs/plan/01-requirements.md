# 01 · Requirements and acceptance baseline

[Plan](README.md) · [Original brief](../../project_requirements.md) · [Acceptance cases](13-scenarios.md)

## Product outcome

Someone on a Linux desktop should be able to install a graphical application without knowing the host distribution's package commands. They should be able to tell where an app came from, open it from the desktop, find its managed files, and remove that exact copy without deleting documents or breaking another app. Power users can inspect sources, choose one explicitly, and maintain their own repositories.

Three journeys define successful delivery:

1. **Local file:** drag an Ubuntu package from Dolphin on a Fedora host → see Ubuntu as the target and the required download → install → open it from the desktop → restart the manager → uninstall it. Host RPM state and original file are unchanged.
2. **Discovery:** type a misspelled app name → see a single result with its icon → show two equivalent sources → use **Install** → see the selected source and why → change the choice or proceed. A second run on a different network may pick the other eligible source.
3. **Source management:** refresh popular repositories → add a verified preset with one click → edit or disable it → use the previous catalog while offline → refresh again. A feed update cannot overwrite the user's edits.

## Traceability

Line numbers refer to the 31-line brief at `44f39cf`. **M** = explicit must or stated product capability; **S** = wording says “should”, still included in acceptance; **P** = mandatory process constraint. **Extension** refers to the 2026-12-12 request for Void XBPS, Snap and `.tgz`/`.txz`. A test ID is a plan for proof, not a pass. Each format also inherits R14–R16. Every UI change inherits R01–R05. Every card inherits R22–R24.

| ID | Brief | Observable acceptance criterion | Primary cards | Proof |
|---|---|---|---|---|
| R01 | 2 M | Runs under GNOME/Mutter with Nautilus drop, picker, launcher and removal; usable without a tray extension. | S01, S04, S23 | E01, E04, X01 |
| R02 | 3 M | Same workflows under Plasma/KWin with Dolphin, including focus restoration and scaling. | S01, S04, S23 | E01, E04, X01 |
| R03 | 4 M | GTK and Qt clients can supply files and installed GTK and Qt applications can present usable windows on both desktops. | S04, S11, S23 | E04, E11, X01 |
| R04 | 5 M | Same critical actions work on native Xorg and current native Wayland; test an X11-only app through XWayland separately. | S01, S11, S23 | X01, E23 |
| R05 | 7 M | Modern, responsive, keyboard-operable layout at the existing minimum size; local icons, system theme, no network dependency for the shell. | S01, S06, S20 | E01, X05, X07 |
| R06 | 10 M | User Flatpak remote offer, `.flatpakref` and `.flatpak` install with correct ref/branch/runtime; remove only the managed user ref. | S10 | E10, X03 |
| R07 | 11 M | Inspect AppImage as data, copy and register it, launch it explicitly, remove it and retain the original. | S05 | E05, E06 |
| R08 | 12 M | Install local DEB and signed repository apps with a compatible Debian or Ubuntu profile, including on a non-DEB host. | S11–S13 | E12, E13 |
| R09 | 12 M | Install a local RPM and a Fedora repository app inside a matching profile on a non-RPM host. | S14 | E14 |
| R10 | 12 M | Recognize pacman `.pkg.tar.*` ahead of generic tar and resolve an Arch repository package in an Arch profile. | S15 | E15 |
| R11 | 12 M | Search AUR, review a pinned recipe including related files, build it in a disposable guest and install the selected result. Accept a dropped AUR snapshot. | S16 | E16, X02 |
| R12 | 12 M | Demonstrate APX-like use of different package managers on one host and support additional families, not just a nominal plugin API. | S11, S17–S17.b | E11, E17–E17.b, E23 |
| R13 | 13 M + extension | Install a prebuilt tar application, select a valid entry point if ambiguous, and explain why a source-only archive cannot be installed. Distinguish portable `.tgz`/`.txz` from distro packages. | S07, S07.a | E07, E07.a, X02 |
| R14 | 16 S | Every supported local format works by drag to Applications and keyboard-equivalent picker. Repository-only offers can be dragged in-app. Dropping never runs code. | S04, each provider, S19 | E04, each provider case, X01, X07 |
| R15 | 18 M | Every managed install has one predictable directory, a launch entry, a receipt and an accurate backend locator accessible from the library. | S02, S05, each provider | E02, E05, X03 |
| R16 | 20 M | Built-in Remove button and drag-to-remove target, clear impact, cancel, safe cleanup and useful recovery on partial failure. | S05, S06, each provider | E06, X03, X07 |
| R17 | 23 M | Add, inspect, refresh, edit, enable, disable and retire supported custom sources, including Arch, AUR, Fedora and Ubuntu. Changes have a target and cannot rewrite other managers' sources. | S08–S17.b, S26 | E08, E10, E12–E17.b, E26 |
| R18 | 23 M | Latest verified web directory with freshness, one-action add for ready presets, editing, deduplication and last-known-good behavior. | S18 | E18, X04 |
| R19 | 25 M | Search by name, ID, alias or typo; stable local ordering, icons, fallback, loading, empty and stale states. | S09, S20 | E09, E20, X05 |
| R20 | 25 M | Toggle sources without losing query/position. Show provider, repo, version, target and suitability. Explicit selections stay pinned. | S19 | E19, E21 |
| R21 | 25 M | Default Install uses current network observations for equivalent eligible offers. Explain fallback, ties and offline behavior. Revalidate the exact choice at commit. | S21 | E21, X04 |
| R22 | 27 P | One active card. Its functional, negative, integration and applicable native checks pass with linked evidence before the next starts. | All | X08, ledger |
| R23 | 29–30 P | A new session finds decisions, current progress, blocked checks and the next precise action from an automatically referenced context file. | All | X08, root handoff |
| R24 | 7, 31 M | Budget for startup, memory, idle work, package/catalog storage and search. Justify new runtime dependencies with before/after evidence. | S00, all, S23 | X05, E23 |
| R25 | Extension · 12 | Drop a Void `.xbps` or choose a signed XBPS offer on a non-Void host. Run the exact reviewed revision in a matching Void guest and remove only its image. | S07.a, S17.a | E07.a, E17.a, E23 |
| R26 | Extension · 12–13 | Install Slackware `.tgz` and `.txz` desktop packages from files and a verified tree. Run package scripts only in the confirmed Slackware guest. Preserve ordinary portable bundles. | S07.a, S17.b | E07.a, E17.b, E23 |
| R27 | Extension · after S23 | Inspect an asserted local `.snap` or explicitly select a Snap Store revision, disclose system scope, install through an authorized existing `snapd`, launch and safely remove only the proved installation with recoverable data. Subject to Q11. | S24–S26 | E24–E26, X01–X08 |

## Scope by artifact

The first release through S23 covers R01–R26 with the providers below. Later references to S24–S26 extend those checks to Snap only. Local and published paths end in the same installer. All offer rows support **Install from this source** and in-app drag once the catalog is present.

| Family | File-manager drop / Open | Published source | Identity checked after install |
|---|---|---|---|
| AppImage | Type 2 ELF; recognized Type 1 with a tested compatible runtime | Signed portable index | Staged SHA-256 and installed executable digest |
| Portable tar | `.tar`, `.tar.gz`/`.tgz`, `.tar.xz`/`.txz`, `.tar.zst`, `.tar.bz2` with prebuilt application and no [reserved package markers](07-intake.md#archive-dispatch) | Signed portable index | Tree inventory digest + relative executable |
| Flatpak | `.flatpak` bundle, `.flatpakref` reference; `.flatpakrepo` starts source review | Enabled user remote | User scope + full app ref + commit + origin |
| Debian / Ubuntu | `.deb`, explicit release target when ambiguous | APT, distribution-specific suites and components | Profile + package + version + Debian architecture + image ID |
| Fedora | Binary `.rpm` | DNF5/RPM repository | Profile + NEVRA (name, epoch, version, release, architecture) + image ID |
| Arch | `.pkg.tar.zst`, `.pkg.tar.xz`, `.pkg.tar.gz` | pacman sync database | Profile + package + full version + architecture + image ID |
| AUR | Official-style package-base `.tar.gz` snapshot with `.SRCINFO` and `PKGBUILD` | AUR metadata and pinned source snapshot | Recipe digest + selected output + Arch installed identity |
| Alpine | Alpine Linux `.apk`, explicitly distinguish Android archives | `apk` repository | Alpine profile + package + version + architecture + image ID |
| Void Linux · XBPS | Binary `.xbps`, initially x86-64 glibc | Signed Void repository for the selected ABI | Void profile + full `pkgver` including revision + native architecture + image ID |
| Slackware · pkgtools | Binary `.tgz` (gzip) or `.txz` (xz) with validated package metadata and layout | Verified Slackware release tree | Profile + name + version + architecture + build tag + image ID |

Compatibility is measured for the manager and representative supported apps. A package needing a kernel module, system service, unsupported device, architecture, GUI capability or arbitrary build environment has an explicit **unsupported** result. It cannot silently fall back to changing the host. Published scope lists the tested releases, formats, GUI features and exceptions.

### Planned Snap extension

| Family | File-manager drop / Open | Published source | Identity checked after install |
|---|---|---|---|
| Snap · [scope gate](15-snap.md#scope-gate) | Strict desktop `.snap` with matching trusted assertions, including an explicitly selected `.assert` companion | Public Snap Store, reviewed `latest/stable` subset, explicit selection only | System instance + snap ID + revision + assertion digest + proved install generation + app entry |

R27 is scheduled separately because `snapd` changes the machine for all users. S24 must resolve Q11 and prove the lifecycle in a disposable lab before the product can offer it. Recognition, a link to an external store or a disabled button cannot satisfy R27.

## Decision checkpoints

The brief leaves these choices open. Defaults make work reproducible; they are proposals, not facts about what the owner agreed to. Record a changed interpretation before dependent code. Where an external input is required, a fixture can finish test development but cannot pass the real gate.

| ID / first dependent step | Proposed interpretation and rationale | Resolution if wrong or missing |
|---|---|---|
| Q1 · S01 | Linux desktop, one OS user, initially x86-64. GTK/Qt compatibility means interoperability, not maintaining two widget implementations. | Record supported CPU/desktop versions at S00. Add a matrix row and fixtures before advertising another architecture. |
| Q2 · S02 | “Consistent path” = one real managed directory per install, including for Flatpak and guest apps. Payloads whose layout is managed upstream stay in their native stores. | If all bytes must physically live in one tree, revisit Flatpak installations and OCI storage design first. Do not relocate them with symlinks or mislabel their locations. |
| Q3 · S05 | Scope covers installations initiated by this manager. Detect pre-existing installs but do not adopt/remove them. Preserve documents and settings by default. | Add separate adoption, update, data-purge or system-wide work only with defined ownership and recovery rules. |
| Q4 · S07 | Tar means runnable binary bundles, not arbitrary source build instructions. AUR is the explicit reviewed build exception. | New archive conventions require an entry-point contract and hostile-input fixtures. |
| Q5 · S10 | Full distribution builds use the system Flatpak library; a developer build can omit this adapter. Standard user installation, never system scope. | Prove the Rust/GLib binding and packaging combination with the locked GTK stack. If incompatible, record a revised adapter decision before coding an alternative. |
| Q6 · S11 | APX is a behavioral reference. Use optional rootless Podman directly, isolating each app's changes and sharing base layers. No host-native or administrator path. | Validate disk cost and real Wayland/X11 launch. If an actual APX dependency, shared subsystems or native host mutations are required, revise D05 and repeat affected tests. |
| Q7 · S12–S17.b | Debian, Ubuntu, Fedora, Arch, Alpine, Void and Slackware are distinct targets. Start Void with glibc and Slackware with one stable x86-64 release. | Pin release or rolling snapshot, ABI, image digest, signing policy and package-manager version for each target. Add the next profile using the [extension checklist](08-subsystems.md#add-a-family). |
| Q8 · S18 | “Popular” is a maintained web list, not executable recipes scraped from arbitrary pages. An owner must supply a production HTTPS location, publisher, public verification root and freshness/rotation procedure. | Use local signed fixtures until these exist. S18 remains blocked for production acceptance without a real publish/fetch/edit cycle. |
| Q9 · S19–S21 | “Best network” means least estimated download time among compatible, comparable, trusted choices at click time, never price, package popularity or blindly fastest host. | Confirm with the worked examples; if the owner wants pure throughput, change the formula and E21 together. |
| Q10 · S22 | Native Linux packages using the system WebView, starting with the documented Debian-family environment. Publish only artifacts actually installed in clean test machines. | Release owner supplies distribution channels, supported host list and signing infrastructure. Do not claim universal portability from a build on one host. |
| Q11 · S24 · open | Does the owner accept an optional **system-wide Snap only** exception to Q3/Q6, using an already configured `snapd` and OS authorization? The format request alone grants no such exception. | Record the decision and tested host limits. Without approval or proof of exact effects, ownership and data retention, block S24. Do not change host policy, elevate the manager or weaken the other providers. |

## Quality requirements

- **Integrity:** a crash, duplicate request or retry produces at most one owned copy per provider identity. There is no success banner until provider, library and integration checks agree. See [operation invariants](04-operations.md#invariants).
- **Usability:** each drag action has a button and keyboard equivalent. Every waiting state has a reason and a way back. Status is understandable without color. Test [X07](13-scenarios.md#x07).
- **Privacy and offline behavior:** the shell, search of existing data, local inspection and local removal work without contacting a server. No analytics, remote fonts or uploads of filenames/search terms. Explain which operation needs connectivity.
- **Capacity and resource use:** [measurable budgets](12-testing.md#budgets) are proposed acceptance targets. S00 measures the shell first; record justified changes before implementation. Include the WebView and optional provider costs in reports.
- **Maintainability:** adding a compatible manager changes a bounded adapter, source schema, capability map and tests. Never accept command strings or executable plugins from a feed. Minimize new libraries and keep the normal web workflow useful for layout work.
- **Recoverability:** preserve the last verified source snapshot, recover unfinished operations without blindly retrying, and prove an upgrade from an earlier real database. Preserve app data even if reinstall is required.

## Vocabulary

**Application** = user-facing identity. **Offer** = exact version/architecture/channel from one source. **Source/repository** = typed endpoint and trust configuration. **Profile** = compiled distro/release/architecture and manager policy. **Installation** = one owned copy with an immutable key. **Receipt** = reconstructable description of that copy. **Operation** = tracked intent to plan, change or reconcile state. **Generation** = immutable, verified snapshot of offers for a source. **Directory** = signed list of popular source definitions, distinct from the catalog of apps.
