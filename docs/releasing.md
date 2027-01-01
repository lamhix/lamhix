# Making a release

For whoever publishes Lamhix. To help with the code you need nothing from here:
[development.md](development.md) has all of that.

One command makes a release, on any system:

```sh
cargo run -p release -- 0.3.0 --check    # what is ready and what isn't; changes nothing
cargo run -p release -- 0.3.0
```

You need the GitHub CLI (`gh auth login`), your name and email in git, the key that signs
releases, and what's new as files in [changes](../changes/README.md): they become the notes.
It asks for the password of the key, and later whether to publish. The rest it does by itself:

1. A pull request with the new version and its notes, which move from `changes` to
   [CHANGELOG.md](../CHANGELOG.md). When the checks pass, it is merged and tagged.
2. `.github/workflows/release.yml` builds the Windows installer and zip, the macOS disk image
   and the Linux archive, each with the licenses of everything built in, and drafts the
   release with `SHA256SUMS`. What GitHub cancels because no Mac is free is started again.
3. The signature: `cargo run -p sign-release -- 0.3.0` checks the files against `SHA256SUMS`,
   asks for the password and adds `SHA256SUMS.minisig`.
4. **Publish?** Try the files of the draft first. Publishing makes it an update for everybody.
5. The package managers. A pull request puts the version and the sums into `packaging`, where
   `.github/workflows/packages.yml` installs the release with winget and Homebrew. Then the
   cask goes to `lamhix/homebrew-tap`, and the files of winget to microsoft/winget-pkgs as a
   pull request from your fork. Somebody there looks at it, and may ask something. Last,
   `packaging/arch` goes to the AUR as `lamhix-bin`: your account there needs the SSH key of
   the computer you do this on.

If it stops, or you stop it, run the same line again: it sees on GitHub what is done and goes
on from there. If a check fails because of Lamhix, close the pull request, fix it on `main`
and run it again. If the build fails after the tag is made, fix it and take the next number.

If `packaging/arch/PKGBUILD` changes otherwise, change its `.SRCINFO` too:
`scripts/test/linux/run-package.sh` compares them, and builds, installs and removes the
package in a container.

**crates.io** is not in the command. It has only a page that says where Lamhix is,
`packaging/crates-io`, with no version in it, so a release doesn't change it.

## The key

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

## The certificate for macOS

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

## By hand

Without Actions (no minutes left, for one), each file is built on its own system:
`packaging/macos/build.sh` makes the disk image on a Mac, and the steps for Windows and
Linux are in `release.yml`. Put them in one folder with their `SHA256SUMS`, sign it
(`cargo run -p sign-release -- FOLDER`), then `gh release create vX.Y.Z --draft` with the
files. The tag must be new, and all three
systems should be there: an installed copy only updates to a file made for its system.

The window of the disk image is in `packaging/macos/disk-image`: the picture in two sizes,
and `DS_Store` with the places of the icons, which `layout.py` writes. To look at it without
building, run `packaging/macos/disk-image.sh` and open `target/lamhix.dmg`.

## What's new

After an update, Lamhix shows what's new in it. Each change has a file of its own in
[changes](../changes/README.md), with its gist in bold, so two of them never touch the same
lines:

```markdown
- **Faster file search.** Results show while the index is still being built.
- **Snippets by name.** Type ;sig and it turns into your signature.
```

## The list of the store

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
