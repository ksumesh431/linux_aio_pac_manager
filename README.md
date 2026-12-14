# AIO PAC Manager

A lightweight, per-user Linux desktop app for installing, launching, and removing applications in one place — across Flatpak, AppImage, portable archives, and distribution packages — without touching the host's package manager or mixing distribution package databases.

## What it does

- Drag a package file onto Applications or choose it in the picker, review exactly what will be installed and where before anything runs, then install, launch, and remove from one library.
- Every managed install gets one predictable directory, a launch entry, and a receipt; removal affects only that verified manager-owned copy.
- Supports typed package sources and local files: Flatpak, AppImage, portable tar (`.tar`, `.tgz`, `.txz`, `.tar.zst`, `.tar.bz2`), Debian/Ubuntu APT, Fedora DNF5/RPM, Arch pacman, AUR, Alpine apk, Void XBPS, and Slackware pkgtools.
- Foreign-distribution apps run in isolated rootless Podman profiles; AUR recipes build in a disposable unprivileged builder.
- Works with GTK and Qt apps under GNOME/Mutter and KDE/KWin, on both Wayland and X11.

## Status

Active development, pre-release. Implementation and local verification are complete through S19: AppImage, portable tar, Flatpak (feature-gated), Debian, Ubuntu, Fedora, Arch, AUR, Alpine, Void XBPS, Slackware, catalog source grouping, durable operations and recovery, and desktop integration. Local fuzzy search (S20), network-aware default install (S21), and the installable release (S22) are next. Updates, advisories, CLI, and Open With are Phase 2 and not yet implemented; the signed popular directory is deferred.

Exact verified scope, open cells, and waivers live in [AGENT_CONTEXT.md](AGENT_CONTEXT.md) and [docs/plan/evidence.md](docs/plan/evidence.md).

## How it's built

Rust backend (Laravel for Rust 0.3 + SQLite), Tauri v2 desktop shell using the system WebView, and a React 19 + Inertia v3 + TypeScript + Tailwind v4 frontend. One codebase, two entry points:

- `src/bin/desktop.rs` — the native app; stores its database under the OS app-data directory and serves built assets from `public/build`.
- `src/main.rs` — the browser workflow via `laravel dev`; preview-only and cannot manage the machine.

## Running it

Prerequisites and toolchain paths are in [DEV_ENV.md](DEV_ENV.md).

```sh
npm ci
npm run build              # writes public/build, required by the desktop binary
cargo run --bin desktop    # native app

laravel dev                # browser preview at http://127.0.0.1:8000
```

## Checks

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
npm run types:check
npm run check
```

Desktop end-to-end tests (`npm run test:desktop` and the per-format lifecycle scripts) need `tauri-driver` and a WebKitWebDriver; see [DEV_ENV.md](DEV_ENV.md) and [AGENTS.md](AGENTS.md).

## Docs

- [Product requirements](project_requirements.md)
- [Implementation plan and delivery order](docs/plan/README.md)
- [Architecture and decision record](docs/plan/02-architecture.md)
- [Evidence ledger](docs/plan/evidence.md)
- [Current handoff](AGENT_CONTEXT.md)
- [Development environment](DEV_ENV.md)

## License

MIT — see [LICENSE.md](LICENSE.md).
