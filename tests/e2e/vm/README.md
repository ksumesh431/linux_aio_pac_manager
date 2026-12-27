# Desktop VM matrix for X01/E10

These VMs are disposable QEMU/KVM guests used to produce M1/M3/M4 evidence. They
are not part of the release and live under `~/.cache/aio-s10`.

## Base

- Ubuntu 24.04 cloud image: `~/.cache/aio-s10/noble-server-cloudimg-amd64.img`
- QEMU and its firmware: run `tests/e2e/setup-lab.sh`, then use `qemu-system-x86_64` from the lab folder (or the system one, if the script reports that)
- GNOME overlay: `~/.cache/aio-s10/vm-gnome` (SSH `127.0.0.1:2221`)
- Plasma overlay: S23 provisioned `~/.cache/aio-s10/vm-s23-plasma/disk.qcow2` (SSH `127.0.0.1:2222`, same lab SSH identity as the GNOME base). It uses Ubuntu 24.04.5 with Plasma 5.27.12/KWin 5.27.11 Xorg and Dolphin 23.08.5. It is a separate overlay backed by the GNOME lab disk; leave the backing disk read-only while the Plasma overlay is in use.

Each overlay was created with `qemu-img create -f qcow2 -F qcow2 -b ...`.
Cloud-init creates user `aio` with SSH key `id_ed25519` and passwordless sudo.

QEMU is started with KVM, `virtio-gpu-pci`, a USB tablet, a user-mode network
forward and a QEMU monitor socket. Use:

```sh
. "${AIO_LAB_ROOT:-$HOME/.cache/aio-lab}/env.sh"
qemu-system-x86_64 \
  -machine q35,accel=kvm -cpu host -smp 4 -m 6144 \
  -drive file=.../disk.qcow2,if=virtio,format=qcow2 \
  -drive file=.../seed.img,if=virtio,format=raw \
  -netdev user,id=net0,hostfwd=tcp:127.0.0.1:2221-:22 \
  -device virtio-net-pci,netdev=net0,romfile= \
  -device virtio-gpu-pci,id=gpu0 -device qemu-xhci -device usb-tablet \
  -display none -monitor unix:.../monitor.sock,server,nowait
```

## Sessions

- **M1** — GNOME/Mutter Wayland: `/etc/gdm3/custom.conf` with
  `WaylandEnable=true`, autologin `aio`, then `loginctl` must report
  `Type=wayland`.
- **M3** — GNOME/Mutter Xorg: same VM, `WaylandEnable=false`, restart GDM, then
  `loginctl` must report `Type=x11`.
- **M4** — Plasma/KWin Xorg: SDDM autologin with the `plasma.desktop`/X11 session. On Ubuntu, `/etc/X11/default-display-manager` must also name `/usr/bin/sddm`. Verify `Type=x11`, `Desktop=KDE`, `kwin_x11`, and an unlocked screen before sending OS input. Starting the host's `startplasma-x11` command alone is not a matrix result.

## Guest app build

`guest-build-setup.sh` installs the WebKitGTK/Tauri/Flatpak development
packages, Rust 1.100, `tauri-driver`, `webkit2gtk-driver`, `ydotool`, `xdotool`,
`grim` and `wmctrl`, then builds the feature-enabled desktop binary.

The signed Flatpak fixture repositories are copied to `/tmp/aio-s10/fixture` and
`/tmp/aio-s10/gtkfixture` with the same paths used on the host. The UI runner
adds the `fixture`/`gtkfixture` user remotes, installs the shared runtimes and
runs `tests/e2e/flatpak_lifecycle.py` with the guest binary.

## Native drags

Use input at the OS level, not synthetic DOM events:

- Xorg sessions: `xdotool`/`ydotool` drag from Nautilus/Dolphin.
- Wayland sessions: `ydotool` (uinput) or QEMU monitor absolute pointer events,
  with a real Nautilus/Dolphin source window.

Capture the guest screen through the QEMU monitor (`screendump`) or through
WebDriver for manager views. Record the session type, compositor, file manager
and portal in the evidence.
