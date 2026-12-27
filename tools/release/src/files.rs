//! What a release changes in files: the version, what's new, and the package managers.

use anyhow::{Context as _, ensure};
use lamhix_core::update::{Os, REPO, asset_name, checksum_for};

/// A path in a repository and what is in it.
pub type File = (String, String);

/// The version in the root `Cargo.toml`.
pub fn version(cargo_toml: &str) -> anyhow::Result<&str> {
    cargo_toml
        .lines()
        .find_map(|line| line.strip_prefix("version = \"")?.strip_suffix('"'))
        .context("no version in Cargo.toml")
}

/// The root `Cargo.toml` with another version.
pub fn set_version(cargo_toml: &str, new: &str) -> anyhow::Result<String> {
    set_line(cargo_toml, "version = ", &format!("\"{new}\""))
}

/// `Cargo.lock` with another version for what is in the workspace: that has no source.
pub fn set_lock(lock: &str, old: &str, new: &str) -> anyhow::Result<String> {
    let old = format!("\nversion = \"{old}\"\n");
    let mut found = false;
    let blocks: Vec<String> = lock
        .split("[[package]]")
        .map(|block| {
            if block.contains("\nsource = ") || !block.contains(&old) {
                return block.into();
            }
            found = true;
            block.replacen(&old, &format!("\nversion = \"{new}\"\n"), 1)
        })
        .collect();
    ensure!(found, "Cargo.lock has nothing of the workspace");
    Ok(blocks.join("[[package]]"))
}

/// What `CHANGELOG.md` says under `heading`.
pub fn section<'a>(changelog: &'a str, heading: &str) -> Option<&'a str> {
    let heading = format!("\n## {heading}\n");
    let start = changelog.find(&heading)? + heading.len();
    let rest = &changelog[start..];
    let text = rest[..rest.find("\n## ").unwrap_or(rest.len())].trim();
    (!text.is_empty()).then_some(text)
}

/// `CHANGELOG.md` with what is under Next under `version` instead.
pub fn take_next(changelog: &str, version: &str) -> anyhow::Result<String> {
    if section(changelog, version).is_some() {
        return Ok(changelog.into());
    }
    ensure!(
        section(changelog, "Next").is_some(),
        "CHANGELOG.md has nothing under Next. Write what's new there first, a line for each"
    );
    Ok(changelog.replacen("\n## Next\n", &format!("\n## Next\n\n## {version}\n"), 1))
}

/// The files the package managers read, in this repository.
pub const PACKAGES: [&str; 6] = [
    "packaging/arch/PKGBUILD",
    "packaging/arch/.SRCINFO",
    CASK,
    "packaging/winget/Lamhix.Lamhix.installer.yaml",
    "packaging/winget/Lamhix.Lamhix.locale.en-US.yaml",
    "packaging/winget/Lamhix.Lamhix.yaml",
];

pub const CASK: &str = "packaging/homebrew/Casks/lamhix.rb";

/// One of `PACKAGES` with the version and the sum of a release.
pub fn set_package(path: &str, text: &str, version: &str, sums: &str) -> anyhow::Result<String> {
    let sum = |os| {
        let name = asset_name(os, version);
        checksum_for(sums, &name).with_context(|| format!("no sum for {name}"))
    };
    let set = |text: &str, start, value: String| {
        set_line(text, start, &value).with_context(|| path.to_owned())
    };
    if path.ends_with("PKGBUILD") {
        let text = set(text, "pkgver=", version.into())?;
        let text = set(&text, "pkgrel=", "1".into())?;
        return set(&text, "sha256sums=", format!("(\"{}\")", sum(Os::Linux)?));
    }
    // What `makepkg --printsrcinfo` says of the one above, which only Arch can ask.
    if path.ends_with(".SRCINFO") {
        let archive = asset_name(Os::Linux, version);
        let source = format!("https://github.com/{REPO}/releases/download/v{version}/{archive}");
        let text = set(text, "\tpkgver = ", version.into())?;
        let text = set(&text, "\tpkgrel = ", "1".into())?;
        let text = set(&text, "\tsource = ", source)?;
        return set(&text, "\tsha256sums = ", sum(Os::Linux)?);
    }
    if path.ends_with(".rb") {
        let text = set(text, "  version ", format!("\"{version}\""))?;
        return set(&text, "  sha256 ", format!("\"{}\"", sum(Os::MacOs)?));
    }
    let old = text
        .lines()
        .find_map(|line| line.strip_prefix("PackageVersion: "))
        .with_context(|| format!("{path}: no version"))?;
    let mut text = set(text, "PackageVersion: ", version.into())?
        .split_inclusive('\n')
        .map(|line| match line.contains("Url: ") {
            true => line.replace(old, version),
            false => line.into(),
        })
        .collect::<String>();
    if path.ends_with("installer.yaml") {
        let sum = format!("'{}'", sum(Os::Windows)?);
        text = set(&text, "  InstallerSha256: ", sum)?;
    }
    Ok(text)
}

