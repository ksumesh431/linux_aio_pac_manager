# AIO PAC Manager — current handoff

**Updated:** 2026-12-27 · **Active card:** [S27.a](docs/plan/work/06-updates.md#s27a) · **Released:** `v0.1.0` (tag on `424930eb`) · **Limit:** 12 KB; move finished detail to the [ledger](docs/plan/evidence.md).

Everything this page held before 2026-12-27 is in the [handoff archive](docs/plan/evidence.md#handoff-archive--2026-12-27).

## Next exact action

1. **Finish S27.a** ([guide](docs/plan/guides/S27.a.md)). Steps 1–4 and 6 are done. Step 5 found two older defects that wait for the owner ([S27-07](docs/plan/evidence.md#s27-07--s27a-applied-real-systems-found-two-older-defects)): no native install on Fedora 43 (one-line fix tested, not applied), and Flathub apps with a translation package cannot be removed (fix proposed). Then rerun the Fedora and Flathub rows, the keyboard check on the changed pages and the full check.
2. **S27.d** ([guide](docs/plan/guides/S27.d.md)). Its patch is not applied yet. Step 3 waits for [Q17](docs/plan/01-requirements.md#decision-checkpoints).
3. **S27.b, `v0.1.1`** ([guide](docs/plan/guides/S27.b.md)). The owner first enables **Required reviewers** on the GitHub `release` environment.
4. **S27.c** ([guide](docs/plan/guides/S27.c.md)), then stop and write the S28.a guide in a stronger session.

## Starting a new chat

Nothing needs to be explained again. Read this page, then the [guide](docs/plan/guides/README.md) of the first unfinished card above, and continue there.

- **What the owner wants.** Most coding will be done by a cheaper, low-effort model, so documents must be detailed, tested and step by step (D47). A stronger session writes the next guide just before it is needed. Explain things to the owner in plain language and be clear about what was not tested.
- **What happened on 2026-12-27.** The whole plan was reviewed; the owner approved the new order, six working rules and the guides. The fixes for S27.a and S27.d and the S27.c split were built and tested in a separate Linux copy, then stored as patches and a script in `docs/plan/guides/`. S27 was then closed, with one focus fix (`65b6795`). All work is committed on `main` and not pushed.
- **Waiting for the owner.** Q17: may a portable app that changed its own files open again after the user sees the changes and accepts them once? Recommended: yes. It blocks only S27.d step 3. Q16 is needed before S33.
- **History.** Decisions D41–D47 are in the [decision record](docs/plan/02-architecture.md#decision-record); findings and test results are in S27-02 to [S27-06](docs/plan/evidence.md#s27-06--focus-defect-fixed-s27-done).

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
| S27.a | **Active.** Implemented; passes on real Ubuntu 26.04 and Arch. Blocked on two older defects ([S27-07](docs/plan/evidence.md#s27-07--s27a-applied-real-systems-found-two-older-defects)). |
| S27.d, S27.b, S27.c | Next, in this order, not started. Guides ready. |
| Order after that | S28.a → S29 → S28.b → S29.a → S29.b (`v0.2.0`) → S35 → S34 → S34.a → S30–S30.c → S31 → S32 → S33 → S34.b → S36 |
| Deferred | S30.d–S30.f until after S36; Snap S24–S26 (Q11 open); S18 Popular last, with the owner as publisher. |

**Last checks:** on `dc783e2`, 253 tests passed, 0 failed, 71 ignored, with format, default clippy and frontend checks ([S27-07](docs/plan/evidence.md#s27-07--s27a-applied-real-systems-found-two-older-defects)). The last full check was on `65b6795`. Hosted CI last passed on `0a532cf`. Launch p95 on `2e4ff1d`: 0.971 s cold, 0.956 s warm.

## Known defects

- **No native install on Fedora 43** (also `v0.1.0`): `dnf5` refuses the planning command without root ([S27-07](docs/plan/evidence.md#s27-07--s27a-applied-real-systems-found-two-older-defects)).
- **Flathub apps with a `.Locale` extension cannot be removed** (also present before S27.a): `unexpected_operation` ([S27-07](docs/plan/evidence.md#s27-07--s27a-applied-real-systems-found-two-older-defects)).
- **Portable and guest apps can still get stuck (S27.d).** After an outside change, Open and Remove refuse, and Check offers no way out. Host packages and Flatpaks are fixed on `main` by S27.a, not yet released. Details: [S27-02](docs/plan/evidence.md#s27-02--phase-2-review-owner-decisions-and-reordered-plan).
- **Update checks reach few real apps.** Flatpak, host, guest and downloaded portable apps all report that no check is available until their cards land.
- Slackware guest packages do not resolve missing dependencies.

## Decisions in force

- One per-user Linux app. Only the embedded desktop may manage the machine; the browser build is preview-only (D02).
- Hybrid installs (D40): matching packages install on the host after authorization; foreign ones run in one persistent rootless Podman container per app that shares the host home.
- Outside updates of the same Flatpak or host package are accepted (D41). Every state has a way out (D45). Low-effort work follows a guide (D47).
- Phase 2 order and the `v0.1.1` and `v0.2.0` releases (D42, D46). Phase 2 accessibility gate (D44).
- Supported hosts: Ubuntu 24.04 and 26.04, Fedora 43 and Arch, x86_64. Guest support covers Ubuntu, Fedora and Arch; other guest formats are not officially supported (D38, D39).
- Accessibility has never been passed. The earlier waivers (S01, S10, S23) cover only those cards.
- The Plasma Xorg exception used in S12–S18 does not carry over. M4 is required.
- **Open owner questions:** Q17 portable apps that change their own files (before S27.d step 3), Q16 automatic Flatpak updates without advisories (before S33), Q13 advisory publisher (S32), Q11 Snap scope, D14/D15 idle-memory ceiling.

## Environment

- Development host: PikaOS 4 (Debian sid base), x86_64, KDE Plasma Wayland. This is M2.
- Non-interactive shells need `export PATH="$HOME/.cargo/bin:$HOME/.laravel/bin:$HOME/.local/opt/node/bin:$PATH"`.
- Flatpak builds and clippy use `PKG_CONFIG_PATH` and `LIBRARY_PATH`, both `~/.cache/aio-s23/flatpak-libs`.
- Native tests: run `tests/e2e/setup-lab.sh`, load `~/.cache/aio-lab/env.sh`, and set `AIO_DESKTOP_BIN=$PWD/target/debug/desktop`. Run one native script at a time per session; they share port 4445.
- Desktop VMs: `~/.cache/aio-lab/vm-s27` has overlays M1, M3 and M4 with the project built. `start.sh NAME PORT` boots one (`-vga none` is required for Xorg); `PORT=… ssh.sh "bash ~/run.sh M1 smoke|updates|kb"` runs a check. They depend on `~/.cache/aio-s10`; do not delete or boot its base disk. The VMs hold the `65b6795` frontend and the `0a532cf` Rust code. Background: [VM README](tests/e2e/vm/README.md).
- Real-system tests: `~/.cache/aio-lab/vm-s27a` (Ubuntu, Fedora and Arch; see S27-07) and `~/.cache/aio-lab/flathub`.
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
