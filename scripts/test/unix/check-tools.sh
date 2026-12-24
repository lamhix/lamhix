#!/usr/bin/env bash
# Says what this computer still needs for the test runs and how to get it. Installs
# nothing itself. Exit code 1 if something is missing without which nothing can be built.
set -uo pipefail
missing=0
have() { command -v "$1" >/dev/null 2>&1; }
good() { printf 'ok       %s\n' "$1"; }
need() { missing=1; printf 'MISSING  %s\n         %s\n' "$1" "$2"; }
want() { printf 'skipped  %s\n         %s\n' "$1" "$2"; }

have cargo && good "Rust: $(cargo --version)" || need "Rust" "https://rustup.rs, then: rustup update stable"
for part in clippy rustfmt; do
    have "cargo-${part/rustfmt/fmt}" || need "$part" "rustup component add $part"
done
have python3 && good "python3" || want "The extensions of the store can't be tried without python3" "install python3"

if [ "$(uname)" = Darwin ]; then
    xcode-select -p >/dev/null 2>&1 && good "Command Line Tools" || need "Command Line Tools" "xcode-select --install"
    # A picture of one pixel; without the permission it fails.
    if screencapture -x -R0,0,1,1 /tmp/lamhix-probe.png 2>/dev/null && [ -s /tmp/lamhix-probe.png ]; then
        good "Pictures of the screen"
    else
        want "The pictures will be missing or empty" \
            "System Settings > Privacy & Security > Screen Recording: allow the terminal, then open it again"
    fi
    rm -f /tmp/lamhix-probe.png
    # Shift alone changes nothing in the app in front.
    osascript -e 'tell application "System Events" to key code 56' >/dev/null 2>&1 && good "Key presses" \
        || want "The key presses won't run" \
            "System Settings > Privacy & Security > Accessibility: allow the terminal, then open it again"
else
    if have apt-get; then
        install="sudo apt-get install -y"
        libraries="build-essential pkg-config libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb1-dev libfontconfig-dev libvulkan-dev libgtk-3-dev libxdo-dev"
    elif have dnf; then
        install="sudo dnf install -y"
        libraries="gcc gcc-c++ pkgconf-pkg-config libxkbcommon-x11-devel wayland-devel libX11-devel libxcb-devel fontconfig-devel vulkan-loader-devel gtk3-devel libxdo-devel"
    elif have pacman; then
        install="sudo pacman -S --needed"
        libraries="base-devel libxkbcommon-x11 wayland libx11 libxcb fontconfig vulkan-icd-loader vulkan-headers gtk3 xdotool"
    else
        install="install with your package manager:"
        libraries="a C compiler, pkg-config, and the development files of xkbcommon-x11, wayland, x11-xcb, xcb, fontconfig, vulkan, gtk3 and xdo"
    fi
    lost=
    have pkg-config || lost="pkg-config"
    if [ -z "$lost" ]; then
        for library in xkbcommon-x11 wayland-client x11-xcb xcb fontconfig vulkan gtk+-3.0; do
            pkg-config --exists "$library" || lost="$lost $library"
        done
    fi
    have cc || lost="$lost cc"
    [ -z "$lost" ] && good "Libraries to build with" || need "Libraries to build with:$lost" "$install $libraries"

    { have xdg-open && have file; } && good "Opening files" \
        || want "The text file to paste into won't open by itself" "$install xdg-utils file"
    if [ -n "${WAYLAND_DISPLAY:-}" ]; then
        { have grim || have gnome-screenshot; } && good "Pictures of the screen" \
            || want "There will be no pictures" "$install grim (Sway, Hyprland) or gnome-screenshot (GNOME)"
        have wtype && good "Key presses" || want "The key presses won't run" "$install wtype (not on GNOME)"
        have wl-paste && good "The clipboard" || want "The clipboard can't be checked" "$install wl-clipboard"
    elif [ -n "${DISPLAY:-}" ]; then
        { have maim || have import; } && good "Pictures of the screen" || want "There will be no pictures" "$install maim"
        have xdotool && good "Key presses" || want "The key presses won't run" "$install xdotool"
        { have xclip || have xsel; } && good "The clipboard" || want "The clipboard can't be checked" "$install xclip"
    else
        want "There is no screen here, so Lamhix can't open" "run this in a desktop session, or with: xvfb-run -a"
    fi
fi
exit $missing
