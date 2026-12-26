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
# With a certificate of this Mac (signing.sh), a new build is the same app to macOS and what
# you allowed stays allowed. Releases don't use it: it means nothing on another Mac.
certificate="Lamhix Local Signing"
signed=false
if $install && security find-certificate -c "$certificate" >/dev/null 2>&1; then
  if codesign --force --deep --sign "$certificate" "$app"; then
    signed=true
  else
    echo "Could not sign with \"$certificate\"; signing without a certificate."
  fi
fi
$signed || codesign --force --deep --sign - "$app"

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
  echo "Accessibility, remove Lamhix with the minus button and add it again."
else
  mkdir -p dist
  ln -s /Applications "$stage/Applications"
  dmg=dist/lamhix-$version-macos-universal.dmg
  hdiutil create -volname Lamhix -srcfolder "$stage" -ov -format UDZO "$dmg"
  echo "Built $dmg"
fi
