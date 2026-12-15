# Vendored: laravel-rust-tauri

Upstream: https://github.com/n7olkachev/laravel-rust-tauri (crate `laravel-rust-tauri` 0.1.1, MIT).

Why it is vendored instead of pulled from crates.io:

- The published crate declares `laravel-rust = "0.1.4"`, which resolves to `0.1.x`.
  This application uses `laravel-rust = "0.3"`, and two different `laravel-rust`
  versions in one binary are incompatible (different `ServiceProvider`, `Inject`,
  `Router` traits/types).
- The framework compatibility change is the `laravel-rust` requirement in
  `Cargo.toml` (`[dependencies]` and `[dev-dependencies]`): `0.1.4` -> `0.3.0`.
- The crate compiles against `laravel-rust` 0.3.0 (`cargo check --lib` and
  the desktop binary both build). S22 adds one local packaging hardening patch:
  `storage.rs` sets newly created per-user storage directories to mode `0700`
  (previously they inherited the process umask under an already private data
   root). S23 adds `Desktop::configure_main_webview` so Linux WebKit settings
   can be applied before the initial navigation.

When upstream publishes a release that depends on `laravel-rust` 0.3, switch
`Cargo.toml` back to `laravel-rust-tauri = "0.1"` and delete this directory.
