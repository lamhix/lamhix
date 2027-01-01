use anyhow::{Context as _, ensure};
use lamhix_core::update::{Os, REPO, asset_name, checksum_for};

pub type File = (String, String);

pub fn version(cargo_toml: &str) -> anyhow::Result<&str> {
    cargo_toml
        .lines()
        .find_map(|line| line.strip_prefix("version = \"")?.strip_suffix('"'))
        .context("no version in Cargo.toml")
}

pub fn set_version(cargo_toml: &str, new: &str) -> anyhow::Result<String> {
    set_line(cargo_toml, "version = ", &format!("\"{new}\""))
}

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

pub fn section<'a>(changelog: &'a str, heading: &str) -> Option<&'a str> {
    let heading = format!("\n## {heading}\n");
    let start = changelog.find(&heading)? + heading.len();
    let rest = &changelog[start..];
    let text = rest[..rest.find("\n## ").unwrap_or(rest.len())].trim();
    (!text.is_empty()).then_some(text)
}

pub const CHANGES: &str = "changes";

pub fn is_a_change(name: &str) -> bool {
    name.ends_with(".md") && name != "README.md"
}

pub fn add_version(changelog: &str, version: &str, changes: &[File]) -> anyhow::Result<String> {
    if section(changelog, version).is_some() {
        return Ok(changelog.into());
    }
    let lines: Vec<&str> = changes.iter().map(|(_, text)| text.trim()).collect();
    let lines = lines.join("\n");
    ensure!(
        !lines.is_empty(),
        "Nothing is in {CHANGES}. Write what's new there first, a file for each change"
    );
    let newest = changelog
        .find("\n## ")
        .context("no release in CHANGELOG.md")?;
    let (top, releases) = changelog.split_at(newest);
    Ok(format!("{top}\n## {version}\n\n{lines}\n{releases}"))
}

pub const PACKAGES: [&str; 6] = [
    "packaging/arch/PKGBUILD",
    "packaging/arch/.SRCINFO",
    CASK,
    "packaging/winget/Lamhix.Lamhix.installer.yaml",
    "packaging/winget/Lamhix.Lamhix.locale.en-US.yaml",
    "packaging/winget/Lamhix.Lamhix.yaml",
];

pub const CASK: &str = "packaging/homebrew/Casks/lamhix.rb";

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

pub fn without_notes(text: &str) -> String {
    text.split_inclusive('\n')
        .filter(|line| !line.starts_with('#') || line.starts_with("# yaml-language-server:"))
        .collect()
}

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
    fn a_release_takes_every_change() {
        let text = "# New\n\n## 0.2.0\n\n- Old\n";
        let changes =
            [("one", "- One\n"), ("two", "- Two\n- Three\n")].map(|(a, b)| (a.into(), b.into()));
        let new = add_version(text, "0.3.0", &changes).unwrap();
        let wanted = "# New\n\n## 0.3.0\n\n- One\n- Two\n- Three\n\n## 0.2.0\n\n- Old\n";
        assert_eq!(new, wanted);
        assert_eq!(add_version(&new, "0.3.0", &changes).unwrap(), new);
        assert!(add_version(&new, "0.4.0", &[]).is_err());
    }

    #[test]
    fn what_comes_next_is_written_apart() {
        assert!(!here("CHANGELOG.md").contains("\n## Next\n"));
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../changes");
        for file in std::fs::read_dir(folder).unwrap() {
            let name = file.unwrap().file_name().into_string().unwrap();
            if is_a_change(&name) {
                let text = here(&format!("{CHANGES}/{name}"));
                let fine = text.trim().lines().all(|line| line.starts_with("- **"));
                assert!(
                    fine,
                    "{name}: every line begins with - and its gist in bold"
                );
            }
        }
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
            let old = version(&here("Cargo.toml")).unwrap().to_owned();
            assert!(!new.contains(&old), "{path}");
            assert!(!without_notes(&new).contains("tools/release"), "{path}");
        }
        assert!(set_package(PACKAGES[0], &here(PACKAGES[0]), "99.1.3", &sums).is_err());
    }
}
