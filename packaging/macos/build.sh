#!/bin/bash
# Builds Lamhix.app on a Mac, without GitHub Actions.
#
#   packaging/macos/build.sh             dist/lamhix-<version>-macos-universal.dmg, for a release
#   packaging/macos/build.sh --install   for this Mac only: puts it in Applications and starts it
set -euo pipefail
cd "$(dirname "$0")/../.."

if [ "$(uname -s)" != Darwin ]; then
  echo "This builds the macOS app, so it has to run on a Mac." >&2
  exit 1
fi
case "${1:-}" in
  "") install=false ;;
  --install) install=true ;;
  *) sed -n '2,5s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
target=${CARGO_TARGET_DIR:-target}
stage=$target/macos-app
app=$stage/Lamhix.app
rm -rf "$stage"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

# GPUI compiles its Metal shaders with a tool only the full Xcode has. Without it they are
# compiled when Lamhix starts; it looks the same.
features=
if ! xcrun metal --version >/dev/null 2>&1; then
  echo "No Metal compiler (Xcode): the shaders will be compiled when Lamhix starts."
  features="--features gpui_platform/runtime_shaders"
fi

if $install; then
  cargo build --release -p lamhix --locked $features
  cp "$target/release/lamhix" "$app/Contents/MacOS/lamhix"
else
  rustup target add aarch64-apple-darwin x86_64-apple-darwin
  cargo build --release -p lamhix --locked --target aarch64-apple-darwin $features
  cargo build --release -p lamhix --locked --target x86_64-apple-darwin $features
  lipo -create -output "$app/Contents/MacOS/lamhix" \
    "$target/aarch64-apple-darwin/release/lamhix" "$target/x86_64-apple-darwin/release/lamhix"
fi
sed "s/VERSION/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"
cp assets/lamhix.icns LICENSE "$app/Contents/Resources/"
# What the libraries ask to go along with every copy that is given away.
$install || cargo run -q -p licenses --locked -- "$app/Contents/Resources/THIRD-PARTY-LICENSES.txt"
# With a certificate (signing.sh), a new build is the same app to macOS and what you allowed
# stays allowed. That of the releases is on GitHub and the Mac that made it. The one for a
# single Mac is no use in a release.
certificates=("Lamhix Release Signing")
$install && certificates+=("Lamhix Local Signing")
signed=false
for certificate in "${certificates[@]}"; do
  security find-certificate -c "$certificate" >/dev/null 2>&1 || continue
  # Never with the next one instead: to macOS that is another app, and it would ask again
  # for everything.
  if ! codesign --force --deep --sign "$certificate" "$app"; then
    echo "Could not sign with \"$certificate\", so nothing was installed or packed. If macOS asked" >&2
    echo "whether codesign may use the key, run this again and choose Always Allow." >&2
    exit 1
  fi
  signed=true
  break
done
$signed || codesign --force --deep --sign - "$app"
# macOS knows the releases by the fingerprint of their certificate.
if ! $install && [ -e packaging/macos/release.crt ]; then
  fingerprint=$(/usr/bin/openssl x509 -in packaging/macos/release.crt -noout -fingerprint -sha1 |
    sed 's/.*=//; s/://g' | tr A-F a-f)
  known_by=$(codesign -d -r- "$app" 2>/dev/null)
  case "$known_by" in
    *"$fingerprint"*) echo "Signed with the certificate of the releases." ;;
    *)
      echo "Not signed with the certificate of the releases (packaging/macos/release.crt):" >&2
      echo "after an update to this, macOS would ask everybody for everything again." >&2
      # A release must have it. For a disk image of your own it doesn't matter.
      [ -z "${LAMHIX_RELEASE:-}" ] || exit 1
      ;;
  esac
fi

if $install; then
  apps=/Applications
  pkill -x lamhix || true
  # Opening the new copy while the old one is still closing fails (error -600).
  for _ in $(seq 50); do
    pgrep -x lamhix >/dev/null || break
    sleep 0.1
  done
  # The copy it replaces stays here until the next install, without ".app" in its name, or
  # Spotlight and Launchpad would show two Lamhix.
  previous=$target/macos-previous
  if [ -e "$apps/Lamhix.app" ]; then
    rm -rf "$previous"
    mkdir -p "$previous"
    mv "$apps/Lamhix.app" "$previous/Lamhix-previous"
  fi
  mv "$app" "$apps/"
  echo "Lamhix $version is in Applications."
  # `open` hands our variables on. Those of a test copy would make this one start with the
  # test copy's data: no paired computers, no pins.
  unset LAMHIX_INSTANCE LAMHIX_SETTINGS LAMHIX_NAME LAMHIX_BIND LAMHIX_WELCOME
  opened=false
  for _ in 1 2 3 4 5; do
    if open "$apps/Lamhix.app" 2>/dev/null; then
      opened=true
      break
    fi
    sleep 1
  done
  $opened || echo "It did not start by itself: open Lamhix from Applications."
  if ! $signed; then
    echo "macOS asks for your folders again after every build like this one. To be asked only"
    echo "once more, run packaging/macos/signing.sh and then this again."
  fi
  echo "If pasting or moving windows stopped working: in System Settings > Privacy & Security >"
  echo "Accessibility (macOS 27: Device Control and Data Access, 27.3: System & App Protection"
  echo "Override), remove Lamhix with the minus button and add it again."
else
  dmg=dist/lamhix-$version-macos-universal.dmg
  packaging/macos/disk-image.sh "$app" "$dmg"
  echo "Built $dmg"
fi
