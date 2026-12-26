//! Updates from GitHub releases: which release is newer, which of its files fits this
//! system, its checksum and signature, and whether this copy of Lamhix can replace itself. No network or
//! files here; the app fetches, downloads and installs.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The repository whose releases Lamhix updates from.
pub const REPO: &str = "lamhix/lamhix";

/// The release file with the checksum of every other one, and the signature of that file.
pub const SUMS: &str = "SHA256SUMS";
pub const SIGNATURE: &str = "SHA256SUMS.minisig";

/// The public key of releases, as `tools/sign-release` writes it. More than one may be
/// there, to move from one key to the next.
const KEYS: &str = include_str!("update.pub");

/// Whether the checksums `sums` are signed with the key of Lamhix's releases. GitHub alone
/// is not enough: whoever gets into the account could change the files and their checksums.
/// The names of the files have the version in them, so an old release can't pass for a new
/// one either.
pub fn verify(sums: &str, signature: &str) -> anyhow::Result<()> {
    verify_with(KEYS, sums, signature)
}

/// [`verify`] with other keys, for tests.
pub fn verify_with(keys: &str, sums: &str, signature: &str) -> anyhow::Result<()> {
    let keys = self::keys(keys);
    anyhow::ensure!(!keys.is_empty(), "this copy was built without a key");
    let signature = minisign_verify::Signature::decode(signature)
        .map_err(|err| anyhow::anyhow!("the signature is damaged: {err}"))?;
    anyhow::ensure!(
        keys.iter()
            .any(|key| key.verify(sums.as_bytes(), &signature, false).is_ok()),
        "it is not signed by the people who make Lamhix"
    );
    Ok(())
}

/// The keys in a public key file.
pub fn keys(text: &str) -> Vec<minisign_verify::PublicKey> {
    text.lines()
        .filter_map(|line| minisign_verify::PublicKey::from_base64(line.trim()).ok())
        .collect()
}

/// `https://api.github.com`, or `LAMHIX_UPDATE_API` (a test server standing in for it).
pub fn api_base() -> String {
    std::env::var("LAMHIX_UPDATE_API")
        .ok()
        .filter(|base| !base.is_empty())
        .unwrap_or_else(|| "https://api.github.com".into())
        .trim_end_matches('/')
        .to_string()
}

/// The latest published release (drafts and pre-releases are skipped by GitHub).
pub fn latest_url() -> String {
    format!("{}/repos/{REPO}/releases/latest", api_base())
}

/// One release by its version, for its notes ("What's new" after an update).
pub fn release_url(version: &str) -> String {
    format!(
        "{}/repos/{REPO}/releases/tags/v{}",
        api_base(),
        version.trim_start_matches('v')
    )
}

/// The release's page on GitHub.
pub fn page_url(version: &str) -> String {
    format!(
        "https://github.com/{REPO}/releases/tag/v{}",
        version.trim_start_matches('v')
    )
}

/// The release, as GitHub's API describes it (only what Lamhix uses).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Release {
    pub tag_name: String,
    /// The release's page, for a copy that can't update itself.
    pub html_url: String,
    /// The release notes (Markdown).
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Asset {
    pub name: String,
    /// The API address: with `Accept: application/octet-stream` it serves the file, from
    /// private repositories too when a token is sent.
    pub url: String,
    #[serde(default)]
    pub size: u64,
}

impl Release {
    pub fn parse(json: &str) -> anyhow::Result<Self> {
        Ok(serde_json::from_str(json)?)
    }

    /// The version without the leading "v".
    pub fn version(&self) -> &str {
        self.tag_name.trim_start_matches('v')
    }

    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|asset| asset.name == name)
    }
}

/// "1.2.3" or "v1.2.3" as numbers; a pre-release ("1.2.3-beta") is not a version to move to.
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.trim().trim_start_matches('v').split('.');
    let version = (
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    );
    parts.next().is_none().then_some(version)
}

/// Whether `latest` is a newer version than `current`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    MacOs,
    Linux,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }
}

/// The release file for `os`, as `.github/workflows/release.yml` names it.
pub fn asset_name(os: Os, version: &str) -> String {
    match os {
        Os::Windows => format!("lamhix-{version}-windows-x64-setup.exe"),
        Os::MacOs => format!("lamhix-{version}-macos-universal.dmg"),
        Os::Linux => format!("lamhix-{version}-linux-x86_64.tar.gz"),
    }
}

/// The SHA-256 of `name` in a `SHA256SUMS` file (`sha256sum` output: hash, two spaces or
/// " *", name), lower case.
pub fn checksum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        let file = file.trim_start().trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

/// The SHA-256 of a file, lower case hex, read in chunks (release files are megabytes).
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// How this copy of Lamhix was installed, which decides whether it can update itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Install {
    /// macOS: the `Lamhix.app` bundle (from the disk image), replaced as a whole.
    MacBundle(PathBuf),
    /// Windows: the per-user installer's folder; a newer installer runs over it.
    WindowsInstaller(PathBuf),
    /// Linux: `install.sh`'s copy in `~/.local/bin`; the new binary replaces it.
    LinuxLocal(PathBuf),
    /// Linux: a package of the distribution. Its package manager brings the new version, so
    /// Lamhix only says that there is one.
    LinuxPackage,
    /// Built from source (`cargo install`, `target/release`) or unpacked by hand: it tells
    /// you about new versions but never replaces itself.
    Other,
}

