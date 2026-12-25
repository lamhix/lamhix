# Lamhix on Linux

The archive of a release runs on distributions with glibc 2.35 or newer: Ubuntu 22.04 and
what is built on it (Mint, Pop!_OS, Zorin), Debian 12, Fedora, Arch and what is built on it,
openSUSE Tumbleweed. It is x86-64 only for now, and musl systems (Alpine) can't run it.

`./install.sh` tells you when a library or the program that pastes is missing.

## What differs between desktops

| | X11 (i3, dwm, Xfce) | sway, Hyprland, KDE | GNOME |
|---|---|---|---|
| The hotkey | Set in Lamhix | [Bound in the desktop](#a-key-on-wayland) | Bound in the desktop |
| Pasting into other apps | With `xdotool` | sway and Hyprland: with `wtype`; KDE: press Ctrl+V yourself | Press Ctrl+V yourself |
| Clipboard history (once it is on) | Text | Text and images | Only what was copied last when you open Lamhix |

Whatever Lamhix pastes is on the clipboard too, so Ctrl+V always works.

## A key on Wayland

Wayland gives apps no hotkeys, so bind `lamhix toggle` to one:

- **sway**, in `~/.config/sway/config`: `bindsym Mod4+space exec lamhix toggle`
- **Hyprland**, in `~/.config/hypr/hyprland.conf`: `bind = SUPER, SPACE, exec, lamhix toggle`
- **GNOME**: Settings > Keyboard > View and Customize Shortcuts > Custom Shortcuts
- **KDE**: System Settings > Keyboard > Shortcuts > Add New > Command

If the desktop doesn't find it, give the whole path: `~/.local/bin/lamhix toggle`.

## Bare window managers

dwm and others like it don't start what is set to start when you sign in. Put this in
`~/.xinitrc`, above the line that starts the window manager:

```sh
~/.local/bin/lamhix --hidden &
```

dwm also uses Alt+Space itself, to switch layouts. Pick another hotkey in Lamhix (run
`lamhix`, then Ctrl+,), or take that line out of dwm's `config.h`.

## NixOS

Programs that weren't built for NixOS need [nix-ld](https://github.com/nix-community/nix-ld)
there. In `/etc/nixos/configuration.nix`:

```nix
programs.nix-ld.enable = true;
programs.nix-ld.libraries = with pkgs; [
  libxkbcommon libxcb wayland vulkan-loader libGL fontconfig freetype
];
```

Then run `sudo nixos-rebuild switch`, sign in again, and `./install.sh` as everywhere else.
