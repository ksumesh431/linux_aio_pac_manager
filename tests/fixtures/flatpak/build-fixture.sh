#!/usr/bin/env bash
# Build the small signed Flatpak repository used by the Flatpak lab tests.
#
#   build-fixture.sh DIR          create DIR/repo with version 1 and an isolated user install
#   build-fixture.sh DIR --bump [KIND]   publish one more commit of org.example.Clock
#
# KIND: plain (default), permission (asks for the network), runtime (needs a runtime
# that is not installed), shared (the installed runtime changes too), older (the new
# commit is dated before the installed one), unsigned (nobody signed the new commit),
# phrases (org.example.Phrases and its
# translations instead of Clock).
#
# Everything stays under DIR. Nothing touches the real user or system Flatpaks.
set -euo pipefail

dir=$(realpath -m "${1:?usage: build-fixture.sh DIR [--bump]}")
mode=${2:-create}
kind=${3:-plain}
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

app() { # branch, version text, runtime branch, extra build-export argument, extra permissions
    local build="$dir/build/clock-$1"
    rm -rf "$build"
    mkdir -p "$build/files/bin"
    printf '[Application]\nname=org.example.Clock\nruntime=org.example.Platform/%s/%s\nsdk=org.example.Platform/%s/%s\ncommand=clock\n' \
        "$arch" "${3:-master}" "$arch" "${3:-master}" > "$build/metadata"
    install -m 0755 "$probe" "$build/files/bin/clock"
    cc -static -nostdlib -o "$build/files/bin/wait" "$(dirname "$0")/wait.S"
    printf '%s\n' "$2" > "$build/files/version"
    flatpak build-finish "$build" --command=clock ${5:+"$5"}
    export_ref "$build" "$1" ${4:+"$4"}
}

platform() { # branch, version text
    local build="$dir/build/platform-$1"
    rm -rf "$build"
    mkdir -p "$build/usr/bin" "$build/files"
    printf '[Runtime]\nname=org.example.Platform\nruntime=org.example.Platform/%s/%s\nsdk=org.example.Platform/%s/%s\n' \
        "$arch" "$1" "$arch" "$1" > "$build/metadata"
    install -m 0755 "$probe" "$build/usr/bin/probe"
    printf '%s\n' "$2" > "$build/usr/version"
    export_ref "$build" "$1" --runtime --files=usr
}

# An app with its own translations. Flathub apps are built like this.
phrases() { # version text
    local build="$dir/build/phrases" locale="$dir/build/phrases-locale"
    rm -rf "$build" "$locale"
    mkdir -p "$build/files/bin" "$build/files/share/runtime/locale" "$locale/files/en"
    printf '%s\n' "$1" > "$build/files/version"
    printf '[Application]\nname=org.example.Phrases\nruntime=org.example.Platform/%s/master\nsdk=org.example.Platform/%s/master\ncommand=phrases\n' \
        "$arch" "$arch" > "$build/metadata"
    install -m 0755 "$probe" "$build/files/bin/phrases"
    flatpak build-finish "$build" --command=phrases \
        --extension=org.example.Phrases.Locale=directory=share/runtime/locale \
        --extension=org.example.Phrases.Locale=autodelete=true
    export_ref "$build" master
    printf '[Runtime]\nname=org.example.Phrases.Locale\n\n[ExtensionOf]\nref=app/org.example.Phrases/%s/master\n' \
        "$arch" > "$locale/metadata"
    printf '%s\n' "$1" > "$locale/files/en/text"
    export_ref "$locale" master --runtime
}

if [ "$mode" = "--bump" ]; then
    text=$(date +%s%N)
    case "$kind" in
        plain) app master "$text" ;;
        permission) app master "$text" master "" --share=network ;;
        runtime) platform next "$text"; app master "$text" next ;;
        shared) platform master "$text"; app master "$text" ;;
        older) app master "$text" master --timestamp=2020-01-01T00:00:00Z ;;
        unsigned)
            app master "$text"
            commit=$(cat "$dir/repo/refs/heads/app/org.example.Clock/$arch/master")
            rm -f "$dir/repo/objects/${commit:0:2}/${commit:2}.commitmeta"
            ;;
        phrases) phrases "$text" ;;
        *) echo "unknown kind: $kind" >&2; exit 2 ;;
    esac
    flatpak build-update-repo --gpg-sign="$(key_id)" --gpg-homedir="$GNUPGHOME" "$dir/repo"
    exit 0
fi

rm -rf "$dir"
mkdir -p "$dir" "$XDG_DATA_HOME" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME"
install -d -m 0700 "$GNUPGHOME"
gpg --batch --quiet --passphrase '' --quick-generate-key fixture@example.org ed25519 sign never
gpg --batch --armor --export fixture@example.org > "$dir/public.asc"
gpg --batch --export fixture@example.org > "$dir/public.gpg"

platform master 1
app master 1
app beta 1
phrases 1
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
