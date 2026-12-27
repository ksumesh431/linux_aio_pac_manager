# AIO PAC Manager

A lightweight, per-user Linux desktop app for finding, installing, launching and removing applications from one place — with one consistent library, preview/review flow and removal path.

It is **not** a replacement package manager. Matching-family packages install natively through the host package manager after the normal system authorization prompt; foreign-family packages run in automatically provisioned rootless Podman guests. Flatpak, AppImage and portable tar archives use their own providers.

## What it does

- Drop or pick a package/archive, review the exact plan and source, then install with one confirmation and live status/output.
- Install, launch, check and remove from one library, with predictable per-install directories, receipts and desktop/menu integration.
- Supported inputs: Flatpak (bundle, `.flatpakref`, `.flatpakrepo` and remotes), AppImage, portable tar, and Debian/Ubuntu APT, Fedora DNF5/RPM, Arch pacman, AUR (development setup only), Alpine apk, Void XBPS and Slackware pkgtools packages.
- Hybrid runtime (D40): native host installs for matching packages; persistent integrated guests for foreign packages, with automatic official-repository resolution and pinned keys.
- Source management, catalog browsing, local fuzzy search, source grouping and network-aware default selection.
- GTK and Qt apps under GNOME/Mutter and KDE/KWin, Wayland and X11.

## Status

**v0.1.1** — apps that another tool updated, changed or removed can be opened, checked and removed again, local packages install on Fedora 43, and guest apps install on Fedora and from Arch packages. The S23 certification work, release notes, known limitations and evidence are recorded in the repository; production packages are built, signed and published by the protected GitHub Actions release workflow.

Not included yet: Snap (S24–S26), installing app updates from inside the manager (S28–S29), and the signed Popular directory (S18, deferred after S36). Accessibility/Orca is owner-accepted and not claimed as passed. See [AGENT_CONTEXT.md](AGENT_CONTEXT.md) and the [evidence ledger](docs/plan/evidence.md) for exact verified scope and open cells.

## How it's built

Rust backend (Laravel for Rust + SQLite), Tauri v2 desktop shell using the system WebView, and React 19 + Inertia v3 + TypeScript + Tailwind v4 for the UI. **No Electron.**

- `src/bin/desktop.rs` — native app (per-user database, local assets).
- `src/main.rs` — browser preview via `laravel dev`; preview-only and cannot manage the machine.

## Install and run

Prebuilt packages and verification instructions are published on GitHub Releases (see [docs/RELEASING.md](docs/RELEASING.md)). For local development, prerequisites are in [DEV_ENV.md](DEV_ENV.md):

```sh
npm ci
npm run build              # writes public/build, required by the desktop binary
cargo run --bin desktop    # native app

laravel dev                # browser preview at http://127.0.0.1:8000
```

## Checks

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
npm run types:check
npm run check
npm run build
```

Desktop end-to-end tests need `tauri-driver` and a WebKitWebDriver; see [DEV_ENV.md](DEV_ENV.md) and [AGENTS.md](AGENTS.md).

## Docs

- [Product requirements](project_requirements.md)
- [Implementation plan and delivery order](docs/plan/README.md)
- [Architecture and decision record](docs/plan/02-architecture.md)
- [Evidence ledger](docs/plan/evidence.md)
- [Current handoff](AGENT_CONTEXT.md)
- [Release procedure](docs/RELEASING.md)
- [Development environment](DEV_ENV.md)

## License

MIT — see [LICENSE.md](LICENSE.md).
