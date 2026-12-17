#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)
TARBALL="$ROOT/dist/build/aio-pac-manager-$VERSION-root.tar.gz"
IMAGE=${AIO_ARCH_IMAGE:-localhost/aio-arch-test:dev}

if [ ! -f "$TARBALL" ]; then
    echo "missing staged root tarball: $TARBALL" >&2
    exit 1
fi
SHA=$(sha256sum "$TARBALL" | cut -d' ' -f1)
WORK="$ROOT/dist/build/arch"
OUT="$ROOT/dist/.arch-out"
rm -rf "$WORK" "$OUT"
mkdir -p "$WORK" "$OUT"
cp "$TARBALL" "$WORK/aio-pac-manager-$VERSION-root.tar.gz"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@ROOT_TAR_SHA256@/$SHA/g" \
    "$ROOT/packaging/PKGBUILD.in" > "$WORK/PKGBUILD"

podman run --rm --network host --user 0:0 \
    -v "$WORK:/input:ro" \
    -v "$OUT:/output:rw" \
    "$IMAGE" \
    bash -euo pipefail -c '
        if ! command -v fakeroot >/dev/null 2>&1; then
            pacman -Sy --noconfirm fakeroot >/dev/null
        fi
        id builder >/dev/null 2>&1 || useradd -m builder
        rm -rf /tmp/aio-arch && mkdir -p /tmp/aio-arch
        cp /input/PKGBUILD /input/*.tar.gz /tmp/aio-arch/
        chown -R builder:builder /tmp/aio-arch
        su - builder -c "cd /tmp/aio-arch && makepkg --noconfirm --nodeps"
        cp /tmp/aio-arch/*.pkg.tar.zst /output/
    '
mv "$OUT"/*.pkg.tar.zst "$ROOT/dist/"
rmdir "$OUT"
echo "built $(ls "$ROOT"/dist/*.pkg.tar.zst | xargs -n1 basename)"
