#!/bin/sh
set -e
. /etc/os-release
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
    case " $* " in *" dwm "*) make_st ;; esac
    pacman -Scc --noconfirm >/dev/null
    ;;
esac
