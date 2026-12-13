#!/bin/sh
# Build the disposable AUR recipe fixture used by the S16 lab.
# This fixture contains recipes and metadata only; no package is built here.
set -eu

out=${1:-/tmp/aio-s16/out}
rm -rf "$out"
mkdir -p "$out/snapshots"
cd "$out"

make_recipe() {
    base=$1
    shift
    dir="$out/$base"
    rm -rf "$dir"
    mkdir -p "$dir"
    for file in "$@"; do
        cp "$file" "$dir/"
    done
    tar -czf "$out/snapshots/$base-1.0-1.tar.gz" -C "$out" "$base"
    rm -rf "$dir"
}

# Split-output GTK fixture built only by the disposable builder.
base=desk-clock-aur
mkdir -p "$out/$base"
cat > "$out/$base/PKGBUILD" <<'EOF'
pkgname=('desk-clock-aur' 'desk-clock-aur-extra')
pkgver=1.0
pkgrel=1
pkgdesc="AUR desk clock fixture"
arch=('x86_64')
license=('MIT')
depends=('zenity')
options=('!debug' '!strip')
package_desk-clock-aur() {
  mkdir -p "$pkgdir/usr/bin" "$pkgdir/usr/share/applications" "$pkgdir/usr/share/doc/desk-clock-aur"
  printf '#!/bin/sh\nexec zenity --info --text="AUR desk-clock fixture" --title="AUR desk-clock"\n' > "$pkgdir/usr/bin/desk-clock-aur"
  chmod 755 "$pkgdir/usr/bin/desk-clock-aur"
  printf '[Desktop Entry]\nName=AUR desk-clock\nComment=AUR fixture\nExec=desk-clock-aur\nIcon=clock\nTerminal=false\nType=Application\nCategories=Utility;\n' > "$pkgdir/usr/share/applications/desk-clock-aur.desktop"
  echo fixture > "$pkgdir/usr/share/doc/desk-clock-aur/README"
}
package_desk-clock-aur-extra() {
  mkdir -p "$pkgdir/usr/share/doc/desk-clock-aur-extra"
  echo extra > "$pkgdir/usr/share/doc/desk-clock-aur-extra/README"
}
EOF
cat > "$out/$base/.SRCINFO" <<'EOF'
pkgbase = desk-clock-aur
	pkgdesc = AUR desk clock fixture
	pkgver = 1.0
	pkgrel = 1
	arch = x86_64
	license = MIT
	depends = zenity
	options = !debug
	options = !strip
pkgname = desk-clock-aur
pkgname = desk-clock-aur-extra
EOF
tar -czf "$out/snapshots/$base-1.0-1.tar.gz" -C "$out" "$base"
rm -rf "$out/$base"

# A cyclic pair used to prove the metadata graph is rejected before any build.
for name in desk-clock-aur-cycle-a desk-clock-aur-cycle-b; do
    mkdir -p "$out/$name"
    other=desk-clock-aur-cycle-b
    [ "$name" = desk-clock-aur-cycle-b ] && other=desk-clock-aur-cycle-a
    cat > "$out/$name/PKGBUILD" <<EOF
pkgname=$name
pkgver=1.0
pkgrel=1
pkgdesc="AUR cycle fixture"
arch=('x86_64')
license=('MIT')
depends=('$other')
options=('!debug' '!strip')
package() {
  mkdir -p "\$pkgdir/usr/share/doc/$name"
  echo fixture > "\$pkgdir/usr/share/doc/$name/README"
}
EOF
    cat > "$out/$name/.SRCINFO" <<EOF
pkgbase = $name
	pkgver = 1.0
	pkgrel = 1
	arch = x86_64
	depends = $other
pkgname = $name
EOF
    tar -czf "$out/snapshots/$name-1.0-1.tar.gz" -C "$out" "$name"
    rm -rf "$out/$name"
done

# A recipe with a remote, unpinned source.
name=desk-clock-aur-bad-source
mkdir -p "$out/$name"
cat > "$out/$name/PKGBUILD" <<EOF
pkgname=$name
pkgver=1.0
pkgrel=1
pkgdesc="AUR unpinned source fixture"
arch=('x86_64')
license=('MIT')
source=('https://example.invalid/clock.tar.gz')
options=('!debug' '!strip')
package() {
  mkdir -p "\$pkgdir/usr/share/doc/$name"
  echo fixture > "\$pkgdir/usr/share/doc/$name/README"
}
EOF
cat > "$out/$name/.SRCINFO" <<EOF
pkgbase = $name
	pkgver = 1.0
	pkgrel = 1
	arch = x86_64
	source = https://example.invalid/clock.tar.gz
pkgname = $name
EOF
tar -czf "$out/snapshots/$name-1.0-1.tar.gz" -C "$out" "$name"
rm -rf "$out/$name"

# A recipe with an undeclared extra input.
name=desk-clock-aur-extra-input
mkdir -p "$out/$name"
cat > "$out/$name/PKGBUILD" <<EOF
pkgname=$name
pkgver=1.0
pkgrel=1
pkgdesc="AUR extra input fixture"
arch=('x86_64')
license=('MIT')
options=('!debug' '!strip')
package() {
  mkdir -p "\$pkgdir/usr/share/doc/$name"
  echo fixture > "\$pkgdir/usr/share/doc/$name/README"
}
EOF
cat > "$out/$name/.SRCINFO" <<EOF
pkgbase = $name
	pkgver = 1.0
	pkgrel = 1
	arch = x86_64
pkgname = $name
EOF
echo "not declared" > "$out/$name/extra.txt"
tar -czf "$out/snapshots/$name-1.0-1.tar.gz" -C "$out" "$name"
rm -rf "$out/$name"

