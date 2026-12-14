#!/bin/sh
# Build the disposable signed Alpine apk fixtures used by the S17 lab.
# Run inside an Alpine container with this file mounted at /fixture/build-fixture.sh.
set -eu

out=${1:-/work/out}
mkdir -p "$out"
find "$out" -mindepth 1 -delete
mkdir -p "$out/packages" "$out/clean" "$out/mismatch" "$out/bad" "$out/local" "$out/package-files"
chmod 755 "$out"

apk add --no-cache --quiet alpine-sdk openssl zip >/dev/null 2>&1
adduser -D -u 1000 -s /bin/sh builder 2>/dev/null || true
addgroup builder abuild 2>/dev/null || true
chown -R builder "$out"

# A fixture key generated with the native tool. abuild-keygen writes the
# private key to the builder home and the matching public key to /etc/apk/keys.
su builder -c 'abuild-keygen -a -n' >/dev/null 2>&1
key=$(ls /home/builder/.abuild/*.rsa.pub | head -1)
private=$(ls /home/builder/.abuild/*.rsa | head -1)
cp "$key" /etc/apk/keys/
chmod 644 /etc/apk/keys/*.pub
apk update >/dev/null 2>&1
echo "$(basename "$key")" > "$out/alpine-key.id"
cp "$key" "$out/alpine-public.pem"

wrong_home="/home/builder/wrong"
mkdir -p "$wrong_home"
chown -R builder "$wrong_home"
su builder -c "HOME=$wrong_home abuild-keygen -a -n" >/dev/null 2>&1
wrong_private=$(ls "$wrong_home"/.abuild/*.rsa | head -1)
wrong_public=$(ls "$wrong_home"/.abuild/*.rsa.pub | head -1)
cp "$wrong_public" /etc/apk/keys/
chmod 644 /etc/apk/keys/*.pub

build_package() {
    dir=$1 name=$2 version=$3 arch=$4 depends=$5 conflicts=$6 kind=$7
    work="$out/build/$name-$version"
    rm -rf "$work"
    mkdir -p "$work"
    {
        echo "pkgname=$name"
        echo "pkgver=$version"
        echo "pkgrel=0"
        echo "pkgdesc=\"$name Alpine fixture\""
        echo "url=\"https://example.invalid/$name\""
        echo "arch=\"$arch\""
        echo "license=\"MIT\""
        if [ -n "$depends" ]; then echo "depends=\"$depends\""; fi
        if [ -n "$conflicts" ]; then echo "depends=\"$depends !$conflicts\""; fi
        echo "source=\"\""
        echo 'package() {'
        echo '  mkdir -p "$pkgdir/usr/bin" "$pkgdir/usr/share/applications" "$pkgdir/usr/share/doc/'"$name"'"'
        if [ "$kind" = "qt" ]; then
            echo '  mkdir -p "$pkgdir/usr/share/'"$name"'"'
            echo '  printf '"'"'from PyQt6.QtWidgets import QApplication, QLabel\nimport sys\napp = QApplication(sys.argv)\nlabel = QLabel("Alpine Qt desk-clock fixture")\nlabel.resize(420, 180)\nlabel.show()\nsys.exit(app.exec())\n'"'"' > "$pkgdir/usr/share/'"$name"'/clock.py"'
            echo '  printf '"'"'[Desktop Entry]\nName=Alpine %s\nComment=Alpine fixture\nExec=python3 /usr/share/%s/clock.py\nIcon=clock\nTerminal=false\nType=Application\nCategories=Utility;\n'"'"' "'"$name"'" "'"$name"'" > "$pkgdir/usr/share/applications/'"$name"'.desktop"'
        else
            echo '  printf '"'"'#!/bin/sh\nexec zenity --info --text="Alpine %s fixture" --title="Alpine %s"\n'"'"' "'"$name"'" "'"$name"'" > "$pkgdir/usr/bin/'"$name"'"'
            echo '  chmod 755 "$pkgdir/usr/bin/'"$name"'"'
            echo '  printf '"'"'[Desktop Entry]\nName=Alpine %s\nComment=Alpine fixture\nExec=%s\nIcon=clock\nTerminal=false\nType=Application\nCategories=Utility;\n'"'"' "'"$name"'" "'"$name"'" > "$pkgdir/usr/share/applications/'"$name"'.desktop"'
        fi
        echo '  echo fixture > "$pkgdir/usr/share/doc/'"$name"'/README"'
        echo '}'
    } > "$work/APKBUILD"
    chown -R builder "$work"
    if [ "$arch" = "noarch" ]; then carch=x86_64; else carch=$arch; fi
    ( cd "$work" && su builder -c "CARCH='$carch' PACKAGER='Alpine Fixture <alpine@example.invalid>' PACKAGER_PRIVKEY='$private' abuild -F -P '$out/packages' rootpkg" >/dev/null 2>&1 )
    file=$(find "$out/packages" -name "$name-$version-r0.apk" -print -quit)
    if [ -z "$file" ]; then
        echo "abuild produced no package for $name" >&2
        exit 1
    fi
    cp "$file" "$out/package-files/"
}

build_package "$out/build" desk-clock 1.2.3 x86_64 zenity "" gtk
build_package "$out/build" desk-clock-noarch 1.0 noarch zenity "" gtk
build_package "$out/build" desk-clock-missing 1.0 x86_64 missing-fixture-lib "" gtk
build_package "$out/build" desk-clock-conflict 1.0 x86_64 "" busybox gtk
build_package "$out/build" desk-clock-qt 1.0 x86_64 py3-qt6 "" qt
build_package "$out/build" desk-clock-arm 1.0 aarch64 zenity "" gtk
build_package "$out/build" glibc 99.0 x86_64 "" "" gtk

# A local-only version with the same package name as the repository.
build_package "$out/build" desk-clock 2.0.0 x86_64 zenity "" gtk
cp "$out/package-files/desk-clock-2.0.0-r0.apk" "$out/local/"
cp "$out/package-files/desk-clock-conflict-1.0-r0.apk" "$out/local/"

sign_file() {
    file=$1
    private=$2
    su builder -c "PACKAGER='Alpine Fixture <alpine@example.invalid>' PACKAGER_PRIVKEY='$private' abuild-sign '$file'" >/dev/null 2>&1
}

make_repo() {
    dest=$1 signer=$2
    shift 2
    mkdir -p "$dest"
    chown builder "$dest"
    for file in "$@"; do
        base=$(basename "$file")
        cp "$file" "$dest/$base"
    done
    ( cd "$dest" && apk index -o APKINDEX.tar.gz ./*.apk >/dev/null 2>&1 )
    ( cd "$dest" && su builder -c "PACKAGER='Alpine Fixture <alpine@example.invalid>' PACKAGER_PRIVKEY='$signer' abuild-sign APKINDEX.tar.gz" >/dev/null 2>&1 )
}

chown -R builder "$out"
clean_dir="$out/clean/v3.22/main/x86_64"
make_repo "$clean_dir" "$private" \
    "$out/package-files/desk-clock-1.2.3-r0.apk" \
    "$out/package-files/desk-clock-noarch-1.0-r0.apk" \
    "$out/package-files/desk-clock-missing-1.0-r0.apk" \
    "$out/package-files/desk-clock-conflict-1.0-r0.apk" \
    "$out/package-files/desk-clock-qt-1.0-r0.apk"

mismatch_dir="$out/mismatch/v3.22/main/x86_64"
make_repo "$mismatch_dir" "$private" \
    "$out/package-files/desk-clock-1.2.3-r0.apk" \
    "$out/package-files/glibc-99.0-r0.apk"

# The index is signed by the pinned key but the package is signed by another
# valid key, so a source that pins only the first key must reject the package.
bad_dir="$out/bad/v3.22/main/x86_64"
mkdir -p "$bad_dir"
chown builder "$bad_dir"
bad_work="$out/build/bad-desk-clock"
cp -a "$out/build/desk-clock-1.2.3" "$bad_work"
chown -R builder "$bad_work"
mkdir -p "$out/bad-packages"
chown builder "$out/bad-packages"
( cd "$bad_work" && su builder -c "HOME='/home/builder/wrong' CARCH=x86_64 PACKAGER='Alpine Fixture <alpine@example.invalid>' PACKAGER_PRIVKEY='$wrong_private' abuild -F -P '$out/bad-packages' rootpkg" >/dev/null 2>&1 )
cp "$out/bad-packages/build/x86_64/desk-clock-1.2.3-r0.apk" "$bad_dir/"
( cd "$bad_dir" && apk index -o APKINDEX.tar.gz ./*.apk >/dev/null 2>&1 )
( cd "$bad_dir" && su builder -c "PACKAGER='Alpine Fixture <alpine@example.invalid>' PACKAGER_PRIVKEY='$private' abuild-sign APKINDEX.tar.gz" >/dev/null 2>&1 )

# A truncated package and an Android ZIP named .apk.
head -c 700 "$out/package-files/desk-clock-1.2.3-r0.apk" > "$out/package-files/desk-clock-truncated.apk"
( cd "$out/package-files" && mkdir -p android/META-INF && printf 'x' > android/AndroidManifest.xml && cd android && zip -q -r ../desk-clock-android.apk . )

echo "fixture key: $key"
echo "wrong key:   $wrong_public"
