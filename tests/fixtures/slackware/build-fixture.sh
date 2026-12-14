#!/bin/sh
# Build the disposable signed Slackware pkgtools fixtures used by the S17.b lab.
set -eu

out=${1:-/tmp/aio-s17b/out}
rm -rf "$out"
mkdir -p "$out/clean/slackware64-15.0/slackware64/a" "$out/clean/slackware64-15.0/slackware64/xap" \
    "$out/clean/slackware64-15.0/slackware64/l" "$out/bad/slackware64-15.0/slackware64/a" \
    "$out/local" "$out/package-files" "$out/gnupg" "$out/wrong-gnupg"
chmod 700 "$out/gnupg" "$out/wrong-gnupg"
export GNUPGHOME="$out/gnupg"
gpg --batch --passphrase '' --quick-generate-key "Slackware Fixture <slack@example.invalid>" rsa2048 sign never >/dev/null 2>&1
key=$(gpg --list-keys --with-colons | awk -F: '/^fpr:/{print $10; exit}')
echo "$key" > "$out/slack-key.id"
gpg --armor --export "$key" > "$out/slack-public.asc"
GNUPGHOME="$out/wrong-gnupg" gpg --batch --passphrase '' --quick-generate-key "Wrong Slackware <wrong@example.invalid>" rsa2048 sign never >/dev/null 2>&1
wrong=$(GNUPGHOME="$out/wrong-gnupg" gpg --list-keys --with-colons | awk -F: '/^fpr:/{print $10; exit}')
echo "$wrong" > "$out/wrong-key.id"

make_package() {
    name=$1 version=$2 arch=$3 build=$4 kind=$5 extra=$6 suffix=$7
    work="$out/build/$name-$version-$arch-$build"
    rm -rf "$work"
    mkdir -p "$work/install" "$work/usr/bin" "$work/usr/share/applications" "$work/usr/share/doc/$name"
    {
        printf '%s: %s (fixture)\n' "$name" "$name"
        printf '%s:\n' "$name"
        printf '%s: Slackware fixture package\n' "$name"
        printf '%s:\n' "$name"
    } > "$work/install/slack-desc"
    case "$kind" in
        gtk)
            printf '#!/usr/bin/python3\nimport gi\ngi.require_version("Gtk", "3.0")\nfrom gi.repository import Gtk\nwindow = Gtk.Window(title="Slackware desk-clock")\nlabel = Gtk.Label(label="Slackware GTK desk-clock fixture")\nwindow.add(label)\nwindow.set_default_size(420, 180)\nwindow.connect("destroy", Gtk.main_quit)\nwindow.show_all()\nGtk.main()\n' > "$work/usr/bin/$name"
            chmod 755 "$work/usr/bin/$name"
            printf '[Desktop Entry]\nName=Slackware %s\nComment=Slackware fixture\nExec=%s\nIcon=clock\nTerminal=false\nType=Application\nCategories=Utility;\n' "$name" "$name" > "$work/usr/share/applications/$name.desktop"
            ;;
        qt)
            printf '#!/usr/bin/python3\nimport sys\nfrom PyQt5.QtWidgets import QApplication, QLabel\napp = QApplication(sys.argv)\nlabel = QLabel("Slackware Qt desk-clock fixture")\nlabel.resize(420, 180)\nlabel.show()\nsys.exit(app.exec_())\n' > "$work/usr/bin/$name"
            chmod 755 "$work/usr/bin/$name"
            printf '[Desktop Entry]\nName=Slackware %s\nComment=Slackware fixture\nExec=%s\nIcon=clock\nTerminal=false\nType=Application\nCategories=Utility;\n' "$name" "$name" > "$work/usr/share/applications/$name.desktop"
            ;;
    esac
    echo fixture > "$work/usr/share/doc/$name/README"
    if [ "$kind" = "qt" ]; then
        printf 'python3\nPyQt5\n' > "$work/install/slack-required"
    else
        printf 'python3\npygobject3\ngtk+3\n' > "$work/install/slack-required"
    fi
    if [ "$extra" = "missing" ]; then
        echo missing-fixture-lib >> "$work/install/slack-required"
    fi
    if [ "$extra" = "hook" ]; then
        printf '#!/bin/sh\nmkdir -p /var/log\necho aio-slackware-hook >> /var/log/aio-slackware-hook\n' > "$work/install/doinst.sh"
        chmod 755 "$work/install/doinst.sh"
    fi
    if [ "$extra" = "conflict" ]; then
        mkdir -p "$work/etc"
        printf 'fixture\n' > "$work/etc/passwd"
    fi
    if [ "$extra" = "baddesc" ]; then
        printf 'wrong-name: %s\n' "$name" > "$work/install/slack-desc"
    fi
    if [ "$suffix" = "tgz" ]; then
        ( cd "$work" && tar -czf "$out/package-files/$name-$version-$arch-$build.tgz" * )
    else
        ( cd "$work" && tar -cJf "$out/package-files/$name-$version-$arch-$build.txz" * )
    fi
}

