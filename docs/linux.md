# Lamhix on Linux

One line installs it on all distributions, and brings a newer one over it:

```sh
curl -fsSL https://raw.githubusercontent.com/lamhix/lamhix/main/packaging/linux/get.sh | sh
```

[The script](../packaging/linux/get.sh) downloads the latest release, checks with `openssl` that
it is signed by the people who make Lamhix, and runs the `install.sh` in it. With
`sh -s -- --uninstall` at the end in place of `sh` it removes Lamhix. You can do the same by
hand: there is one archive for all distributions, with `./install.sh` in it.

`install.sh` looks which distribution you have, and which desktop, and tells you what is left to do there: the command for a package that is missing,
or the line that starts Lamhix when you sign in. It installs no packages and changes none of
your settings itself. Then it opens Lamhix.

## Tested on

| | Desktops |
|---|---|
| Ubuntu 22.04, 24.04, 26.04 | GNOME, i3, sway; Xfce on 24.04 |
| Debian | GNOME, KDE, Xfce, i3, sway, dwm |
| Fedora | GNOME, KDE, i3, sway, dwm |
| Arch | GNOME, KDE, Xfce, i3, sway, dwm, Hyprland |
| Omarchy | Hyprland |
| Manjaro | KDE, Xfce, i3, sway |
| openSUSE Tumbleweed | KDE, Xfce, i3, sway |

Others with glibc 2.35 or newer should run it too, like those built on Ubuntu 22.04 or Arch
(Mint, Pop!_OS, Zorin, EndeavourOS). It is x86-64 only for now, and musl systems (Alpine)
can't run it.

It needs no graphics card: any computer that shows a desktop can draw it, on the processor
if need be.

## What differs between desktops

| | X11 (i3, dwm, Xfce) | sway, Hyprland, Omarchy | KDE | GNOME |
|---|---|---|---|---|
| The hotkey | Yes | Yes | Yes | Yes, but Alt+Space is GNOME's own: pick another |
| Pasting into other apps | With `xdotool` | Yes | Yes | It asks you once |
| Clipboard history | Yes | Yes | Yes | Yes |
| Switching to windows, workspaces | Yes; dwm goes to windows on the same tag | Yes | Yes | With an extension that Lamhix adds |
| Moving windows | Yes; on dwm those that float | Yes, they float then | Yes | With the same extension |
| Snippets as you type (`;sig`) | With `xdotool` | No | No | No |
| Text from the screen | With Tesseract | With Tesseract, `slurp` and `grim` | With Tesseract | With Tesseract |
| Asking the AI about the screen | Yes | With `slurp` and `grim` | Yes | Yes |

Whatever Lamhix pastes is on the clipboard too, so Ctrl+V always works. In terminals Lamhix
presses what they paste with, Ctrl+Shift+V; xterm has no key for the clipboard.

**The hotkey.** Wayland has none for apps, so Lamhix asks the desktop for it, and gives it
back when it quits. If the desktop or another app uses the key already, Lamhix leaves it to
them and tells you: pick another in its settings (run `lamhix`, then Ctrl+,). Omarchy uses
Alt+Space only if you installed its dictation.

**Pasting on GNOME.** The first time, GNOME asks whether Lamhix may control the computer: turn
on Allow Remote Interaction, then Share. Lamhix only ever presses Ctrl+V with it. If you say
no, or your GNOME can't remember the answer, Lamhix copies and you press Ctrl+V.

**Windows on GNOME.** On Wayland, GNOME shows windows only to its own extensions. Type `w` and
a space in Lamhix and press Enter on **Allow Lamhix to see your windows**: it adds an extension
to `~/.local/share/gnome-shell/extensions`, which GNOME takes in when you sign in the next
time. Through it your own programs can see and move your windows, as they always can on X11;
other users and other computers can't. `./install.sh --uninstall` removes it too.

**Windows on tiling window managers.** `left half` and the others take the window out of the
layout. In a workspace, windows that were in the layout go back into it, in the order the
window manager gives them, and those that floated go to their place. **Put Window Back** puts a
window that Lamhix took out into the layout again. [All about placing windows](windows.md).

**Larger or smaller.** On X11, Lamhix goes by `Xft.dpi` in `~/.Xresources`, like other programs:
96 is the usual size, 144 half as large again. Without it Lamhix is a little larger on screens
with small pixels.

**Windows on dwm.** Moving works for windows that float (Mod+Shift+Space). Going to a window on
another tag needs dwm's patch `focusonnetactive`; without it dwm marks the tag in its bar.

**Snippets as you type.** Wayland tells no app what is typed in the others, so there `;sig`
works in Lamhix's own search box: type it, and Enter pastes the snippet.

**Copying on Wayland.** An app can copy there only while its window is open. For what Lamhix
copies after it has closed (text from the screen, a text in another layout, what a script
prints, a copy from your other computer) it needs `wl-clipboard`.

**Text from the screen.** [Tesseract](https://github.com/tesseract-ocr/tesseract) reads it on
your computer. It is `tesseract-ocr` on Ubuntu, Debian and openSUSE, `tesseract` on Fedora, and
`tesseract` with `tesseract-data-eng` on Arch. Each language is a package of its own, like
`tesseract-ocr-ara` for Arabic; Lamhix uses those of your languages that are there.

## Other Wayland desktops

On those that aren't in the table, bind `lamhix toggle` to a key in the desktop's own settings.
If the desktop doesn't find it, give the whole path: `~/.local/bin/lamhix toggle`.

## Starting it when you sign in

GNOME, KDE, Xfce and Omarchy do it by themselves. Elsewhere it takes a line, which
`./install.sh` shows with the whole path:

| | Where | What |
|---|---|---|
| dwm | `~/.xinitrc`, above the line that starts dwm | `~/.local/bin/lamhix --hidden &` |
| i3 | `~/.config/i3/config` | `exec --no-startup-id ~/.local/bin/lamhix --hidden` |
| sway | `~/.config/sway/config` | `exec ~/.local/bin/lamhix --hidden` |
| Hyprland | `~/.config/hypr/hyprland.lua` | `hl.on("hyprland.start", function() hl.exec_cmd("~/.local/bin/lamhix --hidden") end)` |
| Hyprland, older | `~/.config/hypr/hyprland.conf` | `exec-once = ~/.local/bin/lamhix --hidden` |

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
