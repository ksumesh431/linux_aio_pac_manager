#!/usr/bin/env bash
# Build the small signed Flatpak repository used by the Flatpak lab tests.
#
#   build-fixture.sh DIR          create DIR/repo with version 1 and an isolated user install
#   build-fixture.sh DIR --bump   publish one more commit of org.example.Clock
#
# Everything stays under DIR. Nothing touches the real user or system Flatpaks.
set -euo pipefail

dir=$(realpath -m "${1:?usage: build-fixture.sh DIR [--bump]}")
mode=${2:-create}
probe=$(cd "$(dirname "$0")/.." && pwd)/launch-probe
arch=$(flatpak --default-arch)

export GNUPGHOME="$dir/gnupg"
export XDG_DATA_HOME="$dir/userdata"
export XDG_CONFIG_HOME="$dir/userconfig"
export XDG_CACHE_HOME="$dir/usercache"

key_id() {
    gpg --batch --list-keys --with-colons fixture@example.org | awk -F: '$1 == "fpr" { print $10; exit }'
}

export_ref() { # build directory, branch, extra build-export arguments
    flatpak build-export --gpg-sign="$(key_id)" --gpg-homedir="$GNUPGHOME" "${@:3}" "$dir/repo" "$1" "$2"
}

app() { # branch, version text
    local build="$dir/build/clock-$1"
    rm -rf "$build"
    mkdir -p "$build/files/bin"
    printf '[Application]\nname=org.example.Clock\nruntime=org.example.Platform/%s/master\nsdk=org.example.Platform/%s/master\ncommand=clock\n' \
        "$arch" "$arch" > "$build/metadata"
    install -m 0755 "$probe" "$build/files/bin/clock"
    printf '%s\n' "$2" > "$build/files/version"
    flatpak build-finish "$build" --command=clock
    export_ref "$build" "$1"
}

# An app with its own translations. Flathub apps are built like this.
phrases() {
    local build="$dir/build/phrases" locale="$dir/build/phrases-locale"
    mkdir -p "$build/files/bin" "$build/files/share/runtime/locale" "$locale/files/en"
    printf '[Application]\nname=org.example.Phrases\nruntime=org.example.Platform/%s/master\nsdk=org.example.Platform/%s/master\ncommand=phrases\n' \
        "$arch" "$arch" > "$build/metadata"
    install -m 0755 "$probe" "$build/files/bin/phrases"
    flatpak build-finish "$build" --command=phrases \
        --extension=org.example.Phrases.Locale=directory=share/runtime/locale \
        --extension=org.example.Phrases.Locale=autodelete=true
    export_ref "$build" master
    printf '[Runtime]\nname=org.example.Phrases.Locale\n\n[ExtensionOf]\nref=app/org.example.Phrases/%s/master\n' \
        "$arch" > "$locale/metadata"
    echo hello > "$locale/files/en/text"
    export_ref "$locale" master --runtime
}

if [ "$mode" = "--bump" ]; then
    app master "$(date +%s%N)"
    flatpak build-update-repo --gpg-sign="$(key_id)" --gpg-homedir="$GNUPGHOME" "$dir/repo"
    exit 0
fi

rm -rf "$dir"
mkdir -p "$dir" "$XDG_DATA_HOME" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME"
install -d -m 0700 "$GNUPGHOME"
gpg --batch --quiet --passphrase '' --quick-generate-key fixture@example.org ed25519 sign never
gpg --batch --armor --export fixture@example.org > "$dir/public.asc"
gpg --batch --export fixture@example.org > "$dir/public.gpg"

runtime="$dir/build/platform"
mkdir -p "$runtime/usr/bin" "$runtime/files"
printf '[Runtime]\nname=org.example.Platform\nruntime=org.example.Platform/%s/master\nsdk=org.example.Platform/%s/master\n' \
    "$arch" "$arch" > "$runtime/metadata"
install -m 0755 "$probe" "$runtime/usr/bin/probe"
export_ref "$runtime" master --runtime --files=usr
app master 1
app beta 1
phrases
flatpak build-update-repo --gpg-sign="$(key_id)" --gpg-homedir="$GNUPGHOME" "$dir/repo"

flatpak build-bundle --gpg-keys="$dir/public.gpg" --repo-url="file://$dir/repo" \
    "$dir/repo" "$dir/clock.flatpak" org.example.Clock master
key=$(base64 -w0 "$dir/public.gpg")
printf '[Flatpak Repo]\nTitle=Fixture\nUrl=file://%s/repo/\nGPGKey=%s\n' "$dir" "$key" > "$dir/fixture.flatpakrepo"
printf '[Flatpak Ref]\nName=org.example.Clock\nBranch=master\nTitle=Clock\nIsRuntime=false\nUrl=file://%s/repo/\nGPGKey=%s\n' \
    "$dir" "$key" > "$dir/clock.flatpakref"

flatpak --user remote-add --gpg-import="$dir/public.gpg" fixture "file://$dir/repo"
flatpak --user install --noninteractive fixture "runtime/org.example.Platform/$arch/master"

# Source this file before the lab tests: . DIR/env.sh
cat > "$dir/env.sh" <<ENV
export AIO_S10_REPO='$dir/repo'
export AIO_S10_REPO_URL='file://$dir/repo'
export AIO_S10_GPG_KEY='$dir/public.asc'
export AIO_S10_GNUPGHOME='$GNUPGHOME'
export AIO_S10_KEY_ID='$(key_id)'
export AIO_S10_APP='$dir/build/clock-master'
export AIO_S10_BUNDLE='$dir/clock.flatpak'
export AIO_S10_REF='$dir/clock.flatpakref'
export AIO_S10_FLATPAKREPO='$dir/fixture.flatpakrepo'
export XDG_DATA_HOME='$XDG_DATA_HOME'
export XDG_CONFIG_HOME='$XDG_CONFIG_HOME'
ENV
