#!/bin/sh
# Downloads the latest Lamhix, checks that it is signed by the people who make it, and
# installs it for you only:
#
#   curl -fsSL https://raw.githubusercontent.com/lamhix/lamhix/main/packaging/linux/get.sh | sh
#
# It runs install.sh out of the archive of the release, the same as unpacking it yourself.
# To remove Lamhix, put `sh -s -- --uninstall` at the end in place of `sh`.
set -eu

# As in crates/lamhix-core/src/update.pub: a release that none of these signed isn't installed.
keys='
RWSb+Ht6tvlM4cNlu6O63MUPlV8eexdnbaHRhThrpbZcBhla+ISN7D/D
'
# The tests have releases of their own.
releases="${LAMHIX_RELEASES:-https://github.com/lamhix/lamhix/releases}"

stop() { echo "$*" >&2; exit 1; }

get() { # $1 = under the releases, $2 = the file to write
    if command -v curl >/dev/null; then curl -fsSL --retry 2 -o "$2" "$releases/$1"
    elif command -v wget >/dev/null; then wget -q -O "$2" "$releases/$1"
    else stop "It downloads with curl or wget, and neither is here."
    fi || stop "Could not download $releases/$1"
}

# minisign's format, with the openssl that nearly every system has.
signed() { # $1 = the file, $2 = its signature
    sed -n 2p "$2" | base64 -d >"$dir/signature" 2>/dev/null || return 1
    [ "$(wc -c <"$dir/signature")" -eq 74 ] && [ "$(head -c 2 "$dir/signature")" = ED ] || return 1
    tail -c 64 "$dir/signature" >"$dir/signature.raw"
    openssl dgst -blake2b512 -binary "$1" >"$dir/hash" || return 1
    for key in $keys; do
        {
            printf '\060\052\060\005\006\003\053\145\160\003\041\000'
            echo "$key" | base64 -d | tail -c 32
        } >"$dir/key"
        ! openssl pkeyutl -verify -pubin -keyform DER -inkey "$dir/key" -rawin -in "$dir/hash" \
            -sigfile "$dir/signature.raw" >/dev/null 2>&1 || return 0
    done
    return 1
}

# In a function, so that half a download of this file does nothing.
main() {
    [ "$(uname -s)" = Linux ] || stop "This is for Linux. For macOS and Windows: $releases/latest"
    [ "$(uname -m)" = x86_64 ] || stop "Lamhix for Linux is x86-64 only for now, and this computer is $(uname -m)."
    [ -z "${SUDO_USER:-}" ] || stop "Run it without sudo: Lamhix is installed for you only."
    if ! command -v openssl >/dev/null; then
        with="the package openssl"
        for tool in "apt-get install" "dnf install" "zypper install" "pacman -S"; do
            ! command -v "${tool%% *}" >/dev/null || with="sudo $tool openssl"
        done
        stop "It checks the signature with openssl, which isn't here. Install it, then run this again: $with"
    fi

    dir=$(mktemp -d)
    trap 'rm -rf "$dir"' EXIT
    trap 'exit 1' HUP INT TERM
    get latest/download/SHA256SUMS "$dir/SHA256SUMS"
    get latest/download/SHA256SUMS.minisig "$dir/SHA256SUMS.minisig"
    signed "$dir/SHA256SUMS" "$dir/SHA256SUMS.minisig" ||
        stop "This release isn't signed by the people who make Lamhix. Nothing was installed."

    line=$(sed -n 's/^\([0-9a-f]\{64\}\) [ *]\(lamhix-[0-9][0-9.]*-linux-x86_64\.tar\.gz\)$/\1  \2/p' "$dir/SHA256SUMS")
    file=${line#*  }
    version=${file#lamhix-}; version=${version%%-*}
    [ -n "$version" ] || stop "The latest release has nothing for Linux."
    echo "Downloading Lamhix $version…"
    get "download/v$version/$file" "$dir/$file"
    (cd "$dir" && echo "$line" | sha256sum -c >/dev/null 2>&1) ||
        stop "The download is damaged. Nothing was installed; run this again."

    mkdir "$dir/lamhix"
    tar xzf "$dir/$file" -C "$dir/lamhix" --strip-components=1 --no-same-owner
    # Over one that is there, starting when you sign in stays as you set it.
    [ ! -e "${XDG_BIN_HOME:-$HOME/.local/bin}/lamhix" ] || export LAMHIX_UPDATING=1
    sh "$dir/lamhix/install.sh" "$@" </dev/null
}
main "$@"
