#!/bin/sh
# Build the disposable signed Arch pacman fixtures used by the S15 lab.
# Run inside an Arch container with this file mounted at /fixture/build-fixture.sh.
set -eu

out=${1:-/work/out}
rm -rf "$out"
mkdir -p "$out/gnupg" "$out/clean" "$out/mismatch" "$out/bad" "$out/local" "$out/aur" "$out/package-files"
chmod 700 "$out/gnupg"
export GNUPGHOME="$out/gnupg"

gpg --batch --passphrase '' --quick-generate-key "Arch Fixture <arch@example.invalid>" rsa2048 sign never >/dev/null 2>&1
key=$(gpg --list-keys --with-colons | awk -F: '/^fpr:/{print $10; exit}')
echo "$key" > "$out/arch-key.id"
gpg --armor --export "$key" > "$out/arch-public.asc"

wrong_home="$out/wrong-gnupg"
mkdir -p "$wrong_home"
chmod 700 "$wrong_home"
GNUPGHOME="$wrong_home" gpg --batch --passphrase '' --quick-generate-key "Wrong Arch Fixture <wrong@example.invalid>" rsa2048 sign never >/dev/null 2>&1
wrong=$(GNUPGHOME="$wrong_home" gpg --list-keys --with-colons | awk -F: '/^fpr:/{print $10; exit}')
echo "$wrong" > "$out/wrong-key.id"

build_package() {
    dir=$1 name=$2 version=$3 release=$4 epoch=$5 arch=$6 depends=$7 conflicts=$8 kind=$9
    work="$out/build/$name-$epoch"
    rm -rf "$work"
    mkdir -p "$work"
    {
        echo "pkgname=$name"
        echo "pkgver=$version"
        echo "pkgrel=$release"
        if [ "$epoch" != "0" ]; then echo "epoch=$epoch"; fi
        echo "pkgdesc=\"$name Arch fixture\""
        echo "arch=(\"$arch\")"
        echo "license=(\"MIT\")"
        if [ -n "$depends" ]; then
            echo -n "depends=("
            for item in $depends; do echo -n " \"$item\""; done
            echo " )"
        fi
        if [ -n "$conflicts" ]; then
            echo -n "conflicts=("
            for item in $conflicts; do echo -n " \"$item\""; done
            echo " )"
        fi
        echo "options=(\"!debug\" \"!strip\")"
        echo 'package() {'
        echo '  mkdir -p "$pkgdir/usr/bin" "$pkgdir/usr/share/applications" "$pkgdir/usr/share/doc/'"$name"'"'
        if [ "$kind" = "qt" ]; then
            echo '  mkdir -p "$pkgdir/usr/share/'"$name"'"'
            echo '  printf '"'"'from PyQt6.QtWidgets import QApplication, QLabel\nimport sys\napp = QApplication(sys.argv)\nlabel = QLabel("Arch Qt desk-clock fixture")\nlabel.resize(420, 180)\nlabel.show()\nsys.exit(app.exec())\n'"'"' > "$pkgdir/usr/share/'"$name"'/clock.py"'
            echo '  printf '"'"'[Desktop Entry]\nName=Arch %s\nComment=Arch fixture\nExec=python3 /usr/share/%s/clock.py\nIcon=clock\nTerminal=false\nType=Application\nCategories=Utility;\n'"'"' "'"$name"'" "'"$name"'" > "$pkgdir/usr/share/applications/'"$name"'.desktop"'
        else
            echo '  printf '"'"'#!/bin/sh\nexec zenity --info --text="Arch %s fixture" --title="Arch %s"\n'"'"' "'"$name"'" "'"$name"'" > "$pkgdir/usr/bin/'"$name"'"'
            echo '  chmod 755 "$pkgdir/usr/bin/'"$name"'"'
            echo '  printf '"'"'[Desktop Entry]\nName=Arch %s\nComment=Arch fixture\nExec=%s\nIcon=clock\nTerminal=false\nType=Application\nCategories=Utility;\n'"'"' "'"$name"'" "'"$name"'" > "$pkgdir/usr/share/applications/'"$name"'.desktop"'
        fi
        echo '  echo fixture > "$pkgdir/usr/share/doc/'"$name"'/README"'
        echo '}'
    } > "$work/PKGBUILD"
    chown -R nobody "$out/build"
    case "$arch" in
        any) carch=x86_64 ;;
        *) carch=$arch ;;
    esac
    ( cd "$work" && runuser -u nobody -- env HOME="$out" CARCH="$carch" makepkg --nodeps --noconfirm --ignorearch >/dev/null 2>&1 )
    file=$(find "$work" -maxdepth 1 -name '*.pkg.tar.zst' -print -quit)
    if [ -z "$file" ]; then
        echo "makepkg produced no package for $name" >&2
        exit 1
    fi
    cp "$file" "$out/package-files/"
}

