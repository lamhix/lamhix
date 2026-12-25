# Lamhix on Linux

The archive of a release runs on distributions with glibc 2.35 or newer: Ubuntu 22.04 and
what is built on it (Mint, Pop!_OS, Zorin), Debian 12, Fedora, Arch and what is built on it,
openSUSE Tumbleweed. It is x86-64 only for now, and musl systems (Alpine) can't run it.

It needs no graphics card: any computer that shows a desktop can draw it, on the processor
if need be. `./install.sh` tells you when a driver, a library or the program that pastes on
X11 is missing.

## What differs between desktops

| | X11 (i3, dwm, Xfce) | sway, Hyprland, Omarchy | KDE | GNOME |
|---|---|---|---|---|
| The hotkey | Yes | Yes | Yes | Yes, but Alt+Space is GNOME's own: pick another |
| Pasting into other apps | With `xdotool` | Yes | Yes | It asks you once |
| Clipboard history (once it is on) | Yes | Yes | Yes | Yes |

Whatever Lamhix pastes is on the clipboard too, so Ctrl+V always works.

**The hotkey.** Wayland has none for apps, so Lamhix asks the desktop for it, and gives it
back when it quits. If the desktop or another app uses the key already, Lamhix leaves it to
them and tells you: pick another in its settings (run `lamhix`, then Ctrl+,). Omarchy uses
Alt+Space only if you installed its dictation.

**Pasting on GNOME.** The first time, GNOME asks whether Lamhix may control the computer: turn
on Allow Remote Interaction, then Share. Lamhix only ever presses Ctrl+V with it. If you say
no, or your GNOME can't remember the answer, Lamhix copies and you press Ctrl+V.

## Other Wayland desktops

On those that aren't in the table, bind `lamhix toggle` to a key in the desktop's own settings.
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
