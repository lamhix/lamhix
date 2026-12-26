#!/usr/bin/env bash
# The one line that installs Lamhix (packaging/linux/get.sh), on every distribution, in
# containers on this computer: from a release made here and signed with a key of its own, that
# it installs, updates and removes, and that it refuses what somebody changed. It needs
# Docker, and works on Windows (Git Bash), macOS and Linux. Nothing is sent anywhere.
#
#   bash scripts/test/linux/run-get.sh                   # the archive run.sh made last
#   bash scripts/test/linux/run-get.sh FILE.tar.gz       # another one
#   ONLY="arch fedora" bash scripts/test/linux/run-get.sh
set -uo pipefail
export MSYS_NO_PATHCONV=1
path() { if command -v cygpath >/dev/null; then cygpath -m "$1"; else printf %s "$1"; fi; }

if [ "${1:-}" != --inside ]; then
    root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
    archive="${1:-$root/target/test-linux/in/lamhix-linux-x86_64.tar.gz}"
    [ -f "$archive" ] || { echo "There is no $archive: run scripts/test/linux/run.sh first."; exit 1; }
    archive="$(cd "$(dirname "$archive")" && pwd)/$(basename "$archive")"
    out="$root/target/test-linux/get"; mkdir -p "$out"
    names=
    for name in ${ONLY:-ubuntu-22.04 ubuntu-24.04 ubuntu-26.04 debian fedora arch manjaro opensuse}; do
        # run.sh makes these images; what it hasn't made yet isn't tried.
        docker image inspect "lamhix-test:$name" >/dev/null 2>&1 || { echo "SKIP $name: no lamhix-test:$name"; continue; }
        names="$names $name"
        docker run --rm -v "$(path "$root"):/src:ro" -v "$(path "$archive"):/archive.tar.gz:ro" --entrypoint bash \
            "lamhix-test:$name" -c "sed 's/\r\$//' /src/scripts/test/linux/run-get.sh >/run-get.sh; exec bash /run-get.sh --inside" \
            >"$out/$name.txt" 2>&1 &
    done
    wait
    failed=0
    for name in $names; do
        printf '%-13s %s ok, %s failed\n' "$name" "$(grep -c '^OK ' "$out/$name.txt")" "$(grep -c '^FAIL ' "$out/$name.txt")"
        grep -A4 '^FAIL ' "$out/$name.txt"
        grep -q '^DONE$' "$out/$name.txt" || { echo "FAIL $name did not get to the end:"; tail -3 "$out/$name.txt"; failed=1; }
        ! grep -q '^FAIL ' "$out/$name.txt" || failed=1
    done
    exit $failed
fi

check() { # $1 = name, rest = command
    local name="$1" said; shift
    if said=$("$@" 2>&1); then echo "OK $name"; else echo "FAIL $name"; echo "$said" | tail -4 | sed 's/^/     /'; fi
}
# What a desktop has and these images may not.
if ! command -v curl || ! command -v openssl; then
    if command -v apt-get; then apt-get update -qq; apt-get install -y -qq --no-install-recommends curl openssl
    elif command -v dnf; then dnf install -y -q curl openssl
    else exit 1; fi
fi >/dev/null 2>&1

