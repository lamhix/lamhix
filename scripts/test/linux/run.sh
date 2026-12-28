#!/usr/bin/env bash
# Tries the Linux archive on the distributions and desktops people have, in containers on
# this computer, with screens that are only in memory: nothing shows up on yours. It needs
# Docker, and works on Windows (Git Bash), macOS and Linux.
#
#   bash scripts/test/linux/run.sh                      # all of it, about an hour
#   bash scripts/test/linux/run.sh arch fedora/gnome    # these only
#   ARCHIVE=lamhix-linux-x86_64.tar.gz bash scripts/test/linux/run.sh  # one that is built
#   PARTS="keys windows" bash scripts/test/linux/run.sh  # some of visual, keys, features, ai, windows, places
#
# Hyprland, on Arch and as Omarchy has it, runs in the virtual computer of vm.sh.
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
omarchy      -                               hyprland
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

if [ -n "${ARCHIVE:-}" ]; then cp "$ARCHIVE" "$out/in/lamhix-linux-x86_64.tar.gz"; else
echo "Building the archive on Ubuntu 22.04…"
docker run --rm -v "$(path "$out/in"):/out" -v "$(path "$out/in/src"):/src:ro" \
    -v lamhix-test-cargo:/cargo -v lamhix-test-target:/target \
    -e CARGO_HOME=/cargo -e RUSTUP_HOME=/cargo/rustup -e CARGO_TARGET_DIR=/target \
    ubuntu:22.04 sh /src/scripts/test/linux/build.sh >"$out/build.log" 2>&1 \
    || { tail -20 "$out/build.log"; exit 1; }
fi

try() { # $1 = distribution, $2 = desktop
    local to="$out/$1-$2"
    rm -rf "$to"; mkdir -p "$to"; chmod 777 "$to"
    if [ "$2" = hyprland ]; then in_vm "$1" "$to"; count "$1" "$2"; return; fi
    local card=()
    [ "$2" = kde ] && $has_card && card=(--device /dev/dri --cap-add SYS_ADMIN)
    # Desktops start threads with a priority that containers don't allow. Without the limit
    # Docker on Windows keeps the memory of each program that crashes, 700 MB at a time.
    docker run --rm --init --cap-add SYS_NICE "${card[@]}" --ulimit core=1 --shm-size 512m -e "PARTS=${PARTS:-}" \
        -v "$(path "$out/in"):/in:ro" -v "$(path "$to"):/out" \
        "lamhix-test:$1" sh /in/src/scripts/test/linux/start.sh "$2" >"$to/run.log" 2>&1
    count "$1" "$2"
}
count() {
    printf '%-13s %-9s %s\n' "$1" "$2" "$(awk '{n[$1]++} END {printf "%d ok, %d failed, %d skipped", n["OK"], n["FAIL"], n["SKIP"]}' "$out/$1-$2/checks.txt")"
}
in_vm() { # $1 = arch or omarchy, $2 = where the results go
    if ! $has_vm; then
        echo "SKIP  desktop                Hyprland needs a virtual computer: no /dev/kvm or /dev/dri here" >"$2/checks.txt"
        return
    fi
    docker run --rm --init --device /dev/kvm --device /dev/dri -e NODEVICE_SELECT=1 -e "PARTS=${PARTS:-}" --ulimit core=1 \
        -v lamhix-test-vm:/vm -v "$(path "$out/in"):/in:ro" -v "$(path "$2"):/out" \
        lamhix-test:vm bash /in/src/scripts/test/linux/vm.sh "$1" >"$2/run.log" 2>&1
    [ -f "$2/checks.txt" ] || echo "FAIL  desktop                $(tail -1 "$2/run.log")" >"$2/checks.txt"
}
# KDE takes pictures only with a graphics device, if a made-up one.
if docker run --rm --device /dev/dri ubuntu:22.04 true >/dev/null 2>&1; then has_card=true; else has_card=false; fi
pairs=()
has_vm=false
prepare_vm() {
    # Docker on Windows has it, but not loaded.
    docker run --rm --device /dev/kvm ubuntu:22.04 true >/dev/null 2>&1 \
        || wsl.exe -d docker-desktop -- sh -c 'modprobe kvm-intel || modprobe kvm-amd' >/dev/null 2>&1
    docker run --rm --device /dev/kvm --device /dev/dri ubuntu:22.04 true >/dev/null 2>&1 || return
    echo "Preparing the virtual computer…"
    printf 'FROM archlinux:latest\nRUN pacman -Sy --noconfirm --needed %s >/dev/null && pacman -Scc --noconfirm >/dev/null\n' \
        "qemu-base qemu-ui-opengl qemu-ui-egl-headless qemu-hw-display-virtio-vga qemu-hw-display-virtio-vga-gl qemu-hw-display-virtio-gpu qemu-hw-display-virtio-gpu-gl mesa virglrenderer openssh sshpass" \
        | docker build -t lamhix-test:vm - >"$out/vm.log" 2>&1 && has_vm=true
}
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
        case " $desktop ${pairs[*]} " in " hyprland "* | *" $name/"*) ;; *) a_few_at_a_time; prepare "$name" "$image" "$desktops" & ;; esac
        pairs+=("$name/$desktop")
    done
done <<<"$distributions"
case " ${pairs[*]} " in *"/hyprland "*) prepare_vm ;; esac
wait
for pair in "${pairs[@]}"; do
    if [ "${pair#*/}" != hyprland ] && ! docker image inspect "lamhix-test:${pair%/*}" >/dev/null 2>&1; then
        # Not the results of an earlier run.
        rm -rf "$out/${pair/\//-}"; mkdir -p "$out/${pair/\//-}"
        echo "FAIL  desktop                can't be prepared, see ${pair%/*}.log" >"$out/${pair/\//-}/checks.txt"
        continue
    fi
    a_few_at_a_time
    try "${pair%/*}" "${pair#*/}" &
done
wait

bash "$here/report.sh" "$out" | tee "$out/report.md"
! grep -qs "^FAIL" "$out"/*/checks.txt
