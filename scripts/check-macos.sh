#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
target=aarch64-apple-darwin
rustup target add "$target"

tools=$(mktemp -d)
trap 'rm -rf "$tools"' EXIT
cat >"$tools/cc" <<'EOF'
#!/bin/sh
while [ $# -gt 0 ]; do
    case "$1" in
        -o) shift; : >"$1" ;;
        *.a) printf '!<arch>\n' >"$1" ;;
    esac
    shift
done
EOF
chmod +x "$tools/cc"
export CC_aarch64_apple_darwin="$tools/cc" CXX_aarch64_apple_darwin="$tools/cc" AR_aarch64_apple_darwin="$tools/cc"

cargo clippy --workspace --all-targets --target "$target" -- -D warnings
