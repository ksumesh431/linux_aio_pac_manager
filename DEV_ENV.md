# Development environment

Everything below is what `laravel new --rust` + Tauri need on this machine
(PikaOS 4 / Debian sid, x86_64, Wayland + Plasma).

## Toolchain

| Tool | Version | Location |
| --- | --- | --- |
| Rust (rustup, stable) | 1.100.1 (>= 1.99 required) | `~/.cargo/bin` |
| Node.js LTS | 26.15.0 | `~/.local/opt/node` |
| npm | 11.21.3 | symlinked into `~/.local/bin` |
| Laravel CLI | 0.5.3 | `~/.laravel/bin` |
| SQLite | 3.53.4 | system |

`~/.bashrc` adds `~/.cargo/bin`, `~/.laravel/bin`, and `~/.local/opt/node/bin` to `PATH`.
`~/.config/environment.d/10-dev-toolchain.conf` does the same for GUI-launched processes
(the desktop session must be re-logged for that to take effect). Non-interactive shells do
not read either, so export the `PATH` line from `AGENTS.md` in scripts.

System packages (installed with root): `build-essential`, `pkg-config`, `cmake`,
`ninja-build`, `xz-utils`, `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`,
`libsoup-3.0-dev`, `libjavascriptcoregtk-4.1-dev`, `libayatana-appindicator3-dev`,
`librsvg2-dev`, `libxdo-dev`, `libssl-dev`, `patchelf`, `xdg-utils`, `sqlite3`,
`libsqlite3-dev`.

Desktop test tools (WebKitWebDriver, `tauri-driver`, QEMU): run `tests/e2e/setup-lab.sh`. It needs no root and keeps everything in `~/.cache/aio-lab`.

## Database

SQLite, at `storage/app/database.sqlite` in web/server mode. The desktop build
puts its database in the OS app-data directory instead (`~/.local/share/com.kp.aiopacmanager/`),
seeded and migrated automatically on first launch.

## Running

```bash
laravel dev                  # server + queue worker + Vite, http://127.0.0.1:8000
laravel migrate              # run migrations against storage/app/database.sqlite
cargo run --bin desktop      # native Tauri window
```

## Verification

Run from the repository root. Export the toolchain `PATH` first in a
non-interactive shell (see `AGENTS.md`).

```bash
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
npm ci                  # clean setup, or after dependency changes
npm run types:check
npm run check
npm run build           # writes public/build/ used by the desktop binary
cargo build --locked --bin desktop
```

The Rust crate uses SQLite only. Tests default to `DB_CONNECTION=sqlite`; CI
sets `DATABASE_URL=sqlite://target/ci-test.sqlite?mode=rwc` and does not start a
PostgreSQL service. `for_testing` fills in a temporary `APP_KEY` when no `.env`
exists, so CI needs no private environment file.

Desktop launch check (isolated data root so personal app state is untouched):

```bash
XDG_DATA_HOME=$(mktemp -d)/data XDG_CACHE_HOME=$(mktemp -d)/cache \
  ./target/debug/desktop
```

Record the actual session (`XDG_SESSION_TYPE`, desktop, toolkit/Qt version) with
any native result; a headless build is not a substitute for a real window.

## CI baseline (S00)

`.github/workflows/ci.yml` installs the Linux Tauri prerequisites (WebKitGTK
4.1, GTK 3, Soup 3, AppIndicator, DBus, X11/Wayland headers) and runs the Rust
and frontend jobs against SQLite. Runner image and package names can drift;
update the workflow when a clean runner fails to resolve them.

## Build cache

`.cargo/config.toml` points Cargo's intermediate artifacts at the shared Laravel Rust
cache (`~/.cargo/build/laravel-rust`, per the framework's development guide), so `target/`
only holds this app's own binaries and a second checkout reuses compiled dependencies.

- Clean this app only: `cargo clean --workspace`
- Clean every Laravel Rust app's shared artifacts: `cargo clean`
- Preview reclaimed space first: `cargo clean --dry-run`

## Notes

- `crates/laravel-rust-tauri` is a vendored copy of the crate, with its
  `laravel-rust` requirement bumped from `0.1.4` to `0.3.0`. See
  `crates/laravel-rust-tauri/VENDORED.md`.
- `tauri.conf.json` has no `frontendDist`: windows load from the ephemeral
  loopback server that `laravel-rust-tauri` starts inside the Tauri runtime.
  Vite is only used by the browser-based `laravel dev` workflow.
