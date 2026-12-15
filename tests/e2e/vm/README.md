# Desktop VM matrix for X01/E10

These VMs are disposable QEMU/KVM guests used to produce M1/M3/M4 evidence. They
are not part of the release and live under `~/.cache/aio-s10`.

## Base

- Ubuntu 24.04 cloud image: `~/.cache/aio-s10/noble-server-cloudimg-amd64.img`
- QEMU 11 and firmware extracted under `/tmp/aio-s10/qemu`
- GNOME overlay: `~/.cache/aio-s10/vm-gnome` (SSH `127.0.0.1:2221`)
- Plasma overlay: historically `~/.cache/aio-s10/vm-plasma` (SSH `127.0.0.1:2222`); **currently not provisioned** (deleted during S22 disk cleanup). Recreate M4 from a maintained Plasma/KWin Xorg image with exact pinned packages and record the new environment before claiming any M4 cell.

Each overlay was created with `qemu-img create -f qcow2 -F qcow2 -b ...`.
Cloud-init creates user `aio` with SSH key `id_ed25519` and passwordless sudo.

QEMU is started with KVM, `virtio-gpu-pci`, a USB tablet, a user-mode network
forward and a QEMU monitor socket. Use:

```sh
QEMU_MODULE_DIR=/tmp/aio-s10/qemu/root/usr/lib/x86_64-linux-gnu/qemu \
LD_LIBRARY_PATH=/tmp/aio-s10/qemu/root/usr/lib/x86_64-linux-gnu \
  /tmp/aio-s10/qemu/root/usr/bin/qemu-system-x86_64 \
  -L /tmp/aio-s10/qemu/root/usr/share/qemu \
  -bios /tmp/aio-s10/qemu/root/usr/share/qemu/bios-256k.bin \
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
- **M4** — Plasma/KWin Xorg: provision a maintained Plasma/KWin Xorg guest (the historical overlay is gone); SDDM autologin with the `plasma`/X11 session; verify `Type=x11` and `kwin_x11`. Host `startplasma-x11` exists but is not a substitute for the recorded VM cell.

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
