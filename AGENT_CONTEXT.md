# AIO PAC Manager — current handoff

**Last updated:** 2026-12-13 · **Phase:** S00–S09 implemented; S10 E10 journeys, native drops, root system copy, X07 waiver and mid-apply recovery pass · **Next planned:** hosted CI rerun, then S11.
**Repository state:** checkpoint tag **`s00-s04`**; S05–S10 changes are in the working tree (no new commit/tag yet). This checkout has **no git remote**. Inspect `git status` for the S05–S09 diff.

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
| S10 | E10 M1/M2/M3/M4 journeys, native drops, root system copy, X07 waiver and mid-apply recovery pass · hosted CI/X05 open | feature lifecycle, source/catalog/intake, bundle+ref, negatives, native UI, VM matrix |

**Current checks (last run):** `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` (**104 passed; the AppImage/tar lab cells are ignored**), `npm run types:check`, `npm run check`, `npm run build`, `npm run test:desktop`, the S06/S07 lifecycles, the S08 source UI check and both ignored lab tests pass; S09 has automated catalog coverage. Feature gate: `cargo clippy --features flatpak --all-targets -- -D warnings`, the parser test and **13 real Flatpak lab tests** pass under `/tmp/aio-s10` (source/offers, remote lifecycle, bundle, cancellation, native intake, GTK window/menu, bad signature, changed commit, external ref, branches, system lookalike, `.flatpakref`/`.flatpakrepo` routes, offline offer cache). Feature-enabled native UI journey passes with screenshots `flatpak-catalog/review/installed/library/removal-review/removed.png` and `flatpak-gtk-window.png`. Native screenshots: `target/e2e/desktop-shell.png`, `desktop-installed.png`, `desktop-activity.png`, `recovery-activity.png`, `native-drop-preview.png`, `appimage-installed.png`, `appimage-check-review.png`, `appimage-check-complete.png`, `appimage-removal-review.png`, `appimage-removed.png`, `appimage-activity-history.png`, `appimage-menu-launch.png`, `tar-menu-launch.png`, `tar-installed.png`, `tar-check-review.png`, `tar-check-complete.png`, `tar-removal-review.png`, `tar-removed.png`, `tar-activity-history.png`, `desktop-repositories.png`, `source-review.png`, `source-updated.png`, `source-repositories.png`, `source-retired.png`.

**Budget:** S09 adds **+487,920 B** release binary and **+680 B** gzip assets with no new dependency; S08 added +1,079,344 B / +2,429 B, S07.a +55,584 B / +141 B, S07 +722,792 B / +0.2 KiB, S06 +151,352 B / +1.7 KiB, S05 +1.16 MB / +6.7 KiB. Same-session 12-sample idle A/B: S04 checkpoint **331.5 MiB** vs S05 **286.6 MiB** median/p95. Historical 227.3/228.7 series is not directly comparable to today's WebKit session. [D14](docs/plan/02-architecture.md#decision-record) **proposes** 232/248 MiB and [D15](docs/plan/02-architecture.md#decision-record) keeps it open pending a fresh-session S23 series. Do **not** claim the 220 MiB aim is met.

## Decisions and waivers that must survive

