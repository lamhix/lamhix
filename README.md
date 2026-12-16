# Lamhix

A fast, native launcher for Windows, macOS and Linux, built in Rust with [GPUI](https://github.com/zed-industries/gpui).

![Lamhix on Windows](docs/screenshot-windows.png)

**Status:** Phase 0 prototype. App search and launching only.

## Try it

```sh
cargo run --release -p lamhix          # opens the launcher; Alt+Space toggles it
cargo run --release -p lamhix -- --hidden   # start in the background
```

| Key | Action |
|---|---|
| Alt+Space (Option+Space on macOS) | Show / hide |
| ↑ ↓, Ctrl+N / Ctrl+P, Tab | Move selection |
| Enter | Open the selected app |
| Esc | Close |
| Ctrl+Q (Cmd+Q) | Quit Lamhix |

Apps you open often rise to the top (frecency, stored in your data folder under `lamhix/frecency.json`).

## Layout

- `crates/lamhix-core`: no UI. Contains app discovery (Start Menu `.lnk`, macOS `.app`, XDG `.desktop`), fuzzy ranking with nucleo, and frecency.
- `crates/lamhix`: the GPUI app. Contains the window, text input, global hotkey and catalog.

## Notes

- On Windows, a deep checkout path can exceed MAX_PATH during the build. Fix it by setting `CARGO_TARGET_DIR` to a short path.
- Wayland has no global hotkey API for normal apps. A `lamhix toggle` command you can bind in your compositor is planned.
- Store (UWP) apps are not listed yet.

## License

GPL-3.0-or-later
