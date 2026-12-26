# Security

## Reporting a problem

Please don't open a public issue for it. Report it privately on GitHub:
[Report a vulnerability](https://github.com/lamhix/lamhix/security/advisories/new). Only you
and the people who maintain Lamhix can see it there.

Say what somebody could do with it, how to make it happen, and your version of Lamhix and
your system. You should hear back within a week. Once a fixed version is out the problem is
made public, with your name if you like.

Only the newest version gets fixes, and Lamhix updates itself to it.

## What to look at

These are the places where a mistake would matter most:

- **Updates.** Lamhix installs a release only with a signature made by a key that is not on
  GitHub (`crates/lamhix-core/src/update.rs`, `tools/sign-release`).
- **Copying between computers.** Pairing by code, and what is sent after it, is encrypted
  (`crates/lamhix-link`). Nothing listens on the network until a computer is paired or a code
  is shown.
- **Extensions from the store.** They run in a process of their own, can't read files or
  start programs, and reach only the sites they name (`crates/lamhix-js`). A list of the
  store is taken only with a signature.
- **Links.** A `lamhix://` link on a website may open Lamhix, and never installs or runs
  anything by itself (`crates/lamhix/src/links.rs`).
- **The same settings on your computers.** Nothing is, until it is chosen on both. With scripts
  or extensions chosen, a paired computer can put them on this one, and they are programs
  (`crates/lamhix-core/src/sync.rs`). It can't write anywhere but in the `scripts` and
  `extensions` folders, or change any other setting than those the README names.
- **The clipboard history.** It is in files that only you can read, and leaves the computer
  only for one you paired. Copies that a password manager marks as private are left out.

Script commands and extensions in your own folder are programs that you put there. They can
do what you can, and that is not a hole.
