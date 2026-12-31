# AIO PAC Manager — current handoff

**Updated:** 2026-12-31 · **Active card:** [S28.b](docs/plan/work/06-updates.md#s28b), built; hosted CI open for it and S29 · **Released:** `v0.1.1` (tag on `6c46001`), `v0.1.0` · **Limit:** 12 KB; move finished detail to the [ledger](docs/plan/evidence.md).

Everything this page held before 2026-12-27 is in the [handoff archive](docs/plan/evidence.md#handoff-archive--2026-12-27).

## Next exact action

1. **Close S29 and S28.b:** check that hosted CI is green on `main` after the push the owner approved on 2026-12-31. Every local check has passed.
2. **Write the S29.a guide** in a strong session. Facts are at the end of the [S28.b guide](docs/plan/guides/S28.b.md#finish).

## Starting a new chat

Nothing needs to be explained again. Read this page, then the [guide](docs/plan/guides/README.md) of the first unfinished card above, and continue there.

- **What the owner wants.** Most coding will be done by a cheaper, low-effort model, so documents must be detailed, tested and step by step (D47). A stronger session only writes and tests the next guide, just before it is needed; cards are built when the owner says so, usually in a cheaper mode (owner, 2026-12-31). Explain things to the owner in plain language and be clear about what was not tested.
- **What happened on 2026-12-27.** The whole plan was reviewed; the owner approved the new order, six working rules and the guides. The fixes for S27.a and S27.d and the S27.c split were built and tested in a separate Linux copy, then stored as patches and a script in `docs/plan/guides/`. S27, S27.a and S27.d were then closed.
- **Waiting for the owner.** Q16, before S33. Required reviewers stay off until the project is almost complete (D50): a tag signs and publishes at once. Remind the owner before S36.
- **History.** Decisions D41–D55 are in the [decision record](docs/plan/02-architecture.md#decision-record); findings and test results are in S27-02 to [S28-04](docs/plan/evidence.md#s28-04--s28b-built-hosted-ci-open).

## Read in this order

1. [AGENTS.md](AGENTS.md): rules and commands.
2. [project_requirements.md](project_requirements.md): the product brief.
3. This page.
4. The active card's [guide](docs/plan/guides/README.md), then the card in the [plan](docs/plan/README.md#phase-2), its linked sections, and its [scenario](docs/plan/13-scenarios.md).
5. The [decision record](docs/plan/02-architecture.md#decision-record) and [ledger](docs/plan/evidence.md) as needed.

## State

| Cards | State |
|---|---|
| S00–S17.b, S19–S22 | Done as recorded in the ledger. Some early cards had open cells; several were closed during S23, so check the ledger before relying on one. |
| S23 | Done. `v0.1.0` published and verified ([S23-22](docs/plan/evidence.md#s23-22--production-release-gono-go-and-v010-publication)). |
| S27 | Done. Read-only update check for portable apps from a signed index, verified on M1–M4 ([S27-06](docs/plan/evidence.md#s27-06--focus-defect-fixed-s27-done)). |
| S27.a | Done. Host packages and Flatpaks changed outside the manager always have a next step ([S27-08](docs/plan/evidence.md#s27-08--both-defects-fixed-s27a-done)). |
| S27.d | Done. AppImage, archive and guest apps always have a next step, and a changed portable app opens again after the user accepts ([S27-10](docs/plan/evidence.md#s27-10--changed-portable-apps-open-again-s27d-done)). |
| S27.b | Done. `v0.1.1` published and verified ([S27-16](docs/plan/evidence.md#s27-16--v011-published-and-verified-s27b-done)). |
| S27.c | Done. `installations.rs` split into 15 files, no behavior change ([S27-17](docs/plan/evidence.md#s27-17--installationsrs-split-by-app-format)). |
| S28.a | Done. Shared update operation, no format enabled ([S28-02](docs/plan/evidence.md#s28-02--s28a-done)). |
| S29 | Built; hosted CI open. Flatpak apps can be checked, reviewed and updated ([S29-02](docs/plan/evidence.md#s29-02--s29-built-hosted-ci-open)). |
| S28.b | Built; hosted CI open. AppImage and `.tar` apps can be updated from their signed source or a chosen file ([S28-04](docs/plan/evidence.md#s28-04--s28b-built-hosted-ci-open)). |
| Order after that | S29.a → S29.b (`v0.2.0`) → S35 → S34 → S34.a → S30–S30.c → S31 → S32 → S33 → S34.b → S36 |
| Deferred | S30.d–S30.f until after S36; Snap S24–S26 (Q11 open); S18 Popular last, with the owner as publisher. |

**Last checks:** `70e3616`: 304 tests passed, 0 failed, 73 ignored; portable update by keyboard and after a hard stop works on all four desktops; launch time and memory unchanged. Real apps were last tested on `81db276`, except Calculator from Flathub (S29).

## Known defects

- **Published `v0.1.0` only:** no guest app can be installed on Fedora (SELinux), and Arch guest packages install only on the development machine. Fixed on `main` ([S27-11](docs/plan/evidence.md#s27-11--v011-candidate-upgrades-work-two-older-guest-defects-block-the-release)).
- **Published `v0.1.0` only:** no native install on Fedora 43, and Flathub apps with a `.Locale` extension cannot be removed. Fixed on `main` ([S27-08](docs/plan/evidence.md#s27-08--both-defects-fixed-s27a-done)).
- **Published `v0.1.0` only:** `.deb` guest apps that need extra packages fail outside the development machine. Fixed on `main` (S27-15).
- **Published `v0.1.0` only:** apps changed outside the manager get stuck. Fixed on `main` by S27.a and S27.d.
- **`tests/installations.rs` fails in about 2% of parallel runs** with `in_use`; removing a damaged guest record leaves its image on disk ([S27-09](docs/plan/evidence.md#s27-09--s27d-steps-1-and-2-done-q17-open)).
- **Update checks reach few real apps.** Flatpak and signed portable apps work since S29 and S28.b. Host, guest and most downloaded portable apps report that no check is available until their cards land.
- **`v0.1.1` only:** pressing Cancel while an install or removal is running leaves it at "applying" until the app restarts. Fixed on `main` by S28.a.
- **`v0.1.1` and older:** removing a Flatpak app does not free its disk space. Fixed on `main` by S29.
- Slackware guest packages do not resolve missing dependencies.
- **AUR recipes cannot be built on users' computers:** the builder image is not published.

## Decisions in force

- One per-user Linux app. Only the embedded desktop may manage the machine; the browser build is preview-only (D02).
- Hybrid installs (D40): matching packages install on the host after authorization; foreign ones run in one persistent rootless Podman container per app that shares the host home.
- Outside updates of the same Flatpak or host package are accepted (D41). Every state has a way out (D45). Changed portable files open again only after the user accepts them (D48). Flatpak lists refresh in the background and are paged (D49). Installs bring in the same packages as a terminal, and no fix may name one app (D52). Flatpak updates never pin a commit and never change a shared runtime (D54). Portable updates swap whole folders and never guess a version from a file name (D55). Low-effort work follows a guide (D47).
- Phase 2 order and the `v0.1.1` and `v0.2.0` releases (D42, D46). Phase 2 accessibility gate (D44).
- Supported hosts: Ubuntu 24.04 and 26.04, Fedora 43 and Arch, x86_64. Ubuntu is tested on 24.04 only from now on (D50); later release notes must say so. Guest support covers Ubuntu, Fedora and Arch; other guest formats are not officially supported (D38, D39).
- Accessibility has never been passed. The earlier waivers (S01, S10, S23) cover only those cards.
- The Plasma Xorg exception used in S12–S18 does not carry over. M4 is required.
- **Open owner questions:** Q16 automatic Flatpak updates without advisories (before S33), Q13 advisory publisher (S32), Q11 Snap scope, D14/D15 idle-memory ceiling.

## Environment

- Development host: PikaOS 4 (Debian sid base), x86_64, KDE Plasma Wayland. This is M2.
- Non-interactive shells need `export PATH="$HOME/.cargo/bin:$HOME/.laravel/bin:$HOME/.local/opt/node/bin:$PATH"`.
- Flatpak builds and clippy use `PKG_CONFIG_PATH` and `LIBRARY_PATH`, both `~/.cache/aio-s23/flatpak-libs`.
- Native tests: run `tests/e2e/setup-lab.sh`, load `~/.cache/aio-lab/env.sh`, and set `AIO_DESKTOP_BIN=$PWD/target/debug/desktop`. Run one native script at a time per session; they share port 4445.
- Desktop VMs: `~/.cache/aio-lab/vm-s27` has overlays M1, M3 and M4 with the project built. `start.sh NAME PORT` boots one (`-vga none` is required for Xorg); `PORT=… ssh.sh "bash ~/run.sh M1 smoke|updates|kb"` runs a check. They depend on `~/.cache/aio-s10`; do not delete or boot its base disk. On M1 and M3 the login screen does not start by itself: run `sudo systemctl start gdm3` first. `~/.cache/aio-lab/s28a-vm.sh NAME PORT BUNDLE` does all of this on a throwaway disk on the 1 TB drive. The VMs hold the `65b6795` frontend and the `0a532cf` Rust code. Background: [VM README](tests/e2e/vm/README.md).
- Real-system tests: `~/.cache/aio-lab/vm-s27a` (Ubuntu, Fedora and Arch; see S27-07) and `~/.cache/aio-lab/flathub`. Upgrade test: `~/.cache/aio-lab/upgrade/upgrade.py`; real apps on three VMs: `~/.cache/aio-lab/vm-queue.sh` and `round.sh`. Page and memory tests with Flathub: `~/.cache/aio-lab/flathub_page.py` and `flathub_mem.py`. Build the release binary with `--features flatpak` last: `cargo test --release` overwrites it without Flatpak.
- The server logs `GET 499` for assets that load correctly. Do not fix that from the log alone.
- Use a new disposable data folder for every native test. Never run host package changes on the development machine.

## Test fixtures

Fixture keys are test-only and never production trust. Guest profiles and image digests are pinned in `resources/guest-profiles/`.

| Format | Build recipe | Published fixture |
|---|---|---|
| Debian, Ubuntu | `tests/fixtures/apt/` | `debian-fixture`, `ubuntu-fixture` branches |
| Fedora | `tests/fixtures/rpm/` | `fedora-fixture` branch |
| Arch | `tests/fixtures/arch/` | `arch-fixture` at `b03ed8e` |
| AUR | `tests/fixtures/aur/` | `aur-fixture-v3` at `a9b8214` |
| Alpine | `tests/fixtures/alpine/` | `alpine-fixture` at `8fbe6c1` |
| Void | `tests/fixtures/xbps/` | `xbps-fixture` at `23d1f5e` |
| Slackware | `tests/fixtures/slackware/` | `slackware-fixture` at `958ad6b` |
| Flatpak | `tests/fixtures/flatpak/README.md` | local signed repository |
| Portable, updates, network | `tests/fixtures/network/` | loopback HTTPS |

Each `tests/e2e/*_lifecycle.py` names its own environment variables near the top. Real app downloads used in S23 were kept in `~/Downloads/app-matrix/`.

## Releasing

Follow [RELEASING.md](docs/RELEASING.md). Only a `v*` tag builds, signs and publishes. The production key fingerprint is `EF85C147DAE8E2DC0E176BE838BC4D7ED5716891`; the private key stays outside the repository. Never replace files under a published tag.

## Update protocol

At every material change or pause, replace stale text here and append a record to the ledger with: date and revision, card and state, completed steps and files, decisions or open questions, checks run and still required, and the next exact step. No credentials, personal paths, launch URLs or raw package logs here.
