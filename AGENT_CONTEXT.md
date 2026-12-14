# AIO PAC Manager — current handoff

**Last updated:** 2026-12-14 · **Phase:** S00–S17 implemented and verified locally; hosted CI pending · **Next planned:** commit S17, then S17.a Void.
**Repository state:** `main` at **`8442f73`** (S15 closed) plus the S16 working tree. Remote `git@github.com:ksumesh431/linux_aio_pac_manager.git`; no VM, container or manager-owned image is running.

## Read in this order

1. [AGENTS.md](AGENTS.md) — non-negotiable process and commands.
2. [project_requirements.md](project_requirements.md) — the 31-line product brief.
3. This page — current state, decisions, blockers and next action.
4. The active work card in [docs/plan/README.md](docs/plan/README.md#delivery-order), its linked sections, and the matching scenario in [docs/plan/13-scenarios.md](docs/plan/13-scenarios.md).
5. [docs/plan/evidence.md](docs/plan/evidence.md) — append-only proof for every card.
6. [docs/plan/02-architecture.md#decision-record](docs/plan/02-architecture.md#decision-record) — decisions and open proposals.

## Current status

| Card | State | Result |
|---|---|---|
| S00 | verified | SQLite/Linux baseline, clean Ubuntu runner, native launch, B0 measured |
| S01 | verified on M2 under owner waiver | Offline shell, preview mode, CSP, 800×560, WebDriver smoke |
| S02 | verified on M2 | XDG root, UI lock, verified pre-migration backup + rotation, receipts, Installed page |
| S03 | verified on M2 | Durable operations journal, review/choice/ack/cancel/reconcile, recovery, Activity UI |
| S04 | verified on M2 for native Drop | Shared staging/classify action, real Dolphin drop to Inspect files, picker handler tests |
| S05 | verified on M2 for the real AppImage lifecycle; cross-cutting cells partial | Type 2 + Type 1 install/launch/remove, menu launch without manager, negative cases |
| S06 | verified on M2 for two-copy gesture/Keep app; repair and interruption service-tested | Drag/button parity, Escape/Keep app, checks, missing-entry cleanup, drift protection |
| S07 | verified on M2 for real gzip tar; all five decoders now have a real GTK launch/removal run | Bounded tar inspect/extract, entry choice, common publish/launch/remove, foreign-archive precedence |
| S07.a | implemented; routing/F09/guards automated · native picker/drop cell open (owner authorized proceeding) | `.tgz`/`.txz` aliases, XBPS/Slackware rejection, stale/direct request guard |
| S08 | implemented; offline drafts, CRUD, signed fixture verification and native add/retire pass | Typed portable source, canonical endpoint, Ed25519 index, reviewed source changes, repositories editor |
| S09 | implemented; signed sync/swap, offline browse and exact AppImage/tar installs pass · icons/drag open | Catalog state/offers, generation swap, Discover exact install, source provenance |
| S10 | verified | E10 M1–M4 journeys, native drops, root system copy, negatives, mid-apply recovery and hosted CI pass; X07 owner-waived |
| S11 | verified for substrate; X02/X03 and CI pass · X01 guest matrix recorded, X05/X07 inherited deferrals | Rootless Podman profile, typed runner, OCI commit/launch/remove, M1–M4 GTK/Qt windows |
| S12 | verified; X01 M4 owner-waived (current Plasma is Wayland-only); X05/X07 inherited deferrals | Debian trixie profile/target, signed offers, exact/local install with receipt, dpkg read-back, GTK/Qt launch |
| S13 | verified | Ubuntu noble profile/image/keys, revision-bound targets, two-source isolation, target choice, native M1/M2/M3 source/offer journey; hosted CI `49107935463` and `49108972806` |
| S14 | verified | Fedora 43 RPM parser, DNF5 source/query/stored transaction, package-signed trust, exact local/offer lifecycle, GTK+Qt native windows, noarch and negative cases; hosted CI `49143755297` |
| S15 | verified | Arch rolling pacman profile, `.PKGINFO` parser, signed snapshot/database, exact transaction, GTK/Qt/any lifecycle, conflict/snapshot/AUR negatives; hosted CI `49160892204` |
| S16 | verified | AUR recipe source, split-output review, `reviewed_recipe` ack, disposable unprivileged builder, output validation, recipe provenance, cancel/interrupt/failed-build negatives; hosted CI `49172929504` |
| S17 | implemented and verified locally; hosted CI pending | Alpine apk triplet/index parser, signed source and exact transaction, musl GTK/Qt/noarch guest lifecycle, native `apk` read-back, local/source/staleness/Android/ABI/key/dependency negatives |

**Current checks (last run):** `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` (**139 passed; the real lab cells are ignored**), `npm run types:check`, `npm run check`, `npm run build`, `npm run test:desktop`, the S06/S07 lifecycles, the S08 source UI check and both ignored lab tests pass; S09 has automated catalog coverage. S15 adds **8 Arch labs** and the Arch manager HTTP test; S16 adds **7 AUR labs** and the AUR manager HTTP test; S17 adds **7 Alpine labs** and the Alpine manager HTTP test. S12–S16 adapter code is unchanged by S17 beyond the additive plan field; the S14/S15 fixture labs were not rerun after their `/tmp` fixtures were cleared (disclosed in S17 evidence). Feature gate: `cargo clippy --features flatpak --all-targets -- -D warnings`, the parser test and **13 real Flatpak lab tests** pass under `/tmp/aio-s10` (source/offers, remote lifecycle, bundle, cancellation, native intake, GTK window/menu, bad signature, changed commit, external ref, branches, system lookalike, `.flatpakref`/`.flatpakrepo` routes, offline offer cache). Feature-enabled native UI journey passes with screenshots `flatpak-catalog/review/installed/library/removal-review/removed.png` and `flatpak-gtk-window.png`. Native screenshots: `target/e2e/desktop-shell.png`, `desktop-installed.png`, `desktop-activity.png`, `recovery-activity.png`, `native-drop-preview.png`, `appimage-installed.png`, `appimage-check-review.png`, `appimage-check-complete.png`, `appimage-removal-review.png`, `appimage-removed.png`, `appimage-activity-history.png`, `appimage-menu-launch.png`, `tar-menu-launch.png`, `tar-installed.png`, `tar-check-review.png`, `tar-check-complete.png`, `tar-removal-review.png`, `tar-removed.png`, `tar-activity-history.png`, `desktop-repositories.png`, `source-review.png`, `source-updated.png`, `source-repositories.png`, `source-retired.png`.

**Budget:** S09 adds **+487,920 B** release binary and **+680 B** gzip assets with no new dependency; S08 added +1,079,344 B / +2,429 B, S07.a +55,584 B / +141 B, S07 +722,792 B / +0.2 KiB, S06 +151,352 B / +1.7 KiB, S05 +1.16 MB / +6.7 KiB. Same-session 12-sample idle A/B: S04 checkpoint **331.5 MiB** vs S05 **286.6 MiB** median/p95. Historical 227.3/228.7 series is not directly comparable to today's WebKit session. [D14](docs/plan/02-architecture.md#decision-record) **proposes** 232/248 MiB and [D15](docs/plan/02-architecture.md#decision-record) keeps it open pending a fresh-session S23 series. Do **not** claim the 220 MiB aim is met.

## Decisions and waivers that must survive

- One per-user Linux app; guarded desktop writes; dev web is preview-only.
- One common `apps/<installationKey>/` managed entry per install, with provider-owned bytes where required (Q2).
- Rootless Podman for APX-like profiles, AUR builds in a disposable builder (D05/D06, no provider implementation yet).
- Local search and live network choice only among proven equivalent offers (D08/D09, later cards).
- **[Format plan only](docs/plan/evidence.md#format-extension-plan) (D16–D18):** S07.a archive routing, S17.a Void XBPS, S17.b Slackware `.tgz`/`.txz`. S24–S26 plan Snap after S23; [Q11](docs/plan/01-requirements.md#decision-checkpoints) on system scope is open.
- **S01 waiver (owner, 2026-12-12):** proceed with M2 (KDE Wayland) evidence only; **M1/M3/M4 + Orca remain open** and must never be reported as passed.
- **S12 X01 M4 waiver (owner, 2026-12-13):** skip the Plasma Xorg re-run for this pass only because current Plasma is Wayland-only. M1/M2/M3 form evidence stands. Provision a real environment when a future card requires it; do not generalize this waiver.
- **S13 Ubuntu profile:** `ubuntu-noble-apt-test` (24.04, suite `noble`, amd64) with test image `localhost/aio-ubuntu-apt-test:dev` at `sha256:89c3d4…`; real Ubuntu archive key fingerprints are recorded in the profile. Fixture labs use the separate `ubuntu-fixture` branch/key `ubuntu-fixture`, never the profile trust list. Debian and Ubuntu sources have distinct endpoint keys, cache keys, key paths, suites and images.
- **S13 target choice:** APT target ids are `family:suite:arch`; the revision-bound choice is `id@sha256:<profile digest>`. Two viable local targets require an explicit review choice; one is planned with an explanation; none is rejected. Remote offers are bound to their published profile and target revision, and forged/foreign targets are rejected.
- **S13 X01 M4:** not run because current Plasma is Wayland-only, under the owner's Plasma Xorg exception. This exception is limited to Plasma Xorg; every other required environment must be provisioned.
- **S14 Fedora profile:** `fedora-43-rpm-test` (Fedora 43, x86_64) with test image `localhost/aio-fedora-test:dev` at `sha256:76b28d5…` (`dnf5 5.2.18`, `rpm 6.0.2`, GTK/zenity and Qt/PyQt6). Base is `docker.io/library/fedora@sha256:3a515a2…`. Fedora 43 primary fingerprint `C6E7F081CF80E13146676E88829B606631645531`; fixture labs use a separate pinned RPM key.
- **S14 RPM trust:** repodata is not GPG-signed, so sources are `package_signed` plus `metadata_transport_only`; package signatures are enforced with `rpm -K` and never described as signed metadata. NEVRA preserves positive epochs and normalizes absent/0. DNF5 resolution uses stored transactions (`--store`), not parsed localized progress; the reviewed target RPM is installed from the staged payload.
- **S14 X01 M4:** not run under the same Plasma Xorg exception; M1/M2/M3 pass. No other environment may be skipped.
- **S15 Arch profile:** `arch-rolling-pacman-test` (Arch rolling, x86_64) with test image `localhost/aio-arch-test:dev` at `sha256:b6a1aee…` (`pacman 7.1.0.r9`, GTK 3.24.52, Qt/PyQt6 6.12.1). Base `docker.io/library/archlinux@sha256:0324bd7…`; image build recipe `tests/fixtures/arch/Dockerfile`.
- **S15 Arch trust and snapshot:** sources generate a scoped `pacman.conf` with `SigLevel = Required DatabaseRequired`, verify the signed `<repo>.db` and detached package signatures against the pinned key, and bind every review to the SHA-256 of the signed sync database. A package signature by another valid key, a changed snapshot, a conflict/replacement, a partial upgrade against a moved base, an AUR recipe and a foreign architecture are rejected; AUR recipes remain a separate family. `custom_signed_repository` and `signed_database` are recorded; `official_repository` and `aur_built` are reserved. The ownership slot is `pacman\0<name>\0<arch>`.
- **S15 native evidence:** M2 ran the full GTK and Qt Arch journeys; M1/M3 ran the Arch source form. M4 is skipped only under the Plasma Xorg exception. X05 remains deferred to S23 by D15; X07 is owner-waived and accessibility is not signed.
- **S16 AUR source and trust:** `aur`/`arch` is a recipe source with a bounded metadata index and pinned snapshot SHA-256. AUR rows never appear in binary offers; `recipe` trust is manual review only. Split outputs require an explicit choice; `reviewed_recipe` is bound to the full file/source/dependency graph digest; changed bytes or pins require a new review. AUR-only dependencies are rejected rather than built recursively unless already installed.
- **S16 builder:** `localhost/aio-arch-builder:dev` is pinned at `sha256:6eff6d6…` (Arch `makepkg 7.1.0`, `base-devel`, `fakeroot`, `git`, no GUI). It runs as UID 1000 with no network/display/host-home/engine socket, read-only root, private scratch, `no-new-privileges`, no added capabilities, 512 MiB/1 CPU/128 pids. Outputs are re-inspected and must match the selected name/version/arch and dependency set before the S15 Arch installer is reused. Recipe/output digests, build duration and cgroup peak memory are recorded.
- **S16 native evidence:** M2 ran the full AUR source, Recipes, cancel, split choice, acknowledgement, build/install, GTK launch and removal journey; M1/M3 ran the AUR source form. M4 is skipped only under the Plasma Xorg exception; X05/X07 remain deferred/waived as above.
- **S17 Alpine profile:** `alpine-322-apk-test` (Alpine 3.22.8, `apk-tools 2.14.13`, branch `v3.22`, x86_64 musl) with test image `localhost/aio-alpine-test:dev` at `sha256:b8e84c6…`. Base `docker.io/library/alpine@sha256:9db2934…`; image recipe `tests/fixtures/alpine/Dockerfile`. Target `alpine:3.22:x86_64`; ownership slot `apk\0<name>\0<arch>`.
- **S17 Alpine trust/format (D19):** the `.apk` is a bounded gzip triplet; the RSA signature covers the raw compressed control stream, the index signature covers every compressed byte after its signature member, the index `C:` checksum covers the control stream and `.PKGINFO` `datahash` binds the data stream. Android ZIP/`.apk`, malformed triplets, foreign ABI, changed index/checksum, wrong key, missing dependency and conflicts stop before apply. A local file is `local_origin`; a repository offer is `signed_repository`/`signed_index`.
- **S17 native evidence:** M2 ran the full Alpine source → exact offer → install → GTK launch → removal journey; M1/M3 ran the source form. M4 is skipped only under the Plasma Xorg exception. X05 remains deferred to S23 by D15; X07 is owner-waived and accessibility is not signed.
- **S04 open cell:** the real native picker dialog was not separately exercised; its post-selection path is covered by `TauriFake`. The real native drop **is** verified.
- **S05 open cells:** Type 2 desktop metadata/icon is not parsed (safe filename/generic icon fallback; Type 1 metadata is covered). X01 is M2-only and X07 accessibility/Orca is **not signed**. Full X03 stop-before/after matrix is partial; pending-publication reconciliation is covered.
- **S06 open cells:** native missing-export repair and native interrupted-removal recovery are service-tested only; removal while running remains the service-level `in_use` case. X07 covers Keep app focus/Escape and the button equivalent, but Orca/zoom/high-contrast/IME/RTL are not signed. X03 remains partial.
- **S07 open cells:** all five decoders now have a real GTK install/launch/remove run, but low-disk extraction was not simulated. X03 is partial. The shared provider type is still named `AppImageProvider` while dispatching both portable formats.
- **S07.a open cell:** F09 routing, aliases, preview projection and stale/direct-request guards are automated; the real native picker dialog and file-manager drop were not re-exercised for these fixtures. Do not mark those E07.a cells passed. The owner authorized proceeding to S08 with this cell open; X01/X07 and hosted CI remain open.
- **S08 open cells:** signed-index validation used `client::fake`, not a real HTTPS fixture/native enable; the new sources migration ran on fresh databases, not a pre-S08 upgrade (X06); X03 source stop-boundaries, X04 and X07 accessibility are not signed.
- **S09 open cells:** in-app drag-to-install and native Discover interaction are not exercised; icon ingestion/`GET /icons` and malformed-icon fallback are missing; ETag/304, search/pagination and large-generation memory are deferred; mid-generation process-stop and X03/X06 upgrade/X07 are open.
- **S10 verified:** QEMU/KVM guests provide M1 GNOME/Mutter Wayland, M3 GNOME Xorg and M4 Plasma/KWin Xorg; the feature-enabled catalog → review → install → launch → removal journey passes in all three, with M2 on the host. Real Nautilus and Dolphin drops of `.flatpak`, `.flatpakref` and `.flatpakrepo` reach the correct bundle/remote/source review. A root-owned system Flatpak copy remained unchanged while the manager installed and removed its user copy. Offline offers, bad signature, changed commit, branches, external ref, GTK window/menu and simulated/real system copies pass. **Owner waiver:** human X07 Orca/usability sign-off was explicitly waived for this S10 pass on 2026-12-13; machine AT-SPI evidence only, never report accessibility as passed. Mid-apply recovery is now implemented and passes: the manager was killed after Flatpak deployed the ref but before the receipt; restart recovery completed the exact receipt once and the second restart made no change (`MID_APPLY_STOP_PASS`). **Closure:** hosted CI run `49016655215` on `edc1cab` passed Rust (including Flatpak feature clippy/parser/build) and Frontend. X05 remains deferred to S23 by D15; X07 is owner-waived and must never be reported as passed. S11 is unblocked.
- **S10 environment caveat:** the binding build needs `PKG_CONFIG_PATH=/tmp/aio-s10/pc`, `RUSTFLAGS=-L /tmp/aio-s10/root/usr/lib/x86_64-linux-gnu`, `LIBRARY_PATH`/`LD_LIBRARY_PATH` to the same root, and isolated `XDG_DATA_HOME`/`XDG_CONFIG_HOME` for the fixture. `/tmp` may be cleared; recreate via the S10-01 recipe or install `libflatpak-dev` system-wide.
- **D14/D15 open:** the 220 MiB aim is not met. D14 proposes 232/248 MiB; D15 records the same-session S04→S05 A/B and requires a fresh-session S23 series before choosing a ceiling.
- The executor now uses the real portable provider for AppImage and tar; install/removal routes create durable operations. Other formats still fall back to preview/unavailable until their cards.
- CI has not run on GitHub (no remote); a clean Ubuntu 24.04 container ran the Rust gate. Do not invent a hosted CI result.

## Environment and commands

- PikaOS 4 / Debian sid, x86_64, KDE Plasma 6.7.4 / KWin Wayland (M2), GTK 3.24.52, WebKitGTK 4.1 2.52.5.
- Toolchain PATH: `export PATH="$HOME/.cargo/bin:$HOME/.laravel/bin:$HOME/.local/opt/node/bin:$PATH"`.
- Native e2e needs `tauri-driver` (`~/.cargo/bin/tauri-driver`) and a WebKitWebDriver. The working extracted binary is `/tmp/wkdriver/usr/bin/WebKitWebDriver`; `/tmp` may be cleared. Recreate with:
  `apt-get download webkitgtk-webdriver && dpkg-deb -x webkitgtk-webdriver_*.deb /tmp/wkdriver`.
- `npm run test:desktop` with `WEBKIT_WEBDRIVER=/tmp/wkdriver/usr/bin/WebKitWebDriver` and `TAURI_DRIVER=$HOME/.cargo/bin/tauri-driver`.
- AppImage lab evidence: `ClockProbe-1.2.3.AppImage` (SHA-256 `2662f30a…0bbc54`) is built from a GTK3 probe with appimagetool + static `type2-runtime`. The host lacks `libfuse2`; the static runtime uses FUSE3. Reuse `/tmp/aio-s05/` if present, otherwise rebuild from the recipe in [S05 evidence](docs/plan/evidence.md#s05-01--appimage-install-launch-and-safe-removal).
- Real-provider lab run: migrate the lab DB, then `cargo run --example s05_lab_install` with `AIO_S05_LAB_ROOT`, `AIO_S05_LAB_APPIMAGE`, `DATABASE_URL` and `AIO_MANAGER_EXECUTABLE=$PWD/target/debug/desktop`. UI lifecycle: `AIO_E2E_XDG_ROOT=<lab root> python3 tests/e2e/appimage_lifecycle.py` (`npm run test:desktop:appimage`).
- `cargo test --locked --test installations lab_real_appimage -- --ignored --nocapture` runs the ignored real-image provider check.
- **VM matrix:** QEMU 11 binaries are under `/tmp/aio-qemu`; the Ubuntu cloud base is at `~/.cache/aio-s10/noble-server-cloudimg-amd64.img`; GNOME and Plasma overlays are `~/.cache/aio-s10/vm-gnome` and `vm-plasma` (SSH 2221/2222). Boot one at a time with `-device virtio-vga`. The GNOME overlay has the Rust/GTK build toolchain and runs M1 (Wayland) or M3 (Xorg) by switching `/etc/gdm3/custom.conf`; the Plasma overlay lacks the Rust/GTK toolchain. No VM is running now.
- **Arch fixture lab:** signed fixtures are produced by `tests/fixtures/arch/build-fixture.sh` under `/tmp/aio-s15/out`; the HTTPS fixture is the `arch-fixture` branch at `b03ed8e` (`clean/`, `mismatch/`, `bad/`). Fixture key `7BBA66A7ED673763AEEFAB287E7EFA38038B86B6`; wrong key `9146420A054892F35DEF08443225B3BDBFC9091C`.
- **Desktop e2e:** `tests/e2e/arch_lifecycle.py` runs the Arch source/offer journey; `AIO_S15_SOURCE_ONLY=1` runs the source form, `AIO_S15_QT=1` selects the Qt offer. `tests/e2e/aur_lifecycle.py` runs the AUR recipe journey; `AIO_S16_SOURCE_ONLY=1` runs the source form. `tests/e2e/alpine_lifecycle.py` runs the Alpine journey; `AIO_S17_SOURCE_ONLY=1` runs the source form, `AIO_S17_QT=1` selects the Qt offer. Screenshots are in `target/e2e/s15/`, `target/e2e/s16/` and `target/e2e/s17/`.
- **AUR fixture lab:** signed metadata/snapshots are produced by `tests/fixtures/aur/build-fixture.sh` under `/tmp/aio-s16/out`; the HTTPS fixture is the `aur-fixture-v3` branch at `a9b8214`. The builder image is built by `tests/fixtures/arch/Dockerfile.builder` and pinned in `aur::BUILDER_IMAGE_DIGEST`.
- **Alpine fixture lab:** signed packages/indexes are produced by `tests/fixtures/alpine/build-fixture.sh` under `/tmp/aio-s17/out`; the HTTPS fixture is commit `8fbe6c1` on the `alpine-fixture` branch (`clean/`, `mismatch/`, `bad/`). The test image is built by `tests/fixtures/alpine/Dockerfile`. Fixture keys are generated per build and pasted into the source editor; they are not production trust.
- **QEMU after `/tmp` cleanup:** if `/tmp/aio-qemu` is gone, extract `qemu-system-x86` and its dependencies with `apt-get download` (no root install); `-L` must point at `/usr/share/seabios` and `LD_LIBRARY_PATH` at the extracted lib directory.
- Known quirk: the server logs `GET 499` for static assets even when they load; direct curl and screenshots prove delivery. Do not “fix” working assets from that log alone. Activity pages do not auto-refresh; reload to see a plan reach review.

## Next exact action: commit S17, wait for hosted CI, then start S17.a (Void XBPS)

S17 is implemented and verified locally: [S17-01](docs/plan/evidence.md#s17-01--alpine-apk-source-signed-index-and-musl-guest-install). The Alpine adapter adds one typed profile and index/package parser, preserves signed local/repository paths, reuses the shared catalog/journal/review/guest/launch/removal path, and proves native `apk` read-back plus GTK/Qt/noarch launch on a glibc host. No parallel router or dependency solver was added; D19 records the Alpine control-stream checksum/signature semantics.

Commit and push this working tree, wait for hosted CI, then record the run and audit the S17 gate before starting S17.a. S17.a adds Void XBPS with a glibc profile, local `.xbps` and signed offers; it must stop if an exact version or dependency origin cannot be proved. Do not claim X05 or accessibility; D15 defers X05 to S23 and the X07 waiver remains.

## Update protocol

At every material change or pause, replace stale status here and append a record to the ledger:

```text
Date / revision or working tree / card / state:
Completed steps and affected files:
Decision ID or unresolved question + owner:
Checks run, result, environment and evidence link; checks still required:
Next exact step, expected result, blocker or recovery action:
```

Keep history in `docs/plan/evidence.md`; keep this page short and current. No credentials, personal paths, launch URLs or raw package logs here.
