# Flatpak lab fixtures

These fixtures are disposable and live under `/tmp/aio-s10`. They are never
committed. Recreate them with a signed OpenPGP key and `flatpak build-init` /
`build-finish` / `build-export` / `build-sign` / `build-update-repo`.

## Base fixture

`tests/fixtures/flatpak/build-fixture.sh DIR` builds this fixture and writes
`DIR/env.sh`. Add `--bump KIND` to publish a newer commit of the app:

| Kind | The new version |
|---|---|
| `plain` | changes only the app |
| `permission` | also asks for the network |
| `runtime` | needs a runtime that is not installed |
| `shared` | comes with a new version of the installed runtime |
| `older` | is dated before the installed one |
| `unsigned` | has no signature |
| `phrases` | is of `org.example.Phrases` and its translations |

`bin/wait` in Clock stays open until it is stopped; the other programs end at
once. To run the lab tests that need only this fixture:

```sh
lab="${AIO_LAB_ROOT:-$HOME/.cache/aio-lab}/flatpak"
tests/fixtures/flatpak/build-fixture.sh "$lab"
( . "$lab/env.sh"; cargo test --locked --features flatpak --test flatpak -- --ignored --test-threads=1 )
```

`a_real_gtk_bundle_opens_one_window_and_one_native_menu_entry` also needs the
GTK fixture below, which is still built by hand.

It contains:

- `org.example.Platform/x86_64/master` runtime with a static launch probe.
- `org.example.Clock/x86_64/master` and `beta` app branches, a
  `clock.flatpak` bundle and `clock.flatpakref`.
- `org.example.Phrases/x86_64/master` with its own `org.example.Phrases.Locale`
  extension, like most Flathub apps.
- Signed summary and refs; isolated `GNUPGHOME` and a `fixture` user remote.
- `fixture.flatpakrepo` points at the same repository with the public key.

## GTK fixture (`/tmp/aio-s10/gtkfixture`)

- `org.example.GtkPlatform/x86_64/master` copies the dynamic-loader and GTK
  dependency closure (`ldd` of the app), fonts, fontconfig, XKB and the GTK
  runtime data under `runtime/usr`.
- `org.example.GtkClock/x86_64/master` is a small GTK 3 window. Its metadata
  grants `wayland`, `fallback-x11` and `ipc` and sets
  `FONTCONFIG_PATH=/usr/share/fontconfig` and `XDG_DATA_DIRS=/usr/share`.
- `app/export/share/applications/org.example.GtkClock.desktop` is the single
  native menu export; the app also has a matching icon.
- Signed summary/refs and a `gtkfixture` user remote.

Build the GTK app with:

```sh
gcc -O2 -o gtk-clock main.c $(pkg-config --cflags --libs gtk+-3.0)
```

Copy the `ldd` closure into `runtime/usr/lib/x86_64-linux-gnu`, put
`ld-linux-x86-64.so.2` in `runtime/usr/lib64`, and copy
`/usr/share/X11/xkb`, fonts, fontconfig and `/usr/share/glib-2.0`.

## Running the lab tests

```sh
export PKG_CONFIG_PATH=/tmp/aio-s10/pc
export LIBRARY_PATH=/tmp/aio-s10/root/usr/lib/x86_64-linux-gnu
export LD_LIBRARY_PATH=/tmp/aio-s10/root/usr/lib/x86_64-linux-gnu
export RUSTFLAGS="-L /tmp/aio-s10/root/usr/lib/x86_64-linux-gnu"
export XDG_DATA_HOME=/tmp/aio-s10/userdata
export XDG_CONFIG_HOME=/tmp/aio-s10/userconfig
cargo test --features flatpak --test flatpak -- --ignored --nocapture
```

The native UI journey uses the GTK fixture:

```sh
AIO_E2E_XDG_ROOT=/tmp/aio-s10/uie2e \
AIO_FLATPAK_REMOTE=gtkfixture \
AIO_FLATPAK_REF=app/org.example.GtkClock/x86_64/master \
AIO_FLATPAK_RUNTIME=runtime/org.example.GtkPlatform/x86_64/master \
AIO_FLATPAK_REPO_URL=file:///tmp/aio-s10/gtkfixture/repo/ \
npm run test:desktop:flatpak
```

The UI test seeds one reviewed Flatpak source row after migrations, then uses
only the normal catalog, review, launch, Installed and removal UI. It checks the
exact user ref, one native menu entry, the shared runtime, and screenshots under
`target/e2e/flatpak-*.png`.
