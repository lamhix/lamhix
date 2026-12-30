#!/bin/sh
mkdir -p /run/dbus
dbus-daemon --system --fork
rmdir /run/systemd/seats 2>/dev/null
mkdir -p /tmp/.X11-unix && chmod 1777 /tmp/.X11-unix
chmod 666 /dev/dri/* 2>/dev/null
if [ -n "${VM:-}" ]; then
    systemctl stop getty@tty1
    seatd -g ann >/out/seatd.log 2>&1 &
    export LIBSEAT_BACKEND=seatd
fi
cd /home/ann
mkdir -m 700 /tmp/run-ann && chown ann:ann /tmp/run-ann
exec setpriv --reuid ann --regid ann --init-groups env HOME=/home/ann USER=ann XDG_RUNTIME_DIR=/tmp/run-ann \
    dbus-run-session -- bash /in/src/scripts/test/linux/try.sh "$1"
