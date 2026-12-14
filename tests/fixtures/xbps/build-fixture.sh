#!/bin/sh
# Build the disposable signed Void XBPS fixtures used by the S17.a lab.
# Run inside a Void glibc container with this file mounted at /fixture/build-fixture.sh.
set -eu

out=${1:-/work/out}
mkdir -p "$out"
rm -rf "$out"/* "$out"/.[!.]* 2>/dev/null || true
mkdir -p "$out/clean/current" "$out/bad/current" "$out/local" "$out/package-files"

xbps-install -Sy openssl >/dev/null 2>&1 || true
openssl genrsa -out "$out/private.pem" 4096 2>/dev/null
openssl rsa -in "$out/private.pem" -pubout -out "$out/public.pem" 2>/dev/null
openssl genrsa -out "$out/wrong-private.pem" 4096 2>/dev/null
openssl rsa -in "$out/wrong-private.pem" -pubout -out "$out/wrong-public.pem" 2>/dev/null

make_package() {
    name=$1 version=$2 arch=$3 deps=$4 conflicts=$5 kind=$6
    work="$out/stage-$name-$version"
    rm -rf "$work"
    mkdir -p "$work/usr/bin" "$work/usr/share/applications" "$work/usr/share/doc/$name"
    if [ "$kind" = "qt" ]; then
        mkdir -p "$work/usr/share/$name"
        printf 'from PyQt6.QtWidgets import QApplication, QLabel\nimport sys\napp = QApplication(sys.argv)\nlabel = QLabel("Void Qt desk-clock fixture")\nlabel.resize(420, 180)\nlabel.show()\nsys.exit(app.exec())\n' > "$work/usr/share/$name/clock.py"
        printf '[Desktop Entry]\nName=Void %s\nComment=Void fixture\nExec=python3 /usr/share/%s/clock.py\nIcon=clock\nTerminal=false\nType=Application\nCategories=Utility;\n' "$name" "$name" > "$work/usr/share/applications/$name.desktop"
    else
        printf '#!/bin/sh\nexec zenity --info --text="Void %s fixture" --title="Void %s"\n' "$name" "$name" > "$work/usr/bin/$name"
        chmod 755 "$work/usr/bin/$name"
        printf '[Desktop Entry]\nName=Void %s\nComment=Void fixture\nExec=%s\nIcon=clock\nTerminal=false\nType=Application\nCategories=Utility;\n' "$name" "$name" > "$work/usr/share/applications/$name.desktop"
    fi
    echo fixture > "$work/usr/share/doc/$name/README"
    if [ "$name" = "desk-clock" ] && [ "$version" = "1.2_4" ]; then
        printf '#!/bin/sh\nmkdir -p /var/log\necho aio-xbps-hook >> /var/log/aio-xbps-hook\n' > "$work/INSTALL"
        chmod 755 "$work/INSTALL"
    fi
    xbps-create -A "$arch" -n "$name-$version" -s "$name Void fixture" -D "$deps" -C "$conflicts" \
        -H "https://example.invalid/$name" -l "MIT" -m "Void Fixture <void@example.invalid>" "$work" >/dev/null
    mv "$name-$version.$arch.xbps" "$out/package-files/"
}

make_package desk-clock 1.2_3 x86_64 "zenity>=0" "" gtk
make_package desk-clock 1.2_4 x86_64 "zenity>=0" "" gtk
make_package desk-clock-qt 1.0_1 x86_64 "python3-pyqt6>=0" "" qt
make_package desk-clock-noarch 1.0_1 noarch "zenity>=0" "" gtk
make_package desk-clock-missing 1.0_1 x86_64 "missing-fixture-lib>=0" "" gtk
make_package desk-clock-conflict 1.0_1 x86_64 "zenity>=0" "glibc>=0" gtk
make_package desk-clock-arm 1.0_1 aarch64 "zenity>=0" "" gtk

# Local input: the older revision, while the mirror carries _4.
cp "$out/package-files/desk-clock-1.2_3.x86_64.xbps" "$out/local/"

sign_package() {
    file=$1 key=$2
    xbps-rindex --sign-pkg --privkey "$key" "$file" >/dev/null 2>&1
}

for file in "$out"/package-files/*.xbps; do
    sign_package "$file" "$out/private.pem"
done

# Bad repository: the repodata is signed by the pinned key, but the package is
# signed by another key and must be rejected at fetch.
cp "$out/package-files/desk-clock-1.2_4.x86_64.xbps" "$out/bad/current/"
sign_package "$out/bad/current/desk-clock-1.2_4.x86_64.xbps" "$out/wrong-private.pem"

clean_repo="$out/clean/current"
for name in \
    desk-clock-1.2_4.x86_64.xbps \
    desk-clock-qt-1.0_1.x86_64.xbps \
    desk-clock-noarch-1.0_1.noarch.xbps \
    desk-clock-missing-1.0_1.x86_64.xbps \
    desk-clock-conflict-1.0_1.x86_64.xbps; do
    cp "$out/package-files/$name" "$clean_repo/"
    cp "$out/package-files/$name.sig2" "$clean_repo/"
done
xbps-rindex -a "$clean_repo"/*.xbps >/dev/null
xbps-rindex --sign --privkey "$out/private.pem" --signedby "AIO Void fixture" "$clean_repo" >/dev/null

bad_repo="$out/bad/current"
xbps-rindex -a "$bad_repo"/*.xbps >/dev/null
xbps-rindex --sign --privkey "$out/private.pem" --signedby "AIO Void fixture" "$bad_repo" >/dev/null

sha256sum "$clean_repo/x86_64-repodata" | cut -d' ' -f1 > "$out/clean-repodata.sha256"
sha256sum "$bad_repo/x86_64-repodata" | cut -d' ' -f1 > "$out/bad-repodata.sha256"

echo "fixture repodata: $(cat "$out/clean-repodata.sha256")"
echo "fixture public key: $out/public.pem"
echo "wrong public key:   $out/wrong-public.pem"
