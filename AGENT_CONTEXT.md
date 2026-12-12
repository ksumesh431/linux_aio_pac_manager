# AIO PAC Manager — current handoff

**Last updated:** 2026-12-12 · **Phase:** S00–S04 complete · **Next:** S05 AppImage lifecycle.
**Repository state:** checkpoint tag **`s00-s04`** on the S00–S04 commit (see `git log -1`); this checkout has **no git remote**. Inspect `git status` for work after the checkpoint.

## Read in this order

1. [AGENTS.md](AGENTS.md) — non-negotiable process and commands.
2. [project_requirements.md](project_requirements.md) — the 31-line product brief.
3. This page — current state, decisions, blockers and next action.
4. The active work card in [docs/plan/README.md](docs/plan/README.md#delivery-order), its linked sections, and the matching scenario in [docs/plan/13-scenarios.md](docs/plan/13-scenarios.md).
5. [docs/plan/evidence.md](docs/plan/evidence.md) — append-only proof for every card.
6. [docs/plan/02-architecture.md#decision-record](docs/plan/02-architecture.md#decision-record) — D01–D14.

## Current status

| Card | State | Result |
|---|---|---|
| S00 | verified | SQLite/Linux baseline, clean Ubuntu runner, native launch, B0 measured |
| S01 | verified on M2 under owner waiver | Offline shell, preview mode, CSP, 800×560, WebDriver smoke |
| S02 | verified on M2 | XDG root, UI lock, verified pre-migration backup + rotation, receipts, Installed page |
| S03 | verified on M2 | Durable operations journal, review/choice/ack/cancel/reconcile, recovery, Activity UI |
| S04 | verified on M2 for native Drop | Shared staging/classify action, real Dolphin drop to Inspect files, picker handler tests |

**Current checks (last run):** `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` (**41 passed**), `npm run types:check`, `npm run check`, `npm run build`, and `npm run test:desktop` all pass. Native screenshots: `target/e2e/desktop-shell.png`, `desktop-installed.png`, `desktop-activity.png`, `recovery-activity.png`, `native-drop-preview.png`.

**Budget:** active idle shell measured **227.3 MiB median / 241.4 MiB p95** (full 60-sample S03 series; WebKit suspension ~134 MiB); S04's 12-sample delta was **228.7 MiB**. [D14](docs/plan/02-architecture.md#decision-record) **proposes** 232/248 MiB interim ceilings. Do **not** claim the 220 MiB aim is met; owner confirmation is open.

## Decisions and waivers that must survive

- One per-user Linux app; guarded desktop writes; dev web is preview-only.
- One common `apps/<installationKey>/` managed entry per install, with provider-owned bytes where required (Q2).
- Rootless Podman for APX-like profiles, AUR builds in a disposable builder (D05/D06, no provider implementation yet).
- Local search and live network choice only among proven equivalent offers (D08/D09, later cards).
- **S01 waiver (owner, 2026-12-12):** proceed with M2 (KDE Wayland) evidence only; **M1/M3/M4 + Orca remain open** and must never be reported as passed.
- **S04 open cell:** the real native picker dialog was not separately exercised; its post-selection path is covered by `TauriFake`. The real native drop **is** verified.
- **D14 open:** the 220 MiB aim is not met; current proposal is 232 MiB median / 248 MiB p95, recheck at S05/S23.
- No production operation can be created yet: the executor runs `UnavailableProvider`; the submit route lands with S05. This is intentional, not a bug.
- CI has not run on GitHub (no remote); a clean Ubuntu 24.04 container ran the Rust gate. Do not invent a hosted CI result.

## Environment and commands

- PikaOS 4 / Debian sid, x86_64, KDE Plasma 6.7.4 / KWin Wayland (M2), GTK 3.24.52, WebKitGTK 4.1 2.52.5.
- Toolchain PATH: `export PATH="$HOME/.cargo/bin:$HOME/.laravel/bin:$HOME/.local/opt/node/bin:$PATH"`.
- Native e2e needs `tauri-driver` (`~/.cargo/bin/tauri-driver`) and a WebKitWebDriver. The working extracted binary is `/tmp/wkdriver/usr/bin/WebKitWebDriver`; `/tmp` may be cleared. Recreate with:
  `apt-get download webkitgtk-webdriver && dpkg-deb -x webkitgtk-webdriver_*.deb /tmp/wkdriver`.
- `npm run test:desktop` with `WEBKIT_WEBDRIVER=/tmp/wkdriver/usr/bin/WebKitWebDriver` and `TAURI_DRIVER=$HOME/.cargo/bin/tauri-driver`.
- Test fixtures used for S04 are in `/tmp/aio-s04/` (`Clock.AppImage`, `clock.deb`); regenerate from `tests/intake.rs` helpers if missing.
- Known quirk: the server logs `GET 499` for static assets even when they load; direct curl and screenshots prove delivery. Do not “fix” working assets from that log alone.

## Next exact action: S05

Read the [S05 card](docs/plan/work/02-library.md#s05), [AppImage](docs/plan/07-intake.md#appimage), [receipt/launch](docs/plan/03-storage.md#receipt), [install/remove](docs/plan/04-operations.md#install), and [E05](docs/plan/13-scenarios.md#e05).

1. Add the real AppImage provider and replace `UnavailableProvider` in the desktop executor.
2. Add Install from the intake preview, plan/review with the staged SHA-256, then I1–I6: copy to `apps/<installationKey>/payload/app.AppImage`, write the receipt and launch entry, verify identity, and create the installation row atomically with success.
3. Add launch and safe removal (including inventory/export checks), then tests for valid, duplicate, changed, missing-runtime, cancel and interrupted cases.
4. Run the card gate, record evidence, update this page to S05/next. Do not start S06 before S05 passes or is explicitly waived.

## New-chat resume prompt

```text
Read AGENTS.md, AGENT_CONTEXT.md, project_requirements.md, the S05 card in
docs/plan/work/02-library.md, and docs/plan/evidence.md. Continue at S05 only.
First run git status and the current checks; do not redo S00–S04. Use the
installed framework docs and existing patterns. Implement the real AppImage
provider, install-from-preview, launch and safe removal with tests. Do not claim
M1/M3/M4, Orca, hosted CI or 220 MiB as passed. Record real evidence and update
AGENT_CONTEXT.md before handing off.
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
