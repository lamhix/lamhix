#!/bin/sh
# Inside an image: installs the desktops named, a virtual screen, and the tools that the
# checks press keys and take pictures with. The names of the packages differ, nothing else.
set -e
. /etc/os-release
has() { case " $wanted " in *" $1 "*) return 0 ;; esac; return 1; }
wanted="$*"
add() { packages="$packages $*"; }
packages=
# From its source, as everyone who uses it does.
make_dwm() {
    git clone -q https://git.suckless.org/dwm /tmp/dwm
    make -s -C /tmp/dwm clean install >/dev/null 2>&1
    rm -rf /tmp/dwm
}

# What makes an Arch Linux with Hyprland an Omarchy: its settings, shortcuts and shell. All of
# its packages would be 10 GB of apps, a boot screen and a login screen.
settings_of_omarchy() {
    from=https://pkgs.omarchy.org/stable/x86_64
    mkdir /tmp/omarchy
    curl -sSfL $from/omarchy.db | bsdtar xf - -C /tmp/omarchy
    for entry in /tmp/omarchy/omarchy-[0-9]* /tmp/omarchy/omarchy-settings-[0-9]*; do
        file=$(sed -n '/%FILENAME%/{n;p}' "$entry/desc")
        curl -sSfL -o /tmp/omarchy/package "$from/$file"
        echo "$(sed -n '/%SHA256SUM%/{n;p}' "$entry/desc")  /tmp/omarchy/package" | sha256sum -c --quiet
        bsdtar xf /tmp/omarchy/package -C / usr/bin usr/share/omarchy etc/skel 2>/dev/null || true
    done
    [ -f /etc/skel/.config/hypr/hyprland.lua ]
    rm -rf /tmp/omarchy
}

case "$ID $ID_LIKE" in
*debian*)
    add ca-certificates procps file xdg-utils python3 iproute2 dbus dbus-x11 desktop-file-utils psmisc
    add mesa-vulkan-drivers fonts-dejavu-core fonts-noto-core fonts-noto-color-emoji xvfb xdotool xclip maim mousepad
    add sway wtype wl-clipboard grim python3-gi tesseract-ocr
    has i3 && add i3-wm
    has dwm && add dwm
    has xfce && add xfce4-session xfwm4 xfce4-panel xfdesktop4 xfce4-settings thunar
    has kde && add kwin-wayland plasma-workspace kde-spectacle
    has gnome && add gnome-shell gnome-session-bin gnome-settings-daemon xwayland xdg-desktop-portal-gnome pipewire wireplumber
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends $packages >/dev/null
    rm -rf /var/lib/apt/lists/*
    ;;
*fedora*)
    add procps-ng file xdg-utils python3 iproute dbus-daemon dbus-x11 desktop-file-utils psmisc which diffutils
    add mesa-vulkan-drivers dejavu-sans-fonts google-noto-sans-arabic-fonts google-noto-color-emoji-fonts
    add xorg-x11-server-Xvfb xdotool xclip maim mousepad sway wtype wl-clipboard grim python3-gobject tesseract
    has i3 && add i3
    has dwm && add git gcc make libX11-devel libXft-devel libXinerama-devel
    has xfce && add xfce4-session xfwm4 xfce4-panel xfdesktop xfce4-settings thunar
    has kde && add kwin plasma-workspace spectacle
    has gnome && add gnome-shell gnome-session gnome-settings-daemon xorg-x11-server-Xwayland xdg-desktop-portal-gnome pipewire wireplumber
    dnf install -y -q --setopt=install_weak_deps=False $packages >/dev/null
    if has dwm; then make_dwm; fi
    dnf clean all >/dev/null
    ;;
*suse*)
    add procps file xdg-utils python3 iproute2 dbus-1-daemon desktop-file-utils psmisc which gawk tar gzip
    add libvulkan1 libvulkan_lvp dejavu-fonts google-noto-sans-arabic-fonts google-noto-coloremoji-fonts
    add xorg-x11-server-Xvfb xdotool xclip maim mousepad sway wtype wl-clipboard grim python3-gobject tesseract-ocr
    has i3 && add i3
    has xfce && add xfce4-session xfwm4 xfce4-panel xfdesktop xfce4-settings thunar
    has kde && add kwin6 plasma6-workspace spectacle
    has gnome && add gnome-shell gnome-session gnome-settings-daemon xwayland xdg-desktop-portal-gnome pipewire wireplumber
    zypper -q --non-interactive refresh >/dev/null
    zypper -q --non-interactive install --no-recommends $packages >/dev/null
    zypper clean -a >/dev/null
    ;;
*arch*)
    add procps-ng file xdg-utils python iproute2 dbus desktop-file-utils psmisc which
    add vulkan-icd-loader vulkan-swrast ttf-dejavu noto-fonts noto-fonts-emoji
    add xorg-server-xvfb xdotool xclip maim mousepad sway wtype wl-clipboard grim python-gobject tesseract tesseract-data-eng
    has i3 && add i3-wm
    has dwm && add git base-devel libx11 libxft libxinerama
    has xfce && add xfce4-session xfwm4 xfce4-panel xfdesktop xfce4-settings thunar
    has kde && add kwin plasma-workspace spectacle
    has gnome && add gnome-shell gnome-session gnome-settings-daemon xorg-xwayland xdg-desktop-portal-gnome pipewire wireplumber
    has hyprland && add hyprland seatd libxkbcommon-x11
    has omarchy && add quickshell jq gum inotify-tools ttf-jetbrains-mono-nerd
    pacman -Syu --noconfirm --needed $packages >/dev/null
    if has dwm; then make_dwm; fi
    if has omarchy; then settings_of_omarchy; fi
    pacman -Scc --noconfirm >/dev/null
    ;;
*)
    echo "setup.sh doesn't know $ID" >&2
    exit 1
    ;;
esac
id ann >/dev/null 2>&1 || useradd -m -s /bin/bash ann
mkdir -p /home/ann/Downloads /home/ann/Documents
chown -R ann /home/ann
if has hyprland; then usermod -aG video,input,render ann; fi
