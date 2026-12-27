# Helping with Lamhix

Thank you! There are many ways to help, and most of them need no Rust.

| You want to | Go to |
|---|---|
| Say that something is broken | [A new issue](https://github.com/lamhix/lamhix/issues/new/choose). One problem in each |
| Report a security problem | [SECURITY.md](SECURITY.md), not a public issue |
| Make an extension for the store | [lamhix/extensions](https://github.com/lamhix/extensions#add-yours) |
| Add words in your language, or a keyboard | [docs/languages.md](docs/languages.md): one file, no Rust |
| Fix something or add a feature | Read on |

## Before you write code

For a small fix, go ahead. For a new feature or a big change, open an issue first and say
what you have in mind. Lamhix should stay small and fast, so not every idea is taken, and it
would be a pity to find that out after the work.

Most of what Lamhix could also do is better as an
[extension](docs/extensions.md) or a [script command](docs/script-commands.md), which anyone
can add without a change to Lamhix.

## Sending a change

1. Fork the repository and make a branch.
2. [docs/development.md](docs/development.md) says what you need on each system, and where
   everything is.
3. Make your change, with a test where one is possible. Everything that has to do with
   finding and ranking is in `crates/lamhix-core`, which builds and tests in seconds.
4. Run the checks:

   ```sh
   cargo fmt --all --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```

5. If people will notice it, add a line under **Next** in [CHANGELOG.md](CHANGELOG.md).
6. Open a pull request. Say what changes for the person using Lamhix, on which systems you
   tried it, and add a picture if it can be seen.

GitHub runs the same checks on Linux, macOS and Windows. You don't need all three: say which
ones you have, and somebody tries the others. [docs/testing.md](docs/testing.md) has a
command that tries the whole app and writes a report.

What makes a change easy to take in:

- It does one thing. Two things are two pull requests.
- It works on all three systems, or says in the app where it doesn't.
- It stays fast: a search takes under a millisecond, and opening a few.
- What people read is in plain, short English.
- A new library is worth its weight, and its license fits: `cargo run -p licenses` checks
  that.

## Your code stays yours

Lamhix is under [GPL-3.0-or-later](LICENSE). You keep the copyright of what you write, and by
sending it you agree that it is under the same license. There is nothing to sign.

Be kind to each other. Everyone here does this in their own time.