# A recipe whose package() fails after review.
name=desk-clock-aur-fail
mkdir -p "$out/$name"
cat > "$out/$name/PKGBUILD" <<EOF
pkgname=$name
pkgver=1.0
pkgrel=1
pkgdesc="AUR failed build fixture"
arch=('x86_64')
license=('MIT')
options=('!debug' '!strip')
build() {
  echo "intentional fixture failure" >&2
  return 1
}
package() {
  mkdir -p "\$pkgdir/usr/share/doc/$name"
  echo fixture > "\$pkgdir/usr/share/doc/$name/README"
}
EOF
cat > "$out/$name/.SRCINFO" <<EOF
pkgbase = $name
	pkgver = 1.0
	pkgrel = 1
	arch = x86_64
pkgname = $name
EOF
tar -czf "$out/snapshots/$name-1.0-1.tar.gz" -C "$out" "$name"
rm -rf "$out/$name"

# A deliberately slow build used to prove interruption cleanup.
name=desk-clock-aur-slow
mkdir -p "$out/$name"
cat > "$out/$name/PKGBUILD" <<EOF
pkgname=$name
pkgver=1.0
pkgrel=1
pkgdesc="AUR slow build fixture"
arch=('x86_64')
license=('MIT')
options=('!debug' '!strip')
build() {
  sleep 30
}
package() {
  mkdir -p "\$pkgdir/usr/share/doc/$name"
  echo fixture > "\$pkgdir/usr/share/doc/$name/README"
}
EOF
cat > "$out/$name/.SRCINFO" <<EOF
pkgbase = $name
	pkgver = 1.0
	pkgrel = 1
	arch = x86_64
pkgname = $name
EOF
tar -czf "$out/snapshots/$name-1.0-1.tar.gz" -C "$out" "$name"
rm -rf "$out/$name"

# A recipe that would collide with the installed pacman slot desk-clock.
name=desk-clock-aur-slot
mkdir -p "$out/$name"
cat > "$out/$name/PKGBUILD" <<'EOF'
pkgname=desk-clock
pkgver=9.9
pkgrel=1
pkgdesc="AUR slot collision fixture"
arch=('x86_64')
license=('MIT')
options=('!debug' '!strip')
package() {
  mkdir -p "$pkgdir/usr/bin"
  printf '#!/bin/sh\nexit 0\n' > "$pkgdir/usr/bin/desk-clock"
  chmod 755 "$pkgdir/usr/bin/desk-clock"
}
EOF
cat > "$out/$name/.SRCINFO" <<'EOF'
pkgbase = desk-clock-aur-slot
	pkgver = 9.9
	pkgrel = 1
	arch = x86_64
pkgname = desk-clock
EOF
tar -czf "$out/snapshots/$name-1.0-1.tar.gz" -C "$out" "$name"
rm -rf "$out/$name"

sha() { sha256sum "$1" | awk '{print $1}'; }
size() { wc -c < "$1" | tr -d ' '; }

entry() {
    base=$1
    version=$2
    outputs=$3
    maintainer=$4
    status=$5
    depends=$6
    file="$out/snapshots/$base-1.0-1.tar.gz"
    printf '    {"pkgbase":"%s","version":"%s","outputs":[%s],"snapshotPath":"snapshots/%s-1.0-1.tar.gz","snapshotSha256":"%s","snapshotBytes":%s,"maintainer":"%s","status":"%s","depends":[%s],"makedepends":[],"checkdepends":[]}' \
        "$base" "$version" "$outputs" "$base" "$(sha "$file")" "$(size "$file")" "$maintainer" "$status" "$depends"
}

{
    echo '{'
    echo '  "schema": 1,'
    echo '  "packages": ['
    entry desk-clock-aur 1.0-1 '"desk-clock-aur","desk-clock-aur-extra"' fixture active '"zenity"'; echo ','
    entry desk-clock-aur-cycle-a 1.0-1 '"desk-clock-aur-cycle-a"' fixture active '"desk-clock-aur-cycle-b"'; echo ','
    entry desk-clock-aur-cycle-b 1.0-1 '"desk-clock-aur-cycle-b"' fixture active '"desk-clock-aur-cycle-a"'; echo ','
    entry desk-clock-aur-bad-source 1.0-1 '"desk-clock-aur-bad-source"' fixture active ''; echo ','
    entry desk-clock-aur-extra-input 1.0-1 '"desk-clock-aur-extra-input"' fixture active ''; echo ','
    entry desk-clock-aur-fail 1.0-1 '"desk-clock-aur-fail"' fixture active ''; echo ','
    entry desk-clock-aur-slow 1.0-1 '"desk-clock-aur-slow"' fixture active ''; echo ','
    # Deliberately wrong pin for the changed-snapshot negative.
    printf '    {"pkgbase":"desk-clock-aur-changed","version":"1.0-1","outputs":["desk-clock-aur-changed"],"snapshotPath":"snapshots/desk-clock-aur-changed-1.0-1.tar.gz","snapshotSha256":"%s","snapshotBytes":1,"maintainer":"fixture","status":"active","depends":[],"makedepends":[],"checkdepends":[]}\n' "$(printf '0%.0s' $(seq 1 64))"
    echo '  ]'
    echo '}'
} > "$out/index.json.tmp"

# The changed-snapshot fixture reuses the valid recipe content with a wrong pin.
sed 's/desk-clock-aur-changed-1.0-1.tar.gz/desk-clock-aur-1.0-1.tar.gz/' "$out/index.json.tmp" > "$out/index.json"
rm "$out/index.json.tmp"
echo "AUR fixture written to $out"