build_package "$out/build" desk-clock 1.2.3 1 1 x86_64 zenity "" gtk
build_package "$out/build" desk-clock-noarch 1.0 1 0 any zenity "" gtk
build_package "$out/build" desk-clock-missing 1.0 1 0 x86_64 missing-fixture-lib "" gtk
build_package "$out/build" desk-clock-conflict 1.0 1 0 x86_64 "" filesystem gtk
build_package "$out/build" desk-clock-qt 1.0 1 0 x86_64 python-pyqt6 "" qt
build_package "$out/build" desk-clock-epoch 2.0.0 1 2 x86_64 zenity "" gtk
build_package "$out/build" desk-clock-arm 1.0 1 0 aarch64 zenity "" gtk
rm -f "$out/package-files/desk-clock-arm-1.0-1-x86_64.pkg.tar.zst"
build_package "$out/build" glibc 99.0 1 0 x86_64 "" "" gtk

# A local-only epoch-2 build with the same package name as the repository.
build_package "$out/build" desk-clock 2.0.0 1 2 x86_64 zenity "" gtk
cp "$out/package-files/desk-clock-2:2.0.0-1-x86_64.pkg.tar.zst" "$out/local/"
cp "$out/package-files/desk-clock-conflict-1.0-1-x86_64.pkg.tar.zst" "$out/local/"

sign_package() {
    file=$1 home=$2
    GNUPGHOME="$home" gpg --batch --yes --detach-sign --local-user "$(GNUPGHOME="$home" gpg --list-keys --with-colons | awk -F: '/^fpr:/{print $10; exit}')" "$file"
}

