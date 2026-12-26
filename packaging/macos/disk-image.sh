#!/bin/bash
# Puts Lamhix.app in a disk image, with the window that shows where to drag it.
#
#   packaging/macos/disk-image.sh APP DMG
#   packaging/macos/disk-image.sh           the Lamhix in Applications, to look at the window:
#                                           open target/lamhix.dmg
#
# The picture and the places of the icons are in disk-image/.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
look=$root/packaging/macos/disk-image

if [ "$(uname -s)" != Darwin ]; then
  echo "This makes a macOS disk image, so it has to run on a Mac." >&2
  exit 1
fi
case $# in
  0)
    app=/Applications/Lamhix.app dmg=$root/target/lamhix.dmg
    # One that is still open has the same name, and Finder would show its picture for this one.
    for older in /Volumes/Lamhix*; do
      [ ! -d "$older/.background" ] || hdiutil detach "$older"
    done
    ;;
  2) app=$1 dmg=$2 ;;
  *) sed -n '2,6s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac
if [ ! -d "$app" ]; then
  echo "There is no $app." >&2
  exit 1
fi

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$(dirname "$dmg")" "$stage/.background"
# ditto keeps the signature as it is.
ditto "$app" "$stage/Lamhix.app"
ln -s /Applications "$stage/Applications"
# One picture for both kinds of screens.
tiffutil -cathidpicheck "$look/background.png" "$look/background@2x.png" \
  -out "$stage/.background/background.tiff"
cp "$look/DS_Store" "$stage/.DS_Store"
# HFS+: the layout names the picture in a way that Finder may not follow on APFS.
hdiutil create -volname Lamhix -fs HFS+ -srcfolder "$stage" -ov -format UDZO "$dmg"
