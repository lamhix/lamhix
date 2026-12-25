#!/bin/sh
# The first program in a container of run.sh, or in the computer of vm.sh, as root: gives the desktops what they expect
# of a computer, and then runs try.sh as an ordinary user with a message bus of its own.
mkdir -p /run/dbus
dbus-daemon --system --fork
# GNOME looks for this folder to know whether systemd runs, which it doesn't here.
rmdir /run/systemd/seats 2>/dev/null
mkdir -p /tmp/.X11-unix && chmod 1777 /tmp/.X11-unix
chmod 666 /dev/dri/* 2>/dev/null
# Hands a desktop the graphics card and the keyboard.
if [ -n "${VM:-}" ]; then
    systemctl stop getty@tty1
    seatd -g ann >/out/seatd.log 2>&1 &
    export LIBSEAT_BACKEND=seatd
fi
cd /home/ann
# Before the message bus: what that starts looks for its files there.
mkdir -m 700 /tmp/run-ann && chown ann:ann /tmp/run-ann
exec setpriv --reuid ann --regid ann --init-groups env HOME=/home/ann USER=ann XDG_RUNTIME_DIR=/tmp/run-ann \
    dbus-run-session -- bash /in/src/scripts/test/linux/try.sh "$1"