/// Without the comments that are for this repository only.
pub fn without_notes(text: &str) -> String {
    text.split_inclusive('\n')
        .filter(|line| !line.starts_with('#') || line.starts_with("# yaml-language-server:"))
        .collect()
}

/// Put `value` behind `start` in the one line that begins with it.
fn set_line(text: &str, start: &str, value: &str) -> anyhow::Result<String> {
    let found = text.lines().filter(|line| line.starts_with(start)).count();
    ensure!(found == 1, "{found} lines begin with \"{start}\", not one");
    Ok(text
        .split_inclusive('\n')
        .map(|line| match line.starts_with(start) {
            true => format!("{start}{value}\n"),
            false => line.into(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(path: &str) -> String {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
        let text = std::fs::read_to_string(format!("{root}{path}")).unwrap();
        text.replace("\r\n", "\n")
    }

    #[test]
    fn the_version_changes_in_the_workspace_only() {
        let (toml, lock) = (here("Cargo.toml"), here("Cargo.lock"));
        let old = version(&toml).unwrap();
        let new = set_version(&toml, "99.1.2").unwrap();
        assert_eq!(version(&new).unwrap(), "99.1.2");
        assert_eq!(toml, set_version(&new, old).unwrap());

        let new = set_lock(&lock, old, "99.1.2").unwrap();
        let changed: Vec<_> = lock
            .lines()
            .zip(new.lines())
            .filter(|(a, b)| a != b)
            .collect();
        let members = toml
            .lines()
            .find(|line| line.starts_with("members"))
            .unwrap();
        assert_eq!(changed.len(), members.matches('/').count());
        assert!(set_lock(&lock, "98.0.0", "99.1.2").is_err());
    }

    #[test]
    fn a_release_takes_what_is_under_next() {
        let text = "# New\n\n## Next\n\n- One\n- Two\n\n## 0.2.0\n\n- Old\n";
        let new = take_next(text, "0.3.0").unwrap();
        assert_eq!(section(&new, "0.3.0"), Some("- One\n- Two"));
        assert_eq!(section(&new, "0.2.0"), Some("- Old"));
        assert_eq!(section(&new, "Next"), None);
        // Again: nothing more to take, and nothing is lost.
        assert_eq!(take_next(&new, "0.3.0").unwrap(), new);
        assert!(take_next(&new, "0.4.0").is_err());
        // The real one has a place for the next line.
        assert!(here("CHANGELOG.md").contains("\n## Next\n"));
    }

    #[test]
    fn packages_get_the_version_and_the_sums() {
        let sums: String = [Os::Linux, Os::MacOs, Os::Windows]
            .into_iter()
            .zip(["1", "2", "3"])
            .map(|(os, n)| format!("{}  {}\n", n.repeat(64), asset_name(os, "99.1.2")))
            .collect();
        for (path, sum) in PACKAGES.into_iter().zip(["1", "1", "2", "3", "", ""]) {
            let text = here(path);
            let new = set_package(path, &text, "99.1.2", &sums).unwrap();
            assert!(new.contains("99.1.2"), "{path}");
            assert!(new.contains(&sum.repeat(64)), "{path}");
            assert_eq!(new.lines().count(), text.lines().count());
            // Nothing of the release before is left.
            let old = version(&here("Cargo.toml")).unwrap().to_owned();
            assert!(!new.contains(&old), "{path}");
            assert!(!without_notes(&new).contains("tools/release"), "{path}");
        }
        assert!(set_package(PACKAGES[0], &here(PACKAGES[0]), "99.1.3", &sums).is_err());
    }
}
