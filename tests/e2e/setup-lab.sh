#!/usr/bin/env bash
# shellcheck disable=SC2317  # the get_* functions are called by name
# Prepare the desktop test tools without installing anything system-wide.
#
#   tests/e2e/setup-lab.sh           create what is missing
#   tests/e2e/setup-lab.sh --check   only list what is present or missing
#
# Everything is kept under ${AIO_LAB_ROOT:-~/.cache/aio-lab} and running it again is safe.
# Afterwards:  . ~/.cache/aio-lab/env.sh
set -euo pipefail

lab=$(realpath -m "${AIO_LAB_ROOT:-$HOME/.cache/aio-lab}")
bin="$lab/bin"
mode=${1:-create}
case "$mode" in create | --check) ;; *)
    echo "usage: setup-lab.sh [--check]" >&2
    exit 2
    ;;
esac

note() { printf '%-18s %s\n' "$1" "$2"; }

# A tool counts as present when it runs, either from the system or from the lab folder.
find_tool() {
    if [ -x "$bin/$1" ]; then
        printf '%s\n' "$bin/$1"
    else
        command -v "$1" || true
    fi
}

works() { # tool name
    local path
    path=$(find_tool "$1")
    [ -n "$path" ] && "$path" --help >/dev/null 2>&1
}

# Download packages and their missing dependencies, then unpack them under $lab/$1.
unpack() { # folder, packages...
    local target="$lab/$1/root" downloads="$lab/$1/debs" names
    shift
    command -v apt-get >/dev/null || {
        echo "This script can only fetch packages on a Debian-based system. Install: $*" >&2
        return 1
    }
    mkdir -p "$target" "$downloads"
    names=$(apt-get install --print-uris --yes --no-install-recommends "$@" | awk -F"'" '/^.http/ { print $3 }' | awk '{ print $1 }' | sed 's/_.*//')
    # shellcheck disable=SC2086
    (cd "$downloads" && apt-get download "$@" $names)
    local package
    for package in "$downloads"/*.deb; do
        dpkg-deb -x "$package" "$target"
    done
    rm -rf "$downloads"
}

# A small starter in $bin that finds the unpacked libraries.
starter() { # tool name, folder, path below root, extra environment line
    mkdir -p "$bin"
    cat > "$bin/$1" <<STARTER
#!/usr/bin/env bash
root='$lab/$2/root'
export LD_LIBRARY_PATH="\$root/usr/lib/$(uname -m)-linux-gnu\${LD_LIBRARY_PATH:+:\$LD_LIBRARY_PATH}"
$4
exec "\$root/$3" "\$@"
STARTER
    chmod +x "$bin/$1"
}

setup() { # tool name, function that provides it
    if works "$1"; then
        note "$1" "ok       $(find_tool "$1")"
    elif [ "$mode" = "--check" ]; then
        note "$1" "MISSING"
        missing=1
    else
        note "$1" "fetching"
        "$2"
        works "$1" || {
            note "$1" "FAILED   it was fetched but does not start"
            missing=1
            return
        }
        note "$1" "ok       $(find_tool "$1")"
    fi
}

get_webdriver() {
    # Newer Debian releases renamed the package.
    local package=webkit2gtk-driver
    apt-cache show webkitgtk-webdriver >/dev/null 2>&1 && package=webkitgtk-webdriver
    unpack webdriver "$package"
    starter WebKitWebDriver webdriver usr/bin/WebKitWebDriver ":"
}

get_tauri_driver() {
    cargo install tauri-driver --locked --root "$lab"
}

get_qemu() {
    unpack qemu qemu-system-x86 qemu-utils seabios ipxe-qemu
    starter qemu-system-x86_64 qemu usr/bin/qemu-system-x86_64 "export QEMU_MODULE_DIR=\"\$root/usr/lib/$(uname -m)-linux-gnu/qemu\"
set -- -L \"\$root/usr/share/qemu\" -L \"\$root/usr/share/seabios\" -L \"\$root/usr/lib/ipxe/qemu\" \"\$@\""
    starter qemu-img qemu usr/bin/qemu-img ":"
}

missing=0
setup WebKitWebDriver get_webdriver
setup tauri-driver get_tauri_driver
setup qemu-system-x86_64 get_qemu
if [ -r /dev/kvm ] && [ -w /dev/kvm ]; then
    note /dev/kvm ok
else
    note /dev/kvm "MISSING  the test machines need KVM; add your user to the kvm group"
fi

if [ "$mode" = "create" ]; then
    mkdir -p "$lab"
    cat > "$lab/env.sh" <<ENV
export AIO_LAB_ROOT='$lab'
export PATH='$bin':"\$PATH"
export TAURI_DRIVER='$(find_tool tauri-driver)'
export WEBKIT_WEBDRIVER='$(find_tool WebKitWebDriver)'
ENV
    echo "Load it with: . $lab/env.sh"
fi
exit "$missing"
