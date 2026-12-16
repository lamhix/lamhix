# Lamhix

A fast, native launcher for Windows, macOS and Linux, built in Rust with [GPUI](https://github.com/zed-industries/gpui).

![Lamhix on Windows](docs/screenshot-windows.png)

**Status:** early prototype. App search and launching.

| Measured on Windows 11 (release build) | |
|---|---|
| Hotkey to first frame (window already running) | **8-10 ms** |
| Memory | about 80 MB |
| Apps found (Start menu, Store, Steam, system tools) | 205 in 350 ms, then cached |
| Icons | 2.3 s the first time, about 30 ms from cache |

## Try it

```sh
cargo run --release -p lamhix               # start and show the launcher
cargo run --release -p lamhix -- --hidden   # start in the background (what autostart uses)
lamhix toggle                               # show/hide the running copy (also: show, hide)
lamhix search "5 km to mi"                  # show it with text already typed
lamhix autostart on                         # start at login (off, or no argument to check)
```

Starting Lamhix again shows the copy that is already running. On Wayland, bind `lamhix toggle`
to a key in your compositor.

| Key | Action |
|---|---|
| Alt+Space (Option+Space on macOS) | Show / hide |
| ↑ ↓, Ctrl+N / Ctrl+P, Tab | Move selection |
| Enter, click | Open the selected app |
| Alt+1 … Alt+9 | Open one of the first nine results |
| Ctrl+R (Cmd+R) | Rescan installed apps |
| Esc | Close |
| Ctrl+Q (Cmd+Q) | Quit Lamhix |

Type more than app names:

| Type | Get |
|---|---|
| `(2^10 + 24) * 3`, `sqrt(2)`, `2*pi` | The answer on top; Enter copies it |
| `5 km to mi`, `72 f in c`, `1.5 gb to mb`, `90 min to h` | Unit conversion |
| `ؤاقخةث`, `срщьу` | Chrome: what you typed with the wrong keyboard layout on (Arabic, Russian, Greek) |
| `إعدادات`, `حاسبة` | Settings, Calculator: Arabic words for apps |
| `٣ × ٤`, `٥ km الى m` | Arabic digits and words work in maths too |

Apps you open often rise to the top (frecency, stored in your data folder under `lamhix/frecency.json`).

On Windows a tray icon (in the ^ overflow at first) toggles the launcher and has a
**Start with Windows** option, off by default.

## Layout

- `crates/lamhix-core`: no UI. App discovery (`shell:AppsFolder` on Windows, `.app` on macOS,
  XDG `.desktop` on Linux), icons with a disk cache, fuzzy ranking (nucleo) and frecency,
  keyboard-layout and Arabic query variants (`layouts.rs`), calculator (`calc.rs`).
  `cargo run -p lamhix-core --example list_apps -- --all` shows what it finds.
- `crates/lamhix`: the GPUI app. Window, text input, global hotkey, `lamhix toggle` socket,
  tray icon and the native bits GPUI doesn't expose yet (`native.rs`).

## Notes

- On Windows, a deep checkout path can exceed MAX_PATH during the build. Fix it by setting `CARGO_TARGET_DIR` to a short path.
- Wayland has no global hotkey API for normal apps: bind `lamhix toggle` in your compositor.
- The window is kept alive and hidden on Windows and macOS. Linux still recreates it on each
  show. Only Windows has a tray icon so far. Icons: shell on Windows, the bundle's `.icns` on
  macOS, the icon theme on Linux.

## License

GPL-3.0-or-later