- One per-user Linux app; guarded desktop writes; dev web is preview-only.
- One common `apps/<installationKey>/` managed entry per install, with provider-owned bytes where required (Q2).
- Rootless Podman for APX-like profiles, AUR builds in a disposable builder (D05/D06, no provider implementation yet).
- Local search and live network choice only among proven equivalent offers (D08/D09, later cards).
- **[Format plan only](docs/plan/evidence.md#format-extension-plan) (D16–D18):** S07.a archive routing, S17.a Void XBPS, S17.b Slackware `.tgz`/`.txz`. S24–S26 plan Snap after S23; [Q11](docs/plan/01-requirements.md#decision-checkpoints) on system scope is open.
- **S01 waiver (owner, 2026-12-12):** proceed with M2 (KDE Wayland) evidence only; **M1/M3/M4 + Orca remain open** and must never be reported as passed.
- **S04 open cell:** the real native picker dialog was not separately exercised; its post-selection path is covered by `TauriFake`. The real native drop **is** verified.
- **S05 open cells:** Type 2 desktop metadata/icon is not parsed (safe filename/generic icon fallback; Type 1 metadata is covered). X01 is M2-only and X07 accessibility/Orca is **not signed**. Full X03 stop-before/after matrix is partial; pending-publication reconciliation is covered.
- **S06 open cells:** native missing-export repair and native interrupted-removal recovery are service-tested only; removal while running remains the service-level `in_use` case. X07 covers Keep app focus/Escape and the button equivalent, but Orca/zoom/high-contrast/IME/RTL are not signed. X03 remains partial.
- **S07 open cells:** all five decoders now have a real GTK install/launch/remove run, but low-disk extraction was not simulated. X03 is partial. The shared provider type is still named `AppImageProvider` while dispatching both portable formats.
- **S07.a open cell:** F09 routing, aliases, preview projection and stale/direct-request guards are automated; the real native picker dialog and file-manager drop were not re-exercised for these fixtures. Do not mark those E07.a cells passed. The owner authorized proceeding to S08 with this cell open; X01/X07 and hosted CI remain open.
- **S08 open cells:** signed-index validation used `client::fake`, not a real HTTPS fixture/native enable; the new sources migration ran on fresh databases, not a pre-S08 upgrade (X06); X03 source stop-boundaries, X04 and X07 accessibility are not signed.
- **S09 open cells:** in-app drag-to-install and native Discover interaction are not exercised; icon ingestion/`GET /icons` and malformed-icon fallback are missing; ETag/304, search/pagination and large-generation memory are deferred; mid-generation process-stop and X03/X06 upgrade/X07 are open.
- **S10 implemented; only CI rerun/X05 remain:** QEMU/KVM guests provide M1 GNOME/Mutter Wayland, M3 GNOME Xorg and M4 Plasma/KWin Xorg; the feature-enabled catalog → review → install → launch → removal journey passes in all three, with M2 on the host. Real Nautilus and Dolphin drops of `.flatpak`, `.flatpakref` and `.flatpakrepo` reach the correct bundle/remote/source review. A root-owned system Flatpak copy remained unchanged while the manager installed and removed its user copy. Offline offers, bad signature, changed commit, branches, external ref, GTK window/menu and simulated/real system copies pass. **Owner waiver:** human X07 Orca/usability sign-off was explicitly waived for this S10 pass on 2026-12-13; machine AT-SPI evidence only, never report accessibility as passed. Mid-apply recovery is now implemented and passes: the manager was killed after Flatpak deployed the ref but before the receipt; restart recovery completed the exact receipt once and the second restart made no change (`MID_APPLY_STOP_PASS`). **Still open:** the deferred X05 fresh-session memory series and a green hosted-CI run. The first CI run failed on a missing `desktop-file-validate`; the workflow now installs `desktop-file-utils` and must be rerun.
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
- **S10 VM matrix in progress:** QEMU 11 is extracted under `/tmp/aio-s10/qemu`; the Ubuntu 24.04 cloud base is at `~/.cache/aio-s10/noble-server-cloudimg-amd64.img`. GNOME and Plasma overlays are at `~/.cache/aio-s10/vm-gnome` and `vm-plasma` (SSH ports 2221/2222, QEMU monitor sockets in each directory). Desktop package installs and the guest Rust build were still running when this note was written. No M1/M3/M4 result exists yet; do not record one until a real session and UI run pass.
- Known quirk: the server logs `GET 499` for static assets even when they load; direct curl and screenshots prove delivery. Do not “fix” working assets from that log alone. Activity pages do not auto-refresh; reload to see a plan reach review.

## Next exact action: hosted CI rerun, then S11

The KVM matrix closed M1/M3/M4, native drops, the root system copy and the mid-apply recovery; see [S10-05](docs/plan/evidence.md#s10-05--kvm-desktop-matrix-native-drops-and-root-system-copy) and [S10-06](docs/plan/evidence.md#s10-06--mid-apply-kill-exact-recovery-and-ci-prerequisite). Human X07 usability is owner-waived for this pass; machine AT-SPI evidence only.

Remaining:

- The first hosted CI run (`49014189289`) failed in the default Rust job because `desktop-file-validate` was missing. The workflow now installs `desktop-file-utils`; commit and push this fix, then require a green run.
- X05 fresh-session memory remains deferred to S23 by D15.
- Do not report the waived X07 cell as passed.

Once the pushed CI run is green, S10 is unblocked and S11 can start.

## New-chat resume prompt

```text
Read AGENTS.md, AGENT_CONTEXT.md, project_requirements.md, S10-05 and S10 in
docs/plan/work/02-library.md. E10 passes on M1 GNOME Wayland, M2 KDE Wayland,
M3 GNOME Xorg and M4 Plasma Xorg, including real Nautilus/Dolphin .flatpak/
.flatpakref/.flatpakrepo drops, a root-owned system copy and mid-apply kill/
receipt recovery. Human X07 is owner-waived; X05 is deferred to S23. Push the
workflow fix (`desktop-file-utils`) and require a green hosted CI run before
starting S11. Do not claim the waived X07 cell as passed.
```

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
