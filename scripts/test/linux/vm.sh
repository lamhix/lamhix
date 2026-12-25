#!/bin/bash
# Hyprland draws only on a graphics card, which a container has none of. So this starts a
# whole computer in one, with a made-up card: Arch Linux with Hyprland ($1 = arch), or that
# with the settings and the shell of Omarchy ($1 = omarchy), and runs start.sh in it. The
# disks stay in /vm for the next run; what a run changes on them is forgotten.
set -uo pipefail
cd /vm
image=Arch-Linux-x86_64-basic.qcow2
from=https://geo.mirror.pkgbuild.com/images/latest
chmod 666 /dev/dri/* 2>/dev/null

start() { # $1 = disk, then more for qemu
    local disk=$1; shift
    qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 4G -drive "file=$disk,if=virtio,discard=unmap" \
        -nic user,model=virtio-net-pci,hostfwd=tcp::2222-:22 \
        -vga none -device virtio-vga-gl,xres=1600,yres=1000 -display egl-headless,rendernode=/dev/dri/renderD128 \
        -device virtio-tablet-pci -device virtio-keyboard-pci "$@" >/tmp/qemu.log 2>&1 &
    computer=$!
    for _ in $(seq 60); do there true 2>/dev/null && return 0; sleep 1; done
    echo "the computer did not start: $(tail -1 /tmp/qemu.log)"; return 1
}
# The name and the password are those of the image, which only this container can reach.
options=(-q -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=3)
there() { sshpass -p arch ssh "${options[@]}" -p 2222 arch@localhost "$@"; }

(
    flock 9
    if [ ! -f $image ]; then
        curl -sSfL -o new "$from/$image" && echo "$(curl -sSfL "$from/$image.SHA256" | cut -d' ' -f1)  new" \
            | sha256sum -c --quiet && mv new $image || { echo "can't download $from/$image"; exit 1; }
    fi
    # Made again when setup.sh changes, as the images of the containers are.
    if [ "$(cat "$1.made" 2>/dev/null)" != "$(sha256sum </in/src/scripts/test/linux/setup.sh)" ]; then
        rm -f "$1.made"; qemu-img create -q -f qcow2 -b $image -F qcow2 "$1.qcow2"
        start "$1.qcow2" || exit 1
        there "cat >setup.sh; sudo sh setup.sh hyprland $1" </in/src/scripts/test/linux/setup.sh || exit 1
        there sudo systemctl poweroff; wait $computer
        sha256sum </in/src/scripts/test/linux/setup.sh >"$1.made"
    fi
) 9>/vm/lock || exit 1

start "$1.qcow2" -snapshot || exit 1
tar cf - -C / in | there "sudo tar xf - -C /; sudo mkdir -m 777 -p /out"
# Not over the connection: it stays open for as long as a program of the desktop holds it.
there "sudo env VM=1 PARTS='${PARTS:-}' sh /in/src/scripts/test/linux/start.sh hyprland >/tmp/run.log 2>&1 </dev/null; tail -20 /tmp/run.log"
there "sudo tar cf - -C /out ." | tar xf - -C /out
kill $computer