impl Install {
    pub fn can_update(&self) -> bool {
        !matches!(self, Self::Other | Self::LinuxPackage)
    }
}

/// Work out [`Install`] from the running program's path. `has_uninstaller` says whether
/// the Inno Setup uninstaller (`unins000.exe`) sits beside it, and `local_bin` is
/// `install.sh`'s target folder (`$XDG_BIN_HOME` or `~/.local/bin`).
pub fn install_kind(
    os: Os,
    exe: &Path,
    has_uninstaller: bool,
    local_bin: Option<&Path>,
) -> Install {
    match os {
        Os::MacOs => {
            // .../Lamhix.app/Contents/MacOS/lamhix
            let macos = exe.parent();
            let contents = macos.and_then(Path::parent);
            let bundle = contents.and_then(Path::parent);
            match (macos, contents, bundle) {
                (Some(m), Some(c), Some(b))
                    if m.file_name().is_some_and(|n| n == "MacOS")
                        && c.file_name().is_some_and(|n| n == "Contents")
                        && b.extension().is_some_and(|e| e == "app") =>
                {
                    Install::MacBundle(b.to_path_buf())
                }
                _ => Install::Other,
            }
        }
        Os::Windows => match exe.parent() {
            Some(dir) if has_uninstaller => Install::WindowsInstaller(dir.to_path_buf()),
            _ => Install::Other,
        },
        Os::Linux => match local_bin {
            Some(bin) if exe.parent() == Some(bin) => Install::LinuxLocal(exe.to_path_buf()),
            // Not /usr/local: what is there was put there by hand.
            _ if ["/usr/bin", "/usr/lib", "/opt", "/nix/store"]
                .iter()
                .any(|dir| exe.starts_with(dir)) =>
            {
                Install::LinuxPackage
            }
            _ => Install::Other,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(is_newer("v0.1.0", "0.0.9"));
        assert!(is_newer("0.10.0", "0.9.0"));
        assert!(is_newer("1.0.0", "0.99.99"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
        // Not a plain version: never offered.
        assert!(!is_newer("v0.2.0-beta", "0.1.0"));
        assert!(!is_newer("nightly", "0.1.0"));
        assert_eq!(parse_version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.2"), None);
        assert_eq!(parse_version("1.2.3.4"), None);
    }

    #[test]
    fn takes_only_what_is_signed() {
        // The example of minisign-verify.
        let key = "untrusted comment: a key\n\
                   RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3\n";
        let signature = "untrusted comment: signature from minisign secret key\n\
            RUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=\n\
            trusted comment: timestamp:1633700835\tfile:test\tprehashed\n\
            wLMDjy9FLAuxZ3q4NlEvkgtyhrr0gtTu6KC4KBJdITbbOeAi1zBIYo0v4iTgt8jJpIidRJnp94ABQkJAgAooBQ==";
        assert!(verify_with(key, "test", signature).is_ok());
        assert!(verify_with(key, "Test", signature).is_err());
        assert!(verify_with(key, "test", "").is_err());
        // No key: nothing is taken, rather than everything.
        assert!(verify_with("untrusted comment: none\n", "test", signature).is_err());
    }

    #[test]
    fn the_key_file_can_be_read() {
        // Each line is a comment or a key: a damaged key must not go unnoticed.
        let comments = |line: &&str| !line.starts_with("untrusted comment:");
        assert_eq!(KEYS.lines().filter(comments).count(), keys(KEYS).len());
    }

    #[test]
    fn reads_a_release_from_the_api() {
        let json = r#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/lamhix/lamhix/releases/tag/v0.2.0",
            "draft": false,
            "assets": [
                {"name": "SHA256SUMS", "url": "https://api.github.com/a/1", "size": 300},
                {"name": "lamhix-0.2.0-macos-universal.dmg", "url": "https://api.github.com/a/2", "size": 9000000}
            ]
        }"#;
        let release = Release::parse(json).unwrap();
        assert_eq!(release.version(), "0.2.0");
        let dmg = release
            .asset(&asset_name(Os::MacOs, release.version()))
            .unwrap();
        assert_eq!(dmg.url, "https://api.github.com/a/2");
        assert!(release.asset(&asset_name(Os::Windows, "0.2.0")).is_none());
    }

    #[test]
    fn asset_names_match_the_release_workflow() {
        assert_eq!(
            asset_name(Os::Windows, "0.2.0"),
            "lamhix-0.2.0-windows-x64-setup.exe"
        );
        assert_eq!(
            asset_name(Os::MacOs, "0.2.0"),
            "lamhix-0.2.0-macos-universal.dmg"
        );
        assert_eq!(
            asset_name(Os::Linux, "0.2.0"),
            "lamhix-0.2.0-linux-x86_64.tar.gz"
        );
    }

    #[test]
    fn the_linux_installer_has_the_same_keys() {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/linux/get.sh");
        let script = std::fs::read_to_string(script).unwrap();
        let keys = |text: &str| -> Vec<String> {
            let lines = text.lines().filter(|line| line.starts_with("RW"));
            lines.map(|line| line.trim().to_string()).collect()
        };
        assert!(!keys(KEYS).is_empty());
        assert_eq!(keys(&script), keys(KEYS));
    }

    #[test]
    fn package_managers_ask_for_files_the_release_has() {
        let packaging = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging");
        // The version of the last release: theirs may be older than this one, never newer.
        let version_in = |file: &str, before: &str| {
            let text = std::fs::read_to_string(packaging.join(file)).unwrap();
            let line = text.lines().find_map(|line| line.strip_prefix(before));
            let version = line.unwrap().trim().trim_matches('"').to_string();
            assert!(parse_version(&version).is_some(), "{file}: {version}");
            assert!(!is_newer(&version, env!("CARGO_PKG_VERSION")), "{file}");
            (text, version)
        };
        let link = "https://github.com/lamhix/lamhix/releases/download/v";

        let (text, _) = version_in("arch/PKGBUILD", "pkgver=");
        assert!(text.contains(r#"_name="lamhix-$pkgver-linux-x86_64""#));
        assert_eq!(asset_name(Os::Linux, "V"), "lamhix-V-linux-x86_64.tar.gz");

        let (text, _) = version_in("homebrew/Casks/lamhix.rb", "  version ");
        let file = asset_name(Os::MacOs, "#{version}");
        assert!(text.contains(&format!("{link}#{{version}}/{file}")));

        let (text, version) = version_in("winget/Lamhix.Lamhix.installer.yaml", "PackageVersion: ");
        let file = asset_name(Os::Windows, &version);
        assert!(text.contains(&format!("{link}{version}/{file}")));
        let installer = std::fs::read_to_string(packaging.join("windows/lamhix.iss")).unwrap();
        let id = installer.lines().find_map(|l| l.strip_prefix("AppId={"));
        assert!(text.contains(&format!("ProductCode: '{}_is1'", id.unwrap())));
        for other in ["", ".locale.en-US"] {
            let file = format!("winget/Lamhix.Lamhix{other}.yaml");
            assert_eq!(version_in(&file, "PackageVersion: ").1, version);
        }
    }

    #[test]
    fn finds_a_checksum() {
        let hash = "a".repeat(64);
        let sums = format!(
            "{} lamhix-0.2.0-windows-x64.zip\n{hash}  lamhix-0.2.0-macos-universal.dmg\n",
            "b".repeat(64)
        );
        assert_eq!(
            checksum_for(&sums, "lamhix-0.2.0-macos-universal.dmg"),
            Some(hash.clone())
        );
        assert_eq!(
            checksum_for(&format!("{hash} *x.dmg"), "x.dmg"),
            Some(hash.clone())
        );
        assert_eq!(
            checksum_for(&sums, "lamhix-0.2.0-linux-x86_64.tar.gz"),
            None
        );
        assert_eq!(checksum_for("short  x.dmg", "x.dmg"), None);
    }

    #[test]
    fn hashes_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("abc");
        std::fs::write(&path, "abc").unwrap();
        assert_eq!(
            sha256_file(&path).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn knows_how_it_was_installed() {
        let exe = Path::new("/Applications/Lamhix.app/Contents/MacOS/lamhix");
        assert_eq!(
            install_kind(Os::MacOs, exe, false, None),
            Install::MacBundle("/Applications/Lamhix.app".into())
        );
        let cargo = Path::new("/Users/me/.cargo/bin/lamhix");
        assert_eq!(install_kind(Os::MacOs, cargo, false, None), Install::Other);

        let exe = Path::new(r"C:\Users\me\AppData\Local\Programs\Lamhix\lamhix.exe");
        assert!(install_kind(Os::Windows, exe, true, None).can_update());
        assert_eq!(install_kind(Os::Windows, exe, false, None), Install::Other);

        let bin = Path::new("/home/me/.local/bin");
        let exe = Path::new("/home/me/.local/bin/lamhix");
        assert_eq!(
            install_kind(Os::Linux, exe, false, Some(bin)),
            Install::LinuxLocal(exe.into())
        );
        let built = Path::new("/home/me/lamhix/target/release/lamhix");
        assert_eq!(
            install_kind(Os::Linux, built, false, Some(bin)),
            Install::Other
        );
        // From a package, also for somebody who has ~/.local/bin too.
        let packaged = install_kind(Os::Linux, Path::new("/usr/bin/lamhix"), false, Some(bin));
        assert_eq!(packaged, Install::LinuxPackage);
        assert!(!packaged.can_update());
        let by_hand = Path::new("/usr/local/bin/lamhix");
        assert_eq!(
            install_kind(Os::Linux, by_hand, false, Some(bin)),
            Install::Other
        );
    }
}
