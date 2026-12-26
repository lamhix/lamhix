#!/usr/bin/env bash
# Sets the version and the sums of a release in what package managers read: packaging/arch,
# packaging/homebrew and packaging/winget. It changes these files and sends nothing.
#
#   bash packaging/set-release.sh 0.2.0 SHA256SUMS
#
# SHA256SUMS is the one of the release:
#   gh release download v0.2.0 --repo lamhix/lamhix --pattern SHA256SUMS
set -euo pipefail
[ $# = 2 ] && [ -f "$2" ] || { sed -n '2,9s/^# \{0,1\}//p' "$0"; exit 2; }
version="$1"; sums="$2"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "$version is not a version like 0.2.0" >&2; exit 2; }
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
sum() { # $1 = a file of the release
    local found
    found=$(tr -d '\r' <"$sums" | awk -v name="$1" '{ sub(/^\*/, "", $2) } $2 == name { print $1 }')
    [[ "$found" =~ ^[0-9a-f]{64}$ ]] || { echo "$sums has no sum for $1" >&2; exit 1; }
    printf %s "$found"
}
# All three first: with one missing, nothing is changed.
linux=$(sum "lamhix-$version-linux-x86_64.tar.gz")
macos=$(sum "lamhix-$version-macos-universal.dmg")
windows=$(sum "lamhix-$version-windows-x64-setup.exe")
change() { # $1 = the file, rest = for sed
    local file="$here/$1" new; shift
    new=$(mktemp); sed -E "$@" "$file" >"$new"; cat "$new" >"$file"; rm "$new"
}
change arch/PKGBUILD -e "s/^pkgver=.*/pkgver=$version/" -e "s/^pkgrel=.*/pkgrel=1/" \
    -e "s/^sha256sums=.*/sha256sums=(\"$linux\")/"
change homebrew/Casks/lamhix.rb -e "s/^  version .*/  version \"$version\"/" -e "s/^  sha256 .*/  sha256 \"$macos\"/"
for part in "" .installer .locale.en-US; do
    change "winget/Lamhix.Lamhix$part.yaml" -e "s/^PackageVersion: .*/PackageVersion: $version/" \
        -e "s/^(  InstallerSha256: ).*/\1'$windows'/" \
        -e "/^ *[A-Za-z]*Url: /s/[0-9]+\.[0-9]+\.[0-9]+/$version/g"
done
echo "Set to $version."
