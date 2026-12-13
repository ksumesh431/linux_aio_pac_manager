#!/bin/sh
# Build the disposable signed Ubuntu APT fixture used by the S13 lab.
# Usage: build-ubuntu-fixture.sh <output-dir>
# The output is untrusted test data; never add it to a real source list.
set -eu

out=${1:?output directory}
mkdir -p "$out/gnupg"
chmod 700 "$out/gnupg"
export GNUPGHOME="$out/gnupg"
gpg --batch --passphrase '' --quick-generate-key "Ubuntu APT Fixture <ubuntu@example.invalid>" rsa2048 sign never >/dev/null 2>&1
key=$(gpg --list-keys --with-colons | awk -F: '/^fpr:/{print $10; exit}')
echo "$key" > "$out/ubuntu-key.id"
gpg --armor --export "$key" > "$out/ubuntu-public.asc"

make_package() {
    name=$1 version=$2 arch=$3 depends=$4
    dir="$out/pkg-$name"
    rm -rf "$dir"
    mkdir -p "$dir/DEBIAN" "$dir/usr/bin" "$dir/usr/share/applications" "$dir/usr/share/doc/$name"
    {
        echo "Package: $name"
        echo "Version: $version"
        echo "Architecture: $arch"
        echo "Maintainer: Ubuntu Fixture <fixture@example.invalid>"
        echo "Installed-Size: 4"
        echo "Section: utils"
        echo "Priority: optional"
        [ -n "$depends" ] && echo "Depends: $depends"
        echo "Description: $name fixture"
        echo " A bounded Ubuntu APT fixture used by the local lab."
    } > "$dir/DEBIAN/control"
    printf '#!/bin/sh\nexec zenity --info --text="Ubuntu APT %s fixture" --title="Ubuntu APT %s"\n' "$name" "$name" > "$dir/usr/bin/$name"
    chmod 755 "$dir/usr/bin/$name"
    printf '[Desktop Entry]\nName=Desk Clock\nComment=Ubuntu APT fixture\nExec=%s\nIcon=clock\nTerminal=false\nType=Application\nCategories=Utility;\n' "$name" > "$dir/usr/share/applications/$name.desktop"
    echo fixture > "$dir/usr/share/doc/$name/README"
    base=$(echo "$name" | cut -c1)
    mkdir -p "$out/repo/pool/main/$base/$name"
    filever=$(echo "$version" | sed 's/^[0-9][0-9]*://')
    dpkg-deb --build "$dir" "$out/repo/pool/main/$base/$name/${name}_${filever}_${arch}.deb" >/dev/null 2>&1
}

make_package desk-clock 2:2.4.0-1ubuntu1 amd64 zenity
make_package desk-clock-noble 1.0-1 amd64 "ubuntu-keyring"

mkdir -p "$out/repo/dists/noble/main/binary-amd64"
cd "$out/repo"
dpkg-scanpackages --multiversion pool /dev/null > dists/noble/main/binary-amd64/Packages
gzip -c dists/noble/main/binary-amd64/Packages > dists/noble/main/binary-amd64/Packages.gz
apt-ftparchive \
    -o APT::FTPArchive::Release::Suite=noble \
    -o APT::FTPArchive::Release::Codename=noble \
    -o APT::FTPArchive::Release::Origin=UbuntuFixture \
    -o APT::FTPArchive::Release::Label=UbuntuFixture \
    -o APT::FTPArchive::Release::Architectures=amd64 \
    -o APT::FTPArchive::Release::Components=main \
    release dists/noble > dists/noble/Release
gpg --batch --yes --clearsign -o dists/noble/InRelease dists/noble/Release
gpg --batch --yes --armor --detach-sign -o dists/noble/Release.gpg dists/noble/Release
