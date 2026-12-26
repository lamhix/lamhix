#!/usr/bin/env bash
# macOS: makes a disk image with packaging/macos/disk-image.sh and looks at what is in it.
# How its window looks is for run-by-hand.sh.
#   bash scripts/test/unix/check-disk-image.sh          # with the release build
#   bash scripts/test/unix/check-disk-image.sh FILE.dmg # one that is already made
set -uo pipefail
source "$(cd "$(dirname "$0")" && pwd)/common.sh"
[ "$(uname)" = Darwin ] || { echo "SKIP disk image: only on macOS"; exit 0; }
failed=0
check() { # $1 = name, rest = command
    local name="$1"; shift
    if "$@" >/dev/null 2>&1; then echo "OK $name"; else echo "FAIL $name"; failed=1; fi
}

work=$(mktemp -d)
mount="$work/mount"
trap 'hdiutil detach -quiet "$mount" 2>/dev/null; rm -rf "$work"' EXIT
dmg="${1:-}"
if [ -z "$dmg" ]; then
    app="$work/Lamhix.app"
    mkdir -p "$app/Contents/MacOS"
    cp "$exe" "$app/Contents/MacOS/lamhix"
    sed "s/VERSION/0.0.0/g" "$root/packaging/macos/Info.plist" >"$app/Contents/Info.plist"
    codesign --force --sign - "$app" 2>/dev/null
    dmg="$work/lamhix.dmg"
    check "it is made" "$root/packaging/macos/disk-image.sh" "$app" "$dmg"
fi
mkdir "$mount"
if ! hdiutil attach -nobrowse -readonly -noautoopen -mountpoint "$mount" "$dmg" >/dev/null; then
    echo "FAIL it opens"
    exit 1
fi

check "the app is whole" codesign --verify --deep --strict "$mount/Lamhix.app"
check "Applications leads there" test "$(readlink "$mount/Applications")" = /Applications
check "the window has its layout" cmp "$mount/.DS_Store" "$root/packaging/macos/disk-image/DS_Store"
# One picture for ordinary screens and one for Retina.
check "the picture is there twice" test \
    "$(tiffutil -info "$mount/.background/background.tiff" 2>/dev/null | grep -c "Image Width")" = 2
check "the layout names the picture" grep -q "/.background/background.tiff" "$mount/.DS_Store"
# With this record, Finder shows no picture since macOS 26.2.
check "nothing hides the picture" test "$(LC_ALL=C grep -c pBBk "$mount/.DS_Store")" = 0
# The layout names the disk: with another name, Finder looks for the picture elsewhere.
check "the disk is called Lamhix" test \
    "$(diskutil info "$mount" | sed -n 's/^ *Volume Name: *//p')" = Lamhix
exit $failed