make_repo() {
    repo=$1 home=$2 signer=$3
    dest=$4
    shift 4
    mkdir -p "$dest"
    for file in "$@"; do
        base=$(basename "$file")
        cp "$file" "$dest/$base"
        sign_package "$dest/$base" "$home"
    done
    ( cd "$dest" && GNUPGHOME="$home" repo-add --sign --key "$signer" fixture.db.tar.gz ./*.pkg.tar.zst >/dev/null )
    cp --remove-destination "$dest/fixture.db.tar.gz" "$dest/fixture.db"
    cp --remove-destination "$dest/fixture.db.tar.gz.sig" "$dest/fixture.db.sig"
    cp --remove-destination "$dest/fixture.files.tar.gz" "$dest/fixture.files" 2>/dev/null || true
    cp --remove-destination "$dest/fixture.files.tar.gz.sig" "$dest/fixture.files.sig" 2>/dev/null || true
}

clean_dir="$out/clean/fixture/os/x86_64"
make_repo fixture "$out/gnupg" "$key" "$clean_dir" \
    "$out/package-files/desk-clock-1:1.2.3-1-x86_64.pkg.tar.zst" \
    "$out/package-files/desk-clock-noarch-1.0-1-any.pkg.tar.zst" \
    "$out/package-files/desk-clock-missing-1.0-1-x86_64.pkg.tar.zst" \
    "$out/package-files/desk-clock-conflict-1.0-1-x86_64.pkg.tar.zst" \
    "$out/package-files/desk-clock-qt-1.0-1-x86_64.pkg.tar.zst" \
    "$out/package-files/desk-clock-epoch-2:2.0.0-1-x86_64.pkg.tar.zst"

mismatch_dir="$out/mismatch/fixture/os/x86_64"
make_repo fixture "$out/gnupg" "$key" "$mismatch_dir" \
    "$out/package-files/desk-clock-1:1.2.3-1-x86_64.pkg.tar.zst" \
    "$out/package-files/glibc-99.0-1-x86_64.pkg.tar.zst"

# The database is signed by the pinned key but the package is signed by another
# valid key, so a source that pins only the first key must reject the package.
bad_dir="$out/bad/fixture/os/x86_64"
mkdir -p "$bad_dir"
cp "$out/package-files/desk-clock-1:1.2.3-1-x86_64.pkg.tar.zst" "$bad_dir/"
sign_package "$bad_dir/desk-clock-1:1.2.3-1-x86_64.pkg.tar.zst" "$wrong_home"
( cd "$bad_dir" && GNUPGHOME="$out/gnupg" repo-add --sign --key "$key" fixture.db.tar.gz "./desk-clock-1:1.2.3-1-x86_64.pkg.tar.zst" >/dev/null )
cp --remove-destination "$bad_dir/fixture.db.tar.gz" "$bad_dir/fixture.db"
cp --remove-destination "$bad_dir/fixture.db.tar.gz.sig" "$bad_dir/fixture.db.sig"
cp --remove-destination "$bad_dir/fixture.files.tar.gz" "$bad_dir/fixture.files" 2>/dev/null || true
cp --remove-destination "$bad_dir/fixture.files.tar.gz.sig" "$bad_dir/fixture.files.sig" 2>/dev/null || true

# The same package compressed with every claimed Arch suffix.
variant="$out/package-files/desk-clock-1:1.2.3-1-x86_64.pkg.tar.zst"
zstd -dc "$variant" | xz -c > "$out/package-files/desk-clock-1:1.2.3-1-x86_64.pkg.tar.xz"
zstd -dc "$variant" | gzip -c > "$out/package-files/desk-clock-1:1.2.3-1-x86_64.pkg.tar.gz"
zstd -dc "$variant" | bzip2 -c > "$out/package-files/desk-clock-1:1.2.3-1-x86_64.pkg.tar.bz2"

# A truncated package and a package whose filename disagrees with .PKGINFO.
head -c 1200 "$out/package-files/desk-clock-1:1.2.3-1-x86_64.pkg.tar.zst" > "$out/package-files/desk-clock-truncated.pkg.tar.zst"
cp "$out/package-files/desk-clock-1:1.2.3-1-x86_64.pkg.tar.zst" "$out/package-files/desk-clock-9.9.9-1-x86_64.pkg.tar.zst"

# An AUR-style recipe snapshot and a raw PKGBUILD.
mkdir -p "$out/aur/desk-clock-aur"
printf 'pkgname=desk-clock-aur\npkgver=1.0\npkgrel=1\npkgdesc="AUR recipe fixture"\narch=("x86_64")\n' > "$out/aur/desk-clock-aur/PKGBUILD"
printf '# Generated by makepkg\npkgname = desk-clock-aur\npkgver = 1.0-1\npkgdesc = AUR recipe fixture\narch = x86_64\n' > "$out/aur/desk-clock-aur/.SRCINFO"
( cd "$out/aur" && tar -czf desk-clock-aur.tar.gz desk-clock-aur )
cp "$out/aur/desk-clock-aur/PKGBUILD" "$out/aur/PKGBUILD"

echo "$key" > "$out/arch-key.id"
echo "fixture key: $key"
echo "wrong key:   $wrong"
