# S11 rootless GUI guest fixture

The test image is built from the pinned Ubuntu 24.04 OCI base and contains
GTK 3, Qt 5 and both a portal-free file dialog fixture (`zenity`) and a QML
window (`qmlscene`). It contains no host package database, home or session.

```sh
podman build -t localhost/aio-gui-test:dev tests/fixtures/guest
podman save -o aio-gui-test.tar localhost/aio-gui-test:dev
```

Pinned references used by `resources/guest-profiles/ubuntu-24.04-gui-test.json`:

- base: `docker.io/library/ubuntu@sha256:b7521181b30c566b297c6b60a0a59124213353c05552c67c76285ffef2866486`
- test image: `sha256:89c3d4d35c482b8cfd9f15e13523da2da6dea481aa8bdde3634a6356ce97297e`
- test image reference: `localhost/aio-gui-test:dev`

The image was tested under rootless Podman 5.8.6 on M2 and Podman 4.9.3 in the
M1/M3/M4 guests. Wayland launches mount only the browser/application Wayland
socket; X11 launches mount the X11 socket and authorization plus the IPC
namespace required by Mesa's XShm path.
