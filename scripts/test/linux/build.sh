#!/bin/sh
# Inside Ubuntu 22.04: makes the archive people download, as .github/workflows/release.yml
# does. The source is in /src, the archive goes to /out; run.sh starts this.
set -e
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends curl ca-certificates git build-essential pkg-config \
    libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb1-dev libfontconfig-dev \
    libvulkan-dev libgtk-3-dev libxdo-dev >/dev/null
command -v cargo >/dev/null || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal >/dev/null 2>&1
. "$CARGO_HOME/env"
cd /src
cargo build --quiet --release -p lamhix --locked
name=lamhix-linux-x86_64
rm -rf "/tmp/$name"; mkdir -p "/tmp/$name"
cargo run -q -p licenses --locked -- "/tmp/$name/THIRD-PARTY-LICENSES.txt"
cp "$CARGO_TARGET_DIR/release/lamhix" packaging/linux/lamhix.desktop packaging/linux/install.sh LICENSE "/tmp/$name/"
cp assets/lamhix-256.png "/tmp/$name/lamhix.png"
tar czf "/out/$name.tar.gz" -C /tmp "$name"
ls -l /out
