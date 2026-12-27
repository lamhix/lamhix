#!/usr/bin/env bash
# The package for Arch (packaging/arch), in a container on this computer: it is built from an
# archive, installed, looked at and removed. It needs Docker, and works on Windows (Git Bash),
# macOS and Linux. Nothing is sent anywhere.
#
#   bash scripts/test/linux/run-package.sh                  # the archive run.sh made last
#   bash scripts/test/linux/run-package.sh FILE.tar.gz      # another one
set -uo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
export MSYS_NO_PATHCONV=1
path() { if command -v cygpath >/dev/null; then cygpath -m "$1"; else printf %s "$1"; fi; }

if [ "${1:-}" != --inside ]; then
    archive="${1:-$root/target/test-linux/in/lamhix-linux-x86_64.tar.gz}"
    [ -f "$archive" ] || { echo "There is no $archive: run scripts/test/linux/run.sh first."; exit 1; }
    # The one run.sh made has what the package needs already.
    image=lamhix-test:arch
    docker image inspect "$image" >/dev/null 2>&1 || image=archlinux:base-devel
    exec docker run --rm -v "$(path "$root"):/src:ro" -v "$(path "$(cd "$(dirname "$archive")" && pwd)/$(basename "$archive")"):/archive.tar.gz:ro" \
        --entrypoint bash "$image" -c "sed 's/\r\$//' /src/scripts/test/linux/run-package.sh >/run-package.sh; exec bash /run-package.sh --inside"
fi

failed=0
check() { # $1 = name, rest = command
    local name="$1" said; shift
    if said=$("$@" 2>&1); then echo "OK $name"; else echo "FAIL $name"; echo "$said" | tail -5 | sed 's/^/     /'; failed=1; fi
}
says() { # $1 = what, rest = command
    local what="$1"; shift
    "$@" 2>&1 | tee /dev/stderr | grep -qF -- "$what"
}
work=$(mktemp -d)
sed 's/\r$//' /src/packaging/arch/PKGBUILD >"$work/PKGBUILD"
sed 's/\r$//' /src/packaging/arch/lamhix.install >"$work/lamhix.install"
. "$work/PKGBUILD"
check "its version is that of Lamhix" test "$pkgver" = "$(sed -n 's/^version = "\(.*\)"/\1/p' /src/Cargo.toml | head -1 | tr -d '\r')"

# The archive under the name it has in a release: then makepkg doesn't look for it there.
mkdir "$work/in"; tar xf /archive.tar.gz -C "$work/in"
mv "$work/in/"* "$work/in/$_name" 2>/dev/null
tar czf "$work/$_name.tar.gz" -C "$work/in" "$_name"; rm -r "$work/in"
id builder >/dev/null 2>&1 || useradd -m builder
chown -R builder "$work"; cd "$work"
make() { setpriv --reuid builder --regid "$(id -g builder)" --init-groups env HOME=/home/builder makepkg -f --nodeps "$@"; }
refuses() { ! make; }
check "it refuses an archive with another sum" refuses
sed -i "s/^sha256sums=.*/sha256sums=(\"$(sha256sum "$_name.tar.gz" | cut -d' ' -f1)\")/" PKGBUILD
check "it builds" make
# What the AUR shows is what the PKGBUILD says: tools/release changes both.
says_the_same() {
    diff <(cd "$1" && setpriv --reuid builder --regid "$(id -g builder)" --init-groups env HOME=/home/builder makepkg --printsrcinfo) \
        <(sed 's/\r$//' /src/packaging/arch/.SRCINFO)
}
mkdir "$work/as-it-is"; for file in PKGBUILD lamhix.install; do sed 's/\r$//' "/src/packaging/arch/$file" >"$work/as-it-is/$file"; done
chown -R builder "$work/as-it-is"
check "its .SRCINFO says the same" says_the_same "$work/as-it-is"
package=$(ls "$work"/*.pkg.tar.* 2>/dev/null | head -1)
[ -n "$package" ] || exit 1

# shellcheck disable=SC2154
missing=$(pacman -T "${depends[@]}")
# shellcheck disable=SC2086
[ -z "$missing" ] || pacman -Syu --noconfirm --needed ${missing/vulkan-driver/vulkan-swrast} >/dev/null 2>&1
check "it installs" pacman -U --noconfirm "$package"
check "all its libraries are there" bash -c '! ldd /usr/bin/lamhix | grep "not found"'
# Each library it names comes from a package it asks for, or from one that those bring.
owners() {
    local file owner bad=0
    for file in $(readelf -d /usr/bin/lamhix | sed -n 's/.*NEEDED.*\[\(.*\)\]/\1/p'); do
        owner=$(pacman -Qqo "/usr/lib/$file") || { bad=1; continue; }
        printf '%s\n' "${depends[@]}" | grep -qx "$owner" || { echo "$file is from $owner, which depends doesn't name"; bad=1; }
    done
    return $bad
}
check "it asks for every package it needs" owners
check "the program starts" says "lamhix $pkgver" timeout 10 lamhix --version
check "the menu entry is right" bash -c "! command -v desktop-file-validate >/dev/null || desktop-file-validate /usr/share/applications/lamhix.desktop"
check "its licenses are there" test -s "/usr/share/licenses/$pkgname/THIRD-PARTY-LICENSES.txt"
check "it removes" pacman -R --noconfirm "$pkgname"
check "nothing is left" bash -c '! find /usr /etc /opt -iname "*lamhix*" 2>/dev/null | grep .'
exit $failed
