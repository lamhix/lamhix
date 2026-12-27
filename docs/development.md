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
```

CI runs them on Linux, macOS and Windows, so code for one system only must be behind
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

CI runs the same bench on every system on each push and shows it in the run's summary
(macOS: 2.4 ms to open again).

## Releases

One command makes a release, on any system:

```sh
cargo run -p release -- 0.3.0 --check    # what is ready and what isn't; changes nothing
cargo run -p release -- 0.3.0
```

You need the GitHub CLI (`gh auth login`), your name and email in git, the key that signs
releases, and lines under **Next** in [CHANGELOG.md](../CHANGELOG.md): they become the notes.
It asks for the password of the key, and later whether to publish. The rest it does by itself:

1. A pull request with the new version and its notes. When the checks pass, it is merged and
   tagged.
2. `.github/workflows/release.yml` builds the Windows installer and zip, the macOS disk image
   and the Linux archive, each with the licenses of everything built in, and drafts the
   release with `SHA256SUMS`. What GitHub cancels because no Mac is free is started again.
3. The signature: `cargo run -p sign-release -- 0.3.0` checks the files against `SHA256SUMS`,
   asks for the password and adds `SHA256SUMS.minisig`.
4. **Publish?** Try the files of the draft first. Publishing makes it an update for everybody.
5. The package managers. A pull request puts the version and the sums into `packaging`, where
   `.github/workflows/packages.yml` installs the release with winget and Homebrew. Then the
   cask goes to `lamhix/homebrew-tap`, and the files of winget to microsoft/winget-pkgs as a
   pull request from your fork. Somebody there looks at it, and may ask something.

If it stops, or you stop it, run the same line again: it sees on GitHub what is done and goes
on from there. If a check fails because of Lamhix, close the pull request, fix it on `main`
and run it again. If the build fails after the tag is made, fix it and take the next number.

Not in the command:

- **Arch**: `scripts/test/linux/run-package.sh` builds, installs and removes the package in a
  container; `packaging/arch` goes to the AUR as `lamhix-bin`.
- **crates.io** has only a page that says where Lamhix is, `packaging/crates-io`. It has no
  version in it, so a release doesn't change it.

Installed copies take only signed releases. The key is on the computer of whoever makes
releases (`~/.lamhix-signing/lamhix.key`, or where `LAMHIX_SIGNING_KEY` says) and never on
GitHub, so getting into the account there is not enough to make an update. Its public part
is `crates/lamhix-core/src/update.pub`, built into Lamhix.

- **Make the key once**, before the first signed release: `cargo run -p sign-release --
  new-key`, then commit `update.pub`. Keep a copy of the key and its password in a safe
  place: without them no installed copy can be updated, and everyone has to download Lamhix
  again.
- **Another key**: make it with `LAMHIX_SIGNING_KEY` set to a new place and `update.pub`
  empty, then put both public keys in `update.pub` and `packaging/linux/get.sh`. Sign the
  release that brings the new one with the old one.
- The files and signatures are [minisign](https://jedisct1.github.io/minisign/)'s, so its
  own program can check a download too.

macOS releases are signed with a certificate of our own besides. macOS remembers what
somebody allowed (folders, Accessibility) by the certificate, so with the same one in every
release it doesn't ask again after an update. It is not Apple's: the first open of a
download still needs **Open Anyway**.

- **Make it once**, on a Mac: `packaging/macos/signing.sh --release` gives it to GitHub, as
  the secrets `MACOS_CERTIFICATE` and `MACOS_CERTIFICATE_PASSWORD`, and keeps a copy in
  `~/.lamhix-signing/macos-release.p12`. Commit `packaging/macos/release.crt`, its public
  part: a release signed with anything else then fails to build.
- **Keep that copy and its password in a safe place.** With another certificate, macOS asks
  everybody once more. It is good until 2046.

Without Actions (no minutes left, for one), each file is built on its own system:
`packaging/macos/build.sh` makes the disk image on a Mac, and the steps for Windows and
Linux are in `release.yml`. Put them in one folder with their `SHA256SUMS`, sign it
(`cargo run -p sign-release -- FOLDER`), then `gh release create vX.Y.Z --draft` with the
files. The tag must be new, and all three
systems should be there: an installed copy only updates to a file made for its system.

The window of the disk image is in `packaging/macos/disk-image`: the picture in two sizes,
and `DS_Store` with the places of the icons, which `layout.py` writes. To look at it without
building, run `packaging/macos/disk-image.sh` and open `target/lamhix.dmg`.

`packaging/macos/build.sh --install` builds for the Mac it runs on and replaces Lamhix in
Applications, to try the newest code there without a release. Run
`packaging/macos/signing.sh` once before it: it makes a certificate for that Mac, so macOS
sees every build as the same app. Without it, each build asks again for the Desktop,
Documents and Downloads folders (the file search looks in them) and for Accessibility. The
Mac that has the certificate of the releases needs no other.

After an update, Lamhix shows the "What's new" part of the notes, so write them like this,
one line per change with its gist in bold:

```markdown
## What's new

- **Faster file search.** Results show while the index is still being built.
- **Snippets by name.** Type ;sig and it turns into your signature.
```

A release without a `## What's new` heading (only fixes) shows nothing.

While the repository is private, Lamhix needs a token to see its releases: `GITHUB_TOKEN`
or `GH_TOKEN`, or the GitHub CLI's login, which it finds on its own. `LAMHIX_UPDATE_API`
points it at a stand-in server for tests.

### Links to the store

`lamhix://store/weather` opens Lamhix on that extension, and Enter there installs it: the
website never installs anything by itself (`links.rs`). The installer, `Info.plist` and
`install.sh` tell the system whose links these are. On Windows a copy built from source does
it at its first start.

### The list of the store

Lamhix shows the newest of three lists: the one it was built with, the last one it fetched,
and the one on GitHub, which it asks for every six hours. A list from GitHub is taken only
with a signature, and only if its number is higher.

An extension taken in at [lamhix/extensions](https://github.com/lamhix/extensions) goes out
by itself: `check.yml` there makes the list (`npm run release`), signs it and pushes it with
its signature, `store.json.minisig`. The key for that is a secret of that repository and
signs lists only, never Lamhix itself; its public part is `crates/lamhix-core/src/store.pub`.

- **Make that key once**: `cargo run -p sign-release -- new-store-key` gives it to GitHub and
  keeps no copy. Commit `store.pub`.
- **If it is lost or got out**: empty `store.pub`, make another, and release Lamhix.
- **Without Actions**: `npm run release` in a checkout beside this one signs the list with the
  key of the releases, which is taken too.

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
