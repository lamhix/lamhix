#!/usr/bin/env bash
# Tries the Linux archive on the distributions and desktops people have, in containers on
# this computer, with screens that are only in memory: nothing shows up on yours. It needs
# Docker, and works on Windows (Git Bash), macOS and Linux.
#
#   bash scripts/test/linux/run.sh                      # all of it, about an hour
#   bash scripts/test/linux/run.sh arch fedora/gnome    # these only
#
# Writes target/test-linux/report.md, a table with a row for each distribution and a column
# for each desktop, and a folder for each pair with its pictures and logs. The images stay
# for the next run; `docker image prune` and `docker volume prune` take them away. What
# containers can't show is a real graphics card.
set -uo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"; root="$(cd "$here/../../.." && pwd)"
out="$root/target/test-linux"
# How many desktops at a time; each takes about two processors.
at_once=${AT_ONCE:-4}

# A name, the image, and the desktops: those its people use, and one plain one for X11 (i3)
# and for Wayland (sway).
distributions='
ubuntu-22.04 ubuntu:22.04                    i3 sway gnome
ubuntu-24.04 ubuntu:24.04                    i3 sway gnome xfce
ubuntu-26.04 ubuntu:26.04                    i3 sway gnome
debian       debian:stable                   i3 sway gnome xfce kde dwm
fedora       fedora:latest                   i3 sway gnome kde dwm
arch         archlinux:latest                i3 sway gnome xfce kde dwm hyprland
manjaro      manjarolinux/base:latest        i3 sway xfce kde
opensuse     opensuse/tumbleweed:latest      i3 sway xfce kde
'
chosen() { # $1 = distribution, $2 = desktop
    [ ${#only[@]} -eq 0 ] && return 0
    local one; for one in "${only[@]}"; do [ "$one" = "$1" ] || [ "$one" = "$1/$2" ] && return 0; done
    return 1
}
only=("$@")
# Git Bash would make Windows paths of those inside the containers.
export MSYS_NO_PATHCONV=1
path() { if command -v cygpath >/dev/null; then cygpath -m "$1"; else printf %s "$1"; fi; }

mkdir -p "$out"
# The files as they are here, without what git leaves out.
rm -rf "$out/in"; mkdir -p "$out/in/src"
(cd "$root" && git ls-files -co --exclude-standard | grep -v "^docs/screenshots" | tar cf - -T -) | tar xf - -C "$out/in/src"
find "$out/in/src" -name '*.sh' -exec sed -i.bak 's/\r$//' {} + -exec rm -f {}.bak \;

echo "Building the archive on Ubuntu 22.04…"
docker run --rm -v "$(path "$out/in"):/out" -v "$(path "$out/in/src"):/src:ro" \
    -v lamhix-test-cargo:/cargo -v lamhix-test-target:/target \
    -e CARGO_HOME=/cargo -e RUSTUP_HOME=/cargo/rustup -e CARGO_TARGET_DIR=/target \
    ubuntu:22.04 sh /src/scripts/test/linux/build.sh >"$out/build.log" 2>&1 \
    || { tail -20 "$out/build.log"; exit 1; }

try() { # $1 = distribution, $2 = desktop
    local to="$out/$1-$2"
    rm -rf "$to"; mkdir -p "$to"; chmod 777 "$to"
    local card=()
    case "$2" in kde | hyprland) $has_card && card=(--device /dev/dri --cap-add SYS_ADMIN) ;; esac
    # Desktops start threads with a priority that containers don't allow. Without the limit
    # Docker on Windows keeps the memory of each program that crashes, 700 MB at a time.
    docker run --rm --init --cap-add SYS_NICE "${card[@]}" --ulimit core=1 --shm-size 512m \
        -v "$(path "$out/in"):/in:ro" -v "$(path "$to"):/out" \
        "lamhix-test:$1" sh /in/src/scripts/test/linux/start.sh "$2" >"$to/run.log" 2>&1
    printf '%-13s %-9s %s\n' "$1" "$2" "$(awk '{n[$1]++} END {printf "%d ok, %d failed, %d skipped", n["OK"], n["FAIL"], n["SKIP"]}' "$to/checks.txt")"
}
# KDE takes pictures only with a graphics device, if a made-up one.
if docker run --rm --device /dev/dri ubuntu:22.04 true >/dev/null 2>&1; then has_card=true; else has_card=false; fi
pairs=()
prepare() { # $1 = distribution, $2 = its image, $3 = the desktops
    echo "Preparing $1…"
    docker build -t "lamhix-test:$1" --build-arg "BASE=$2" --build-arg "DESKTOPS=$3" "$(path "$here")" \
        >"$out/$1.log" 2>&1 || echo "$1 can't be prepared, see $out/$1.log"
}
a_few_at_a_time() { while [ "$(jobs -rp | wc -l)" -ge "$at_once" ]; do sleep 1; done; }
while read -r name image desktops; do
    [ -n "$name" ] || continue
    for desktop in $desktops; do
        chosen "$name" "$desktop" || continue
        case " ${pairs[*]} " in *" $name/"*) ;; *) a_few_at_a_time; prepare "$name" "$image" "$desktops" & ;; esac
        pairs+=("$name/$desktop")
    done
done <<<"$distributions"
wait
for pair in "${pairs[@]}"; do
    docker image inspect "lamhix-test:${pair%/*}" >/dev/null 2>&1 || continue
    a_few_at_a_time
    try "${pair%/*}" "${pair#*/}" &
done
wait

bash "$here/report.sh" "$out" | tee "$out/report.md"
! grep -qs "^FAIL" "$out"/*/checks.txt
