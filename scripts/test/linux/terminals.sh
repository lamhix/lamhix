#!/bin/sh
# Inside an image, after setup.sh: a terminal for Wayland (foot) and one for X11 (st), which
# run-interactive.sh pastes in, and a file manager (Thunar) that run-convert.sh selects files in.
set -e
. /etc/os-release
# From its source, as everyone who uses it does.
make_st() {
    git clone -q https://git.suckless.org/st /tmp/st
    make -s -C /tmp/st clean install >/dev/null 2>&1
    rm -rf /tmp/st
}

case "$ID $ID_LIKE" in
*debian*)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends foot stterm thunar >/dev/null
    rm -rf /var/lib/apt/lists/*
    ;;
*fedora*)
    dnf install -y -q --setopt=install_weak_deps=False foot st thunar >/dev/null
    dnf clean all >/dev/null
    ;;
*suse*)
    zypper -q --non-interactive refresh >/dev/null
    zypper -q --non-interactive install --no-recommends foot st thunar >/dev/null
    zypper clean -a >/dev/null
    ;;
*arch*)
    pacman -Syu --noconfirm --needed foot thunar >/dev/null
    # What builds dwm builds it too.
    case " $* " in *" dwm "*) make_st ;; esac
    pacman -Scc --noconfirm >/dev/null
    ;;
esac
