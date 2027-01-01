# Windows and workspaces

Click the window you want to move, open Lamhix, type where it should go and press Enter:
`left half` in one window and `right half` in another, and they are side by side. The mouse, the
gap and places of your own are in **Settings › Window Layout**.

## The places

| | |
|---|---|
| Halves | Left, right, top, bottom |
| Corners | A quarter of the screen each |
| Thirds | Left, center or right, or two of them together |
| The whole screen | Maximize, almost maximize, full screen |
| The middle | Center it as large as it is, or in a reasonable size |
| Displays and desktops | The next or previous display, and on Linux the next or previous desktop |
| Out of the way | Minimize the window |
| Put Window Back | To where it was before Lamhix placed it |

Any other place is yours to make. **Place Window on Grid** shows the screen as squares: drag over some, or go with the arrow keys
and hold Shift to take more, and Enter puts the window there. **Save This Window's Place** keeps
where a window is under a name of yours, which then works like the others. A window that can't be
as small as its place goes to the edge there, and all of it stays on the screen. Several windows at
once are a [workspace](#workspaces).

## Hotkeys

None is taken until you say so. Each place can have a hotkey and a short name, in **Settings ›
Hotkeys** under Window places: press Enter on one to record it, or choose **Set ready hotkeys**
for a set of them. Those you have already stay as they are.

| On macOS and Windows | |
|---|---|
| Ctrl+Alt (Ctrl+Option) and ← → ↑ ↓ | The halves |
| …and Enter, Backspace | Maximize, put back |
| Ctrl+Alt+W (Ctrl+Option+W), then Q E Z C | The corners, as they are on the keyboard |
| …then A S D | The left, center and right third |
| …then W, X, R, F, M, N | Almost maximize, center, reasonable size, full screen, minimize, next display |

On Linux the arrows, Enter and Backspace come after Ctrl+Alt+W too, for desktops use them
otherwise.

A hotkey of a half pressed again gives two thirds, then a third, then a half again. **Press
again for the next size** in Settings › Window Layout turns that off.

## With the mouse

Choose the keys in **Settings › Window Layout**, one or more: Ctrl, Alt, Shift and Super
(on macOS Option and Cmd, on Windows Win). Hold them with the pointer over a window, which
needn't be the one in front, and move the mouse to where the window should be. A shadow shows its
place with the name of it, and the window goes there when you let go of the keys.

| The mouse is | The window goes |
|---|---|
| At the left or right of the screen | To that half |
| Between a side and the middle | To two thirds on that side |
| In a corner | To that quarter |
| At the top | Over the whole screen |
| In the middle | To the center, in a size that is good to read in |
| At the bottom | Back to where it was |

Only where the mouse is counts, not where it came from, and each display has the same places.
Esc, any other key or a click leaves the window where it is, so with Ctrl chosen, Ctrl+C still
only copies.

## A gap

**Gap around windows** leaves room between the windows you place and at the edges of the screen:
small, medium or large.

## Switch to a window

Type `w` and a space for a list of the open windows, then a part of
the title or the app's name, and Enter brings it to the front.

## Workspaces

A workspace is a set of windows that you open together, each in its place:

1. Open the apps you work with and put their windows where you like them.
2. Type `ws work` (or `جلسة شغل`) and press Enter. That saves them under the name “work”.
3. Any time later, after a restart too, type `work` and press Enter: Lamhix starts what isn't
   open and puts every window back in its place.

Make another one for games or studying, with any name. `ws` and a space lists them all, and
each can have a hotkey.

It remembers each window's app, display, place and size, the folder a File Explorer window
shows (its first tab), and the project open in VS Code, Cursor, VSCodium, Windsurf or Zed.
A browser opens, with the tabs it brings back itself. Minimised windows are left out, and
windows that aren't in the workspace stay as they are. Ctrl+K (Cmd+K) on a workspace saves
it again with the windows open now, renames or deletes it. On macOS, Lamhix needs the
Accessibility permission for this.

They are in `settings.toml` under `[workspaces]`, in percent of the display, so they fit
another resolution and come along to another computer.

## What differs between systems

| | By name and hotkey | With the mouse | Another desktop | Minimize |
|---|---|---|---|---|
| Linux, X11 | ✓ | ✓ | ✓ | ✓ |
| Linux, Wayland: KDE, GNOME | ✓ | | ✓ | ✓ |
| Linux, Wayland: sway, Hyprland | ✓ | | ✓ | |
| macOS | ✓ | ✓ | | ✓ |
| Windows | ✓ | ✓ | | ✓ |

- **Wayland** tells no app which keys are held in the others, so there is nothing to follow the
  mouse with. Most of its desktops move a window with Super and the mouse themselves.
- **GNOME on Wayland** shows windows only to its extensions: Lamhix
  [offers to add one](linux.md#what-differs-between-desktops). After an update of Lamhix, what
  is new in it works once you have signed in again.
- **Tiling window managers** (i3, sway, Hyprland) give windows a place themselves. Lamhix takes
  the window out of the layout, and **Put Window Back** puts it into it again.
- **dwm** moves only windows that float: press Mod+Shift+Space on it first. Its tags and
  layouts stay its own.
- **macOS** needs the Accessibility permission, for this as for pasting. A window that is full
  screen has to leave that first.
- **macOS and Windows** let no app move a window of another one to another desktop.
- Some windows keep to sizes of their own, or can't be made smaller than they need.
