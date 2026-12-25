#!/bin/sh
# The first program in a container of run.sh, as root: gives the desktops what they expect
# of a computer, and then runs try.sh as an ordinary user with a message bus of its own.
mkdir -p /run/dbus
dbus-daemon --system --fork
# GNOME looks for this folder to know whether systemd runs, which it doesn't here.
rmdir /run/systemd/seats 2>/dev/null
mkdir -p /tmp/.X11-unix && chmod 1777 /tmp/.X11-unix
chmod 666 /dev/dri/* 2>/dev/null
cd /home/ann
exec setpriv --reuid ann --regid ann --init-groups env HOME=/home/ann USER=ann \
    dbus-run-session -- bash /in/src/scripts/test/linux/try.sh "$1"