version=$(sed -n 's/^version = "\(.*\)"/\1/p' /src/Cargo.toml | head -1 | tr -d '\r')
file="lamhix-$version-linux-x86_64.tar.gz"
work=$(mktemp -d); chmod 755 "$work"; cd "$work" || exit 1
openssl genpkey -algorithm ed25519 -out mine.pem; openssl genpkey -algorithm ed25519 -out other.pem
id=12345678
public() { { printf 'Ed%s' $id; openssl pkey -in "$1" -pubout -outform DER | tail -c 32; } | base64 -w0; }
sign() { # $1 = the key, $2 = the file
    openssl dgst -blake2b512 -binary "$2" >hash
    openssl pkeyutl -sign -inkey "$1" -rawin -in hash -out raw
    printf 'untrusted comment: test\n%s\ntrusted comment: test\n' "$({ printf 'ED%s' $id; cat raw; } | base64 -w0)" >"$2.minisig"
}
# The script as people get it, with the key of these tests in place of the real one.
real=$(sed -n '2p' /src/crates/lamhix-core/src/update.pub | tr -d '\r')
sed -e 's/\r$//' -e "s|^$real\$|$(public mine.pem)|" /src/packaging/linux/get.sh >get.sh
release() { # $1 = its folder
    mkdir -p "$1/latest/download" "$1/download/v$version"
    cp /archive.tar.gz "$1/download/v$version/$file"
    { echo "$(printf '%064d' 0)  lamhix-$version-windows-x64-setup.exe"
      (cd "$1/download/v$version" && sha256sum "$file"); } >"$1/latest/download/SHA256SUMS"
    sign mine.pem "$1/latest/download/SHA256SUMS"
}
release good
for bad in sums archive key none; do cp -r good "bad-$bad"; done
sed -i 's/^0000/1111/' bad-sums/latest/download/SHA256SUMS
echo x >>"bad-archive/download/v$version/$file"
sign other.pem bad-key/latest/download/SHA256SUMS
rm bad-none/latest/download/SHA256SUMS.minisig
chmod -R a+rX .
python3 -m http.server 8000 --bind 127.0.0.1 >/dev/null 2>&1 & server=$!
for _ in $(seq 50); do curl -fs http://127.0.0.1:8000/get.sh >/dev/null && break; sleep 0.1; done

home=/home/ann; [ -d $home ] || useradd -m ann
as() { setpriv --reuid ann --regid "$(id -g ann)" --init-groups env HOME=$home USER=ann "$@"; }
# The line itself, with what comes after `sh`.
line() { # $1 = the release, rest = for sh
    local from="$1"; shift
    # shellcheck disable=SC2016
    as LAMHIX_RELEASES="http://127.0.0.1:8000/$from" sh -c \
        'curl -fsSL http://127.0.0.1:8000/get.sh | sh "$@"' sh "$@"
}
bin=$home/.local/bin/lamhix
entry=$home/.local/share/applications/lamhix.desktop
login=$home/.config/autostart/lamhix.desktop
refuses() { # $1 = the release, $2 = what it says
    local said; said=$(line "$1" 2>&1); local code=$?
    echo "$said"; [ $code != 0 ] && [ ! -e $bin ] && [ ! -e $entry ] && echo "$said" | grep -q "$2"
}
rm -f $bin $entry $login
check "it refuses other sums" refuses bad-sums "isn't signed by"
check "it refuses another archive" refuses bad-archive "is damaged"
check "it refuses the key of another" refuses bad-key "isn't signed by"
check "it refuses one without a signature" refuses bad-none "Could not download .*minisig"
half() { head -c $(($(wc -c <get.sh) * 3 / 4)) get.sh | as LAMHIX_RELEASES=http://127.0.0.1:8000/good sh; [ ! -e $bin ]; }
check "half of it does nothing" half
sudo_says() { local said; said=$(as SUDO_USER=ann LAMHIX_RELEASES=http://127.0.0.1:8000/good sh get.sh 2>&1); echo "$said"; [ ! -e $bin ] && echo "$said" | grep -q "without sudo"; }
check "it says to leave out sudo" sudo_says
without_openssl() {
    local tool said; mkdir -p few
    for tool in sh uname mktemp rm; do ln -sf "$(command -v $tool)" few/; done
    for tool in apt-get dnf zypper pacman; do ! command -v $tool >/dev/null || ln -sf "$(command -v $tool)" few/; done
    said=$(as PATH="$work/few" sh "$work/get.sh" 2>&1); echo "$said"; echo "$said" | grep -q "run this again: sudo .* openssl"
}
check "without openssl it says how to get it" without_openssl

check "it installs" line good
check "the program is there" test "$(as $bin --version)" = "lamhix $version"
check "the menu entry is there" grep -q "^Exec=$bin" $entry
check "it starts when you sign in" test -f $login
rm -f $login
check "it installs over itself" line good
check "signing in stays as it was" test ! -e $login
check "it leaves nothing in /tmp" bash -c '! ls -d /tmp/*/SHA256SUMS* /tmp/*/lamhix/install.sh 2>/dev/null | grep .'
check "it removes" line good -s -- --uninstall
check "nothing is left" bash -c "[ ! -e $bin ] && [ ! -e $entry ] && [ ! -e $login ]"
kill $server
echo DONE