make_package desk-clock 1.2 x86_64 2 gtk hook txz
make_package desk-clock 1.2 x86_64 2 gtk hook tgz
make_package desk-clock-plain 1.0 x86_64 1 gtk "" txz
make_package desk-clock-qt 1.0 x86_64 1 qt "" txz
make_package desk-clock-noarch 1.0 noarch 1 gtk "" tgz
make_package desk-clock-missing 1.0 x86_64 1 gtk missing txz
make_package desk-clock-conflict 1.0 x86_64 1 gtk conflict txz
make_package desk-clock-baddesc 1.0 x86_64 1 gtk baddesc txz
make_package desk-clock-arm 1.0 aarch64 1 gtk "" txz
cp "$out/package-files/desk-clock-1.2-x86_64-2.txz" "$out/local/"
cp "$out/package-files/desk-clock-missing-1.0-x86_64-1.txz" "$out/local/"
printf '#!/bin/sh\necho script only\n' > "$out/package-files/desk-clock-script-only-1.0-x86_64-1.txz"

clean="$out/clean/slackware64-15.0"
cp "$out/package-files/desk-clock-1.2-x86_64-2.txz" "$clean/slackware64/a/"
cp "$out/package-files/desk-clock-1.2-x86_64-2.tgz" "$clean/slackware64/a/"
cp "$out/package-files/desk-clock-plain-1.0-x86_64-1.txz" "$clean/slackware64/a/"
cp "$out/package-files/desk-clock-qt-1.0-x86_64-1.txz" "$clean/slackware64/xap/"
cp "$out/package-files/desk-clock-noarch-1.0-noarch-1.tgz" "$clean/slackware64/l/"
cp "$out/package-files/desk-clock-missing-1.0-x86_64-1.txz" "$clean/slackware64/a/"
cp "$out/package-files/desk-clock-conflict-1.0-x86_64-1.txz" "$clean/slackware64/a/"

# Sign every repository package and build the release metadata.
for file in "$clean"/slackware64/*/*; do
    gpg --batch --yes --armor --detach-sign "$file"
done
(
    cd "$clean"
    for dir in slackware64/a slackware64/xap slackware64/l; do
        for file in "$dir"/*.t[gx]z; do
            [ -f "$file" ] || continue
            base=$(basename "$file")
            size=$(( ($(stat -c%s "$file") + 1023) / 1024 ))
            echo "PACKAGE NAME:  $base"
            echo "PACKAGE LOCATION:  ./$dir"
            echo "PACKAGE SIZE (compressed):  $size K"
            echo "PACKAGE DESCRIPTION:"
            echo "${base%%-*}: Slackware fixture"
            echo
        done
    done > PACKAGES.TXT
    md5sum slackware64/*/*.t[gx]z > CHECKSUMS.md5
    gpg --batch --yes --armor --detach-sign CHECKSUMS.md5
)

# A repository where the package is signed by another key.
bad="$out/bad/slackware64-15.0"
cp "$out/package-files/desk-clock-1.2-x86_64-2.txz" "$bad/slackware64/a/"
GNUPGHOME="$out/wrong-gnupg" gpg --batch --yes --armor --detach-sign "$bad/slackware64/a/desk-clock-1.2-x86_64-2.txz"
(
    cd "$bad"
    basename="desk-clock-1.2-x86_64-2.txz"
    size=$(( ($(stat -c%s "$bad/slackware64/a/$basename") + 1023) / 1024 ))
    printf 'PACKAGE NAME:  %s\nPACKAGE LOCATION:  ./slackware64/a\nPACKAGE SIZE (compressed):  %s K\nPACKAGE DESCRIPTION:\ndesk-clock: Slackware fixture\n\n' "$basename" "$size" > PACKAGES.TXT
    md5sum slackware64/a/*.txz > CHECKSUMS.md5
    gpg --batch --yes --armor --detach-sign CHECKSUMS.md5
)

sha256sum "$clean/CHECKSUMS.md5" | cut -d' ' -f1 > "$out/clean-checksums.sha256"
sha256sum "$clean/PACKAGES.TXT" | cut -d' ' -f1 > "$out/clean-packages.sha256"
sha256sum "$bad/CHECKSUMS.md5" | cut -d' ' -f1 > "$out/bad-checksums.sha256"
sha256sum "$bad/PACKAGES.TXT" | cut -d' ' -f1 > "$out/bad-packages.sha256"
echo "fixture key: $key"
echo "wrong key:   $wrong"
