# Working on Lamhix

## Build and run

You need Rust (stable) and, per system:

- **Windows:** the MSVC build tools and the Windows SDK. A deep checkout path can exceed
  MAX_PATH during the build: set `CARGO_TARGET_DIR` to a short path.
- **macOS:** Xcode, selected (`sudo xcode-select -s /Applications/Xcode.app`) and with its
  licence accepted. With only its command line tools, add
  `--features gpui_platform/runtime_shaders` to the build.
- **Linux:** the X11/Wayland and Vulkan development packages (see `.github/workflows/ci.yml`
  for the list CI installs).

```sh
cargo run --release -p lamhix               # start and show the launcher
cargo run --release -p lamhix -- --hidden   # start in the background (what autostart uses)
lamhix toggle                               # show/hide the running copy (also: show, hide)
lamhix search "5 km to mi"                  # show it with text already typed
lamhix autostart on                         # start at login (off, or no argument to check)
lamhix update                               # install the latest release now
lamhix --version                            # which one this is
lamhix bench out.json                       # time opens and searches, measure memory
```

Starting Lamhix again shows the copy that is already running.

## Layout

- `crates/lamhix-core`: no UI. App discovery (`shell:AppsFolder` on Windows, `.app` on macOS,
  XDG `.desktop` on Linux), icons with a disk cache, fuzzy ranking (nucleo) and frecency,
  wrong-keyboard-layout and other-language query variants (`layouts.rs`, reading the
  language files in `languages/` through `lang.rs`; see [languages.md](languages.md)), and
  every other source of results: calculator, commands, web, tools, emoji, clipboard,
  windows, settings, extensions. `results.rs` puts them together into `Item`s.
  `cargo run -p lamhix-core --example list_apps -- --all` shows what it finds.
- `crates/lamhix-link`: copying between computers. Pairing by code (`pair.rs`), the encrypted
  connection (`channel.rs`), finding each other on the network (`find.rs`, UDP and TCP port
  25816), delivering what is copied (`lib.rs`) and fetching images and files piece by piece
  (`transfer.rs`, `files.rs`). It knows nothing of the app; `devices.rs` in
  `crates/lamhix` decides what is sent and keeps what arrives, and `sync.rs` (with the one in
  `lamhix-core`) keeps the settings of paired computers the same. Nothing listens on the
  network until a computer is paired or a code is shown.
- `crates/lamhix-js`: runs extensions written in JavaScript with the QuickJS engine
  (`engine.rs`), in a process of their own that `lamhix --extension <folder>` starts. What
  they can reach is all here: `fetch.rs` (only the sites in their manifest), `store.rs` and
  `glue.js`, which makes `fetch`, `console` and `lamhix.storage` out of them.
- `crates/lamhix-core/src/store.json`: what the store has when Lamhix is built. It is made
  in [lamhix/extensions](https://github.com/lamhix/extensions), where the extensions are:
  copy it from there before a release.
- `crates/lamhix`: the GPUI app. Window, text input, global hotkey, the `lamhix toggle`
  socket, tray icon, settings and welcome screens, the updater, and the native bits GPUI
  doesn't expose yet (`native.rs`). `launcher.rs` is the window and its search, and the
  files in `launcher/` are its parts: a row, the action panel, the clipboard history, and
  what Enter does (`perform.rs`).
- Asking an AI: `ai.rs` and `ai/` in `lamhix-core` know what each one is sent and how its
  answer reads, with nothing of the network, so all of it has tests. `ai/` in `crates/lamhix`
  sends it, signs in and keeps the keys (`secrets.rs`), `chat.rs` is a conversation and
  `selection.rs` the text selected in another app. See [ai.md](ai.md).

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p lamhix-core
cargo test -p lamhix-link
cargo test -p lamhix-js
cargo test -p lamhix
cargo test -p licenses
cargo test -p sign-release
cargo run -p licenses          # whether every library has a license that fits
scripts/check-macos.sh         # the code for macOS, from Linux and without a Mac
```

CI runs them on Linux and Windows for every pull request, with the code for macOS checked on
Linux, and on a Mac for what is on `main`. Code for one system only must be behind
`#[cfg(...)]`. The same checks with screenshots and key presses on top, in one command:
[testing.md](testing.md).

## Speed and memory

Measured with `lamhix bench` on Windows 11 (release build):

| | |
|---|---|
| Hotkey to first frame, opened again right away | 8-10 ms |
| Hotkey to first frame in daily use (after waiting hidden) | 10-20 ms, now and then a little over 20 |
| First open after starting | about 400 ms |
| Building the results for a search | 0.1-0.2 ms |
| Memory while open (working set, committed) | about 86 MB, 82 MB (an empty GPUI window alone: 58 MB); Task Manager shows about 10 MB |
| Memory while waiting in the background | under 2 MB: 30 s after hiding, Lamhix hands its pages back to Windows, and the next open takes 10-20 ms |
| Apps found (Start menu, Store, Steam, system tools) | about 200 in 350 ms, then cached |

CI runs the same bench on every system for what is on `main` and shows it in the run's summary
(macOS: 2.4 ms to open again).

## Trying a build on a Mac

`packaging/macos/build.sh --install` builds for the Mac it runs on and replaces Lamhix in
Applications, to try the newest code there without a release. Run
`packaging/macos/signing.sh` once before it: it makes a certificate for that Mac, so macOS
sees every build as the same app. Without it, each build asks again for the Desktop,
Documents and Downloads folders (the file search looks in them) and for Accessibility. The
Mac that has the certificate of the releases needs no other.

## Links to the store

`lamhix://store/weather` opens Lamhix on that extension, and Enter there installs it: the
website never installs anything by itself (`links.rs`). The installer, `Info.plist` and
`install.sh` tell the system whose links these are. On Windows a copy built from source does
it at its first start.

## Releases

[releasing.md](releasing.md) says how a new version is made and signed, and how the store
gets its list. `LAMHIX_UPDATE_API` points the check for updates at a stand-in server for
tests.

## Platform notes

- The window is kept alive and hidden on macOS and Windows. Linux still recreates it on
  each show.
- Only Windows has a tray icon so far. Icons: shell on Windows, the bundle's `.icns` on
  macOS, the icon theme on Linux.
- Wayland has no global hotkey API for normal apps: bind `lamhix toggle` in your compositor.
  The window is a layer surface there, which tiling desktops leave where it is; GNOME has
  none, so it is an ordinary window on it. [Lamhix on Linux](linux.md) says what else differs.
- The macOS release isn't notarized: Apple doesn't know the certificate it is signed with, so
  macOS asks before it is opened the first time.
