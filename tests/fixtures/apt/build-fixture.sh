#!/bin/sh
# Build the disposable signed APT fixture used by the S12 lab.
# Usage: build-fixture.sh <output-dir> [key-fingerprint]
# The output is untrusted test data; never add it to a real source list.
set -eu

out=${1:?output directory}
mkdir -p "$out/gnupg"
chmod 700 "$out/gnupg"
export GNUPGHOME="$out/gnupg"
gpg --batch --passphrase '' --quick-generate-key "APT Fixture <apt@example.invalid>" rsa2048 sign never >/dev/null 2>&1
key=$(gpg --list-keys --with-colons | awk -F: '/^fpr:/{print $10; exit}')
echo "$key" > "$out/key.id"
gpg --armor --export "$key" > "$out/public.asc"

make_package() {
    name=$1 version=$2 arch=$3 depends=$4 conflicts=$5
    dir="$out/pkg-$name"
    rm -rf "$dir"
    mkdir -p "$dir/DEBIAN" "$dir/usr/bin" "$dir/usr/share/applications" "$dir/usr/share/doc/$name"
    {
        echo "Package: $name"
        echo "Version: $version"
        echo "Architecture: $arch"
        echo "Maintainer: Fixture <fixture@example.invalid>"
        echo "Installed-Size: 4"
        echo "Section: utils"
        echo "Priority: optional"
        [ -n "$depends" ] && echo "Depends: $depends"
        [ -n "$conflicts" ] && echo "Conflicts: $conflicts"
        echo "Description: $name fixture"
        echo " A bounded APT fixture used by the local lab."
    } > "$dir/DEBIAN/control"
    printf '#!/bin/sh\nexec zenity --info --text="APT %s fixture" --title="APT %s"\n' "$name" "$name" > "$dir/usr/bin/$name"
    chmod 755 "$dir/usr/bin/$name"
    printf '[Desktop Entry]\nName=APT %s\nComment=Local APT fixture\nExec=%s\nIcon=clock\nTerminal=false\nType=Application\nCategories=Utility;\n' "$name" "$name" > "$dir/usr/share/applications/$name.desktop"
    echo fixture > "$dir/usr/share/doc/$name/README"
    base=$(echo "$name" | cut -c1)
    mkdir -p "$out/repo/pool/main/$base/$name"
    filever=$(echo "$version" | sed 's/^[0-9][0-9]*://')
    dpkg-deb --build "$dir" "$out/repo/pool/main/$base/$name/${name}_${filever}_${arch}.deb" >/dev/null 2>&1
}

make_package desk-clock 1:1.2.3-1 amd64 zenity ""
make_package desk-clock-all 2.0-1 all "libmissing-fixture (>= 1)" ""
make_package desk-clock-conflict 9.9-1 amd64 "" "dpkg"

mkdir -p "$out/repo/dists/trixie/main/binary-amd64"
cd "$out/repo"
dpkg-scanpackages --multiversion pool /dev/null > dists/trixie/main/binary-amd64/Packages
gzip -c dists/trixie/main/binary-amd64/Packages > dists/trixie/main/binary-amd64/Packages.gz
apt-ftparchive \
    -o APT::FTPArchive::Release::Suite=trixie \
    -o APT::FTPArchive::Release::Codename=trixie \
    -o APT::FTPArchive::Release::Origin=Fixture \
    -o APT::FTPArchive::Release::Label=Fixture \
    -o APT::FTPArchive::Release::Architectures=amd64 \
    -o APT::FTPArchive::Release::Components=main \
    release dists/trixie > dists/trixie/Release
gpg --batch --yes --clearsign -o dists/trixie/InRelease dists/trixie/Release
gpg --batch --yes --armor --detach-sign -o dists/trixie/Release.gpg dists/trixie/Release
