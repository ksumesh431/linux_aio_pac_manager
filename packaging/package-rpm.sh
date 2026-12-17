#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)
TARBALL="$ROOT/dist/build/aio-pac-manager-$VERSION-root.tar.gz"
IMAGE=${AIO_RPM_IMAGE:-localhost/aio-fedora-test:dev}

if [ ! -f "$TARBALL" ]; then
    echo "missing staged root tarball: $TARBALL" >&2
    exit 1
fi
sed "s/@VERSION@/$VERSION/g" "$ROOT/packaging/aio-pac-manager.spec.in" > "$ROOT/dist/build/aio-pac-manager.spec"

# Create the output directory as the host user: rootful Podman creates
# root-owned files inside the bind mount, but keeping the directory itself
# host-owned lets the unprivileged script move and remove the built RPM.
rm -rf "$ROOT/dist/x86_64"
mkdir -p "$ROOT/dist/x86_64"

podman run --rm --network host \
    -v "$ROOT/dist:/work:rw" \
    -w /work \
    "$IMAGE" \
    bash -euo pipefail -c '
        dnf install -y --setopt=install_weak_deps=False rpm-build >/dev/null
        rm -rf /tmp/aio-rpmbuild
        mkdir -p /tmp/aio-rpmbuild/{BUILD,RPMS,SOURCES,SPECS,SRPMS}
        cp /work/build/aio-pac-manager-'"$VERSION"'-root.tar.gz /tmp/aio-rpmbuild/SOURCES/
        rpmbuild -bb --define "_topdir /tmp/aio-rpmbuild" --define "_rpmdir /work" /work/build/aio-pac-manager.spec
    '
RPM=$(find "$ROOT/dist/x86_64" -maxdepth 1 -name '*.rpm' -print | head -1)
if [ -z "$RPM" ]; then
    echo "rpmbuild produced no package" >&2
    exit 1
fi
mv "$RPM" "$ROOT/dist/"
rmdir "$ROOT/dist/x86_64"
echo "built $(basename "$RPM")"
