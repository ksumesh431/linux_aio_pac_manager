#!/bin/sh
# Build the disposable signed Fedora RPM fixture used by the S14 lab.
# Run inside a Fedora container with this file mounted at /fixture/build-fixture.sh.
set -eu

out=${1:-/work/out}
rm -rf "$out"
mkdir -p "$out/gnupg" "$out/repo" "$out/rpmbuild"
chmod 700 "$out/gnupg"
export GNUPGHOME="$out/gnupg"
gpg --batch --passphrase '' --quick-generate-key "Fedora RPM Fixture <rpm@example.invalid>" rsa2048 sign never >/dev/null 2>&1
key=$(gpg --list-keys --with-colons | awk -F: '/^fpr:/{print $10; exit}')
echo "$key" > "$out/fedora-key.id"
gpg --armor --export "$key" > "$out/fedora-public.asc"

spec() {
    name=$1 version=$2 release=$3 epoch=$4 arch=$5 requires=$6 conflicts=$7
    file="$out/rpmbuild/$name.spec"
    {
        echo "Name: $name"
        echo "Version: $version"
        echo "Release: $release"
        echo "Epoch: $epoch"
        echo "Summary: $name fixture"
        echo "License: MIT"
        echo "BuildArch: $arch"
        if [ -n "$requires" ]; then echo "Requires: $requires"; fi
        if [ -n "$conflicts" ]; then echo "Conflicts: $conflicts"; fi
        echo "%description"
        echo "A bounded Fedora RPM fixture."
        echo "%install"
    } > "$file"
    {
        echo "mkdir -p %{buildroot}/usr/bin %{buildroot}/usr/share/applications %{buildroot}/usr/share/doc/$name"
        printf 'printf '"'"'#!/bin/sh\\nexec zenity --info --text="Fedora RPM %s fixture" --title="Fedora %s"\\n'"'"' > %%{buildroot}/usr/bin/%s\n' "$name" "$name" "$name"
        echo "chmod 755 %{buildroot}/usr/bin/$name"
        printf 'printf '"'"'[Desktop Entry]\\nName=Fedora %s\\nComment=Fedora RPM fixture\\nExec=%s\\nIcon=clock\\nTerminal=false\\nType=Application\\nCategories=Utility;\\n'"'"' > %%{buildroot}/usr/share/applications/%s.desktop\n' "$name" "$name" "$name"
        echo "echo fixture > %{buildroot}/usr/share/doc/$name/README"
        echo "%files"
        echo "/usr/bin/$name"
        echo "/usr/share/applications/$name.desktop"
        echo "/usr/share/doc/$name/README"
    } >> "$file"
    rpmbuild --define "_topdir $out/rpmbuild" --define "debug_package %{nil}" -bb "$file" >/dev/null
}

spec desk-clock 1.2.3 1.fc43 1 x86_64 zenity ""
spec desk-clock 2.0.0 1.fc43 2 x86_64 zenity ""
spec desk-clock-noarch 1.0 1.fc43 0 noarch zenity ""
spec desk-clock-missing 1.0 1.fc43 0 x86_64 "missing-fixture-lib" ""
spec desk-clock-conflict 1.0 1.fc43 0 x86_64 "" "filesystem"

cat > "$out/rpmbuild/desk-clock-qt.spec" <<'EOF'
Name: desk-clock-qt
Version: 1.0
Release: 1.fc43
Epoch: 0
Summary: desk-clock Qt fixture
License: MIT
BuildArch: x86_64
Requires: python3-pyqt6
%description
A bounded Fedora Qt fixture.
%install
mkdir -p %{buildroot}/usr/share/desk-clock-qt %{buildroot}/usr/share/applications %{buildroot}/usr/share/doc/desk-clock-qt
printf 'from PyQt6.QtWidgets import QApplication, QLabel\nimport sys\napp = QApplication(sys.argv)\nlabel = QLabel("Fedora Qt desk-clock fixture")\nlabel.resize(420, 180)\nlabel.show()\nsys.exit(app.exec())\n' > %{buildroot}/usr/share/desk-clock-qt/clock.py
printf '[Desktop Entry]\nName=Fedora Qt desk-clock\nComment=Fedora Qt fixture\nExec=python3 /usr/share/desk-clock-qt/clock.py\nIcon=clock\nTerminal=false\nType=Application\nCategories=Utility;\n' > %{buildroot}/usr/share/applications/desk-clock-qt.desktop
echo fixture > %{buildroot}/usr/share/doc/desk-clock-qt/README
%files
/usr/share/desk-clock-qt/clock.py
/usr/share/applications/desk-clock-qt.desktop
/usr/share/doc/desk-clock-qt/README
EOF
rpmbuild --define "_topdir $out/rpmbuild" --define "debug_package %{nil}" -bb "$out/rpmbuild/desk-clock-qt.spec" >/dev/null

rpmbuild --define "_topdir $out/rpmbuild" -bs "$out/rpmbuild/desk-clock.spec" >/dev/null

for rpm in "$out"/rpmbuild/RPMS/*/*.rpm; do
    rpmsign --addsign --define "_gpg_name $key" "$rpm" >/dev/null
done
mkdir -p "$out/repo"
cp "$out"/rpmbuild/RPMS/*/*.rpm "$out/repo/"
cp "$out"/rpmbuild/SRPMS/*.src.rpm "$out/repo/"
createrepo_c "$out/repo" >/dev/null
