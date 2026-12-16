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

Apps you open often rise to the top (frecency, stored in your data folder under `lamhix/frecency.json`).

On Windows a tray icon (in the ^ overflow at first) toggles the launcher and has a
**Start with Windows** option, off by default.

## Layout

- `crates/lamhix-core`: no UI. App discovery (`shell:AppsFolder` on Windows, `.app` on macOS,
  XDG `.desktop` on Linux), icons with a disk cache, fuzzy ranking (nucleo) and frecency.
  `cargo run -p lamhix-core --example list_apps -- --all` shows what it finds.
- `crates/lamhix`: the GPUI app. Window, text input, global hotkey, `lamhix toggle` socket,
  tray icon and the native bits GPUI doesn't expose yet (`native.rs`).

## Notes

- On Windows, a deep checkout path can exceed MAX_PATH during the build. Fix it by setting `CARGO_TARGET_DIR` to a short path.
- Wayland has no global hotkey API for normal apps: bind `lamhix toggle` in your compositor.
- The window is kept alive and only hidden on Windows. macOS and Linux still recreate it on each
  show and have no tray icon. Linux icons come from the icon theme; macOS icons are not loaded yet.

## License

GPL-3.0-or-later
