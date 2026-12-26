//! Signs a release, or the list of the store, so that installed copies of Lamhix take it as
//! an update. The key of releases stays on the computer of whoever makes them, never on
//! GitHub: somebody who gets into the account there still can't make an update. The store
//! has a key of its own there, which signs its lists and nothing else.
//!
//! ```sh
//! cargo run -p sign-release -- new-key          # once
//! cargo run -p sign-release -- new-store-key    # once
//! cargo run -p sign-release -- 0.2.0      # a drafted release, then publish it
//! cargo run -p sign-release -- dist       # or a folder with the files and SHA256SUMS
//! cargo run -p sign-release -- ../extensions/store.json    # the list of the store
//! ```

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context as _, bail, ensure};
use lamhix_core::store::{self, Store};
use lamhix_core::update::{self, REPO, SIGNATURE, SUMS};
use minisign::{KeyAlgorithm, KeyPair, PublicKey, SecretKey, SecretKeyBox};

/// What the key of the store is called among the secrets of its repository.
const STORE_SECRET: &str = "STORE_KEY";

/// Where the workflow there puts it for this program.
const STORE_KEY: &str = "LAMHIX_STORE_KEY";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        ["new-key"] => new_key(&key_path(), &public_path("update.pub")),
        ["new-store-key"] => new_store_key(&public_path("store.pub"), give_to_github),
        [folder] if Path::new(folder).is_dir() => sign_folder(Path::new(folder), None),
        [list] if Path::new(list).ends_with(store::LIST) => sign_list(Path::new(list)),
        [version] if update::parse_version(version).is_some() => sign_release(version),
        _ => {
            eprintln!(
                "usage: sign-release new-key | new-store-key | <version> | <folder with {SUMS}> | <{}>",
                store::LIST
            );
            std::process::exit(2);
        }
    };
    if let Err(err) = result {
        eprintln!("\n{err:#}");
        std::process::exit(1);
    }
}

/// The secret key: outside the repository, in the home folder. `LAMHIX_SIGNING_KEY` is for
/// one kept elsewhere, such as on a USB stick.
fn key_path() -> PathBuf {
    std::env::var_os("LAMHIX_SIGNING_KEY").map_or_else(
        || {
            dirs::home_dir()
                .unwrap_or_default()
                .join(".lamhix-signing")
                .join("lamhix.key")
        },
        PathBuf::from,
    )
}

/// A public key, built into Lamhix.
fn public_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/lamhix-core/src")
        .join(name)
}

fn new_key(secret: &Path, public: &Path) -> anyhow::Result<()> {
    ensure!(
        !secret.exists(),
        "There is a key already: {}",
        secret.display()
    );
    ensure!(
        update::keys(&std::fs::read_to_string(public)?).is_empty(),
        "Lamhix has a key already. Copies out there only take updates signed with it: \
         bring it to this computer as {}",
        secret.display()
    );
    println!("Choose a password for the key. It is asked for at each release.");
    let pair = KeyPair::generate_encrypted_keypair(KeyAlgorithm::Ed25519, None)?;
    let secret_box = pair.sk.to_box(Some("Lamhix release key: keep it secret"))?;
    if SecretKeyBox::from_string(secret_box.to_string().as_str())?
        .into_secret_key(Some(String::new()))
        .is_ok()
    {
        bail!("The key needs a password. Nothing was made.");
    }
    write_secret(secret, secret_box.to_string().as_bytes())?;
    std::fs::write(public, public_text(&pair.pk, "releases of Lamhix")?)?;
    println!(
        "\nThe key:       {}\n               \
         Copy it to a safe place too (a USB stick, a password manager). Without it no\n               \
         installed copy can be updated.\n\
         Public part:   crates/lamhix-core/src/update.pub\n               \
         Commit this one; it is built into Lamhix.",
        secret.display()
    );
    Ok(())
}

/// Make the key of the store's lists and hand it to `keep`. It is written nowhere here, so
/// nobody has it but GitHub; if it is lost, the next Lamhix comes with another.
fn new_store_key(public: &Path, keep: impl Fn(&str) -> anyhow::Result<()>) -> anyhow::Result<()> {
    ensure!(
        update::keys(&std::fs::read_to_string(public)?).is_empty(),
        "The store has a key already. For another one, take the old one out of {} first: \
         copies out there get new lists again once they have the Lamhix with the new one",
        public.display()
    );
    let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519)?;
    keep(&pair.sk.to_box(Some("Lamhix store key"))?.to_string())?;
    std::fs::write(public, public_text(&pair.pk, "lists of the store")?)?;
    println!(
        "GitHub has the key now, as the secret {STORE_SECRET} of {}.\n\
         Commit crates/lamhix-core/src/store.pub: it is built into Lamhix.",
        store::REPO
    );
    Ok(())
}

/// Keep `key` as a secret of the store's repository. Only its workflows can use it, and
/// nobody can read it there.
fn give_to_github(key: &str) -> anyhow::Result<()> {
    let mut gh = Command::new("gh")
        .args(["secret", "set", STORE_SECRET, "--repo", store::REPO])
        .stdin(Stdio::piped())
        .spawn()
        .context("could not run gh, the GitHub CLI")?;
    gh.stdin
        .take()
        .context("gh takes no input")?
        .write_all(key.as_bytes())?;
    ensure!(gh.wait()?.success(), "GitHub did not take the key");
    Ok(())
}

fn public_text(key: &PublicKey, what: &str) -> anyhow::Result<String> {
    Ok(format!(
        "untrusted comment: {what} are signed with the key of this one\n{}\n",
        key.to_base64()
    ))
}

/// Write a new file that only this user can read.
fn write_secret(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        lamhix_core::make_private(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("could not write {}", path.display()))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

/// Sign the drafted release of `version` on GitHub.
fn sign_release(version: &str) -> anyhow::Result<()> {
    let version = version.trim_start_matches('v');
    let tag = format!("v{version}");
    let about = gh(&["release", "view", &tag, "--json", "isDraft"])?;
    let about: serde_json::Value = serde_json::from_str(&about)?;
    if about["isDraft"] != true {
        println!("Note: {tag} is published already. Sign the next one while it is a draft.");
    }
    println!("Downloading {tag}…");
    let dir = tempfile::tempdir()?;
    let folder = dir.path().to_string_lossy().into_owned();
    gh(&["release", "download", &tag, "--dir", &folder])?;
    sign_folder(dir.path(), Some(version))?;
    let signature = dir.path().join(SIGNATURE).to_string_lossy().into_owned();
    gh(&["release", "upload", &tag, &signature, "--clobber"])?;
    println!("{SIGNATURE} is in the release. When the notes are ready, publish it.");
    Ok(())
}

/// Run the GitHub CLI on Lamhix's repository.
fn gh(args: &[&str]) -> anyhow::Result<String> {
    let out = Command::new("gh")
        .args(args)
        .args(["--repo", REPO])
        .output()
        .context("could not run gh, the GitHub CLI")?;
    ensure!(
        out.status.success(),
        "gh {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Check the files in `folder` against their sums, and sign the sums.
fn sign_folder(folder: &Path, version: Option<&str>) -> anyhow::Result<()> {
    let sums = std::fs::read_to_string(folder.join(SUMS))
        .with_context(|| format!("no {SUMS} in {}", folder.display()))?;
    let files = check_files(folder, &sums, version)?;
    println!("To sign:");
    for file in files {
        println!("  {file}");
    }
    std::fs::write(folder.join(SIGNATURE), sign_text(&sums, "Lamhix release")?)?;
    println!("Signed.");
    Ok(())
}

/// Sign the list of the store, `store.json`, after showing what is in it.
fn sign_list(path: &Path) -> anyhow::Result<()> {
    let list = std::fs::read_to_string(path)
        .with_context(|| format!("could not read {}", path.display()))?;
    let store = check_list(&list)?;
    println!("List {} of the store, to sign:", store.number);
    for offer in store.offers() {
        let sites = match offer.sites() {
            [] => "never goes online".into(),
            sites => sites.join(", "),
        };
        println!("  {} {}: {sites}", offer.plugin.name, offer.plugin.version);
    }
    let signature = match std::env::var(STORE_KEY) {
        Ok(key) => sign_with_store_key(&key, &list)?,
        Err(_) => sign_text(&list, "Lamhix store")?,
    };
    std::fs::write(path.with_file_name(store::SIGNATURE), signature)?;
    println!("Signed. Commit {} and {}.", store::LIST, store::SIGNATURE);
    Ok(())
}

/// The list, when an installed copy takes all of it.
fn check_list(list: &str) -> anyhow::Result<Store> {
    // GitHub has it without them, so the signature would not fit.
    ensure!(!list.contains('\r'), "the list has Windows line endings");
    let store = Store::parse(list)?;
    ensure!(
        store.left_out.is_empty(),
        "Lamhix would leave out:\n{}",
        store.left_out.join("\n")
    );
    ensure!(!store.offers().is_empty(), "the list is empty");
    Ok(store)
}

/// On GitHub: sign the list with the key of the store.
fn sign_with_store_key(key: &str, list: &str) -> anyhow::Result<String> {
    ensure!(
        !key.is_empty(),
        "{} has no secret {STORE_SECRET} yet: `new-store-key` makes it",
        store::REPO
    );
    let key = SecretKeyBox::from_string(key)?.into_unencrypted_secret_key()?;
    let signature = sign(&key, list, "Lamhix store")?;
    store::verify(list, &signature).with_context(|| {
        format!(
            "{STORE_SECRET} is not the key Lamhix is built with (crates/lamhix-core/src/store.pub)"
        )
    })?;
    Ok(signature)
}

/// Ask for the key's password and sign `text`.
fn sign_text(text: &str, what: &str) -> anyhow::Result<String> {
    let path = key_path();
    let key = std::fs::read_to_string(&path).with_context(|| {
        format!(
            "no key at {} (make one with `new-key`, or bring it here)",
            path.display()
        )
    })?;
    let key = SecretKeyBox::from_string(&key)?.into_secret_key(None)?;
    let signature = sign(&key, text, what)?;
    // What an installed copy will do.
    update::verify(text, &signature).context(
        "This is not the key Lamhix is built with (crates/lamhix-core/src/update.pub), so \
         nothing was signed",
    )?;
    Ok(signature)
}

fn sign(key: &SecretKey, text: &str, what: &str) -> anyhow::Result<String> {
    let signature = minisign::sign(None, key, text.as_bytes(), None, Some(what))?;
    Ok(signature.into_string())
}

/// The files `sums` lists: each is there and matches, nothing else is, and there is one for
/// every system, of `version` if that is known.
fn check_files(folder: &Path, sums: &str, version: Option<&str>) -> anyhow::Result<Vec<String>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name == SUMS || name == SIGNATURE {
            continue;
        }
        let expected = update::checksum_for(sums, &name)
            .with_context(|| format!("{SUMS} does not list {name}"))?;
        ensure!(
            update::sha256_file(&folder.join(&name))? == expected,
            "{name} is not the file {SUMS} is about"
        );
        found.push(name);
    }
    ensure!(
        found.len() == sums.lines().filter(|line| !line.is_empty()).count(),
        "{SUMS} lists files that are not there"
    );
    if let Some(version) = version {
        for os in [update::Os::Windows, update::Os::MacOs, update::Os::Linux] {
            let name = update::asset_name(os, version);
            ensure!(found.contains(&name), "the release has no {name}");
        }
    }
    found.sort();
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_signed_here_is_taken_there() {
        let mine = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let other = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let public = public_text(&mine.pk, "test").unwrap();
        let sums = "aa  lamhix.exe\n";
        let signature = sign(&mine.sk, sums, "test").unwrap();
        assert!(update::verify_with(&public, sums, &signature).is_ok());
        assert!(update::verify_with(&public, "bb  lamhix.exe\n", &signature).is_err());
        let forged = sign(&other.sk, sums, "test").unwrap();
        assert!(update::verify_with(&public, sums, &forged).is_err());
        // Two keys, while moving from one to the next.
        let both = public + &public_text(&other.pk, "test").unwrap();
        assert!(update::verify_with(&both, sums, &forged).is_ok());
        assert!(update::verify_with(&both, sums, &signature).is_ok());
    }

    /// `packaging/linux/get.sh` checks signatures with openssl, so it has to read these.
    #[cfg(target_os = "linux")]
    #[test]
    fn what_is_signed_here_is_installed_by_the_line_for_linux() {
        let mine = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let other = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let name = update::asset_name(update::Os::Linux, "9.0.0");

        // A release whose install.sh only says that it ran.
        for folder in ["lamhix", "latest/download", "download/v9.0.0"] {
            std::fs::create_dir_all(at(folder)).unwrap();
        }
        std::fs::write(at("lamhix/install.sh"), "echo it ran\n").unwrap();
        let archive = at("download/v9.0.0").join(&name);
        let mut tar = Command::new("tar");
        tar.arg("czf").arg(&archive).arg("-C").arg(dir.path());
        assert!(tar.arg("lamhix").status().unwrap().success());
        let sums = format!("{}  {name}\n", update::sha256_file(&archive).unwrap());
        std::fs::write(at("latest/download").join(SUMS), &sums).unwrap();

        // The script, with this key in place of the real one.
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/linux/get.sh");
        let script = std::fs::read_to_string(script).unwrap();
        let real = include_str!("../../../crates/lamhix-core/src/update.pub");
        let real = real.lines().find(|line| line.starts_with("RW")).unwrap();
        assert!(script.contains(real));
        std::fs::write(at("get.sh"), script.replace(real, &mine.pk.to_base64())).unwrap();

        let run = |key: &SecretKey| {
            let signature = sign(key, &sums, "Lamhix release").unwrap();
            std::fs::write(at("latest/download").join(SIGNATURE), signature).unwrap();
            let out = Command::new("sh")
                .arg(at("get.sh"))
                .env(
                    "LAMHIX_RELEASES",
                    format!("file://{}", dir.path().display()),
                )
                .env_remove("SUDO_USER")
                .output()
                .unwrap();
            let said = [out.stdout, out.stderr].concat();
            (out.status.success(), String::from_utf8(said).unwrap())
        };
        let (done, said) = run(&mine.sk);
        assert!(done && said.contains("it ran"), "{said}");
        let (done, said) = run(&other.sk);
        assert!(!done && said.contains("isn't signed by"), "{said}");
    }

    #[test]
    fn a_signed_list_is_taken_once_and_never_an_older_one() {
        let mine = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let other = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let public = public_text(&mine.pk, "test").unwrap();
        let verify = |list: &str, signature: &str| update::verify_with(&public, list, signature);
        let list = |number: u64| {
            let manifest = "name = \"One\"\nkeyword = \"one\"\nmain = \"main.js\"";
            let files = serde_json::json!({ "extension.toml": manifest, "main.js": "" });
            let extensions = serde_json::json!([{ "id": "one", "files": files }]);
            serde_json::json!({ "number": number, "extensions": extensions }).to_string()
        };
        let built_in = store::current().number;
        let new = list(built_in + 2);
        check_list(&new).unwrap();
        let forged = sign(&other.sk, &new, "test").unwrap();
        assert!(store::take_with(verify, &new, &forged).is_err());
        assert_eq!(store::current().number, built_in);

        let signature = sign(&mine.sk, &new, "test").unwrap();
        assert!(store::take_with(verify, &new, &signature).unwrap());
        assert_eq!(store::current().offers()[0].plugin.id, "one");
        assert!(!store::take_with(verify, &new, &signature).unwrap());

        let old = list(built_in + 1);
        let signature = sign(&mine.sk, &old, "test").unwrap();
        assert!(!store::take_with(verify, &old, &signature).unwrap());
        assert_eq!(store::current().number, built_in + 2);
    }

    #[test]
    fn only_signs_a_list_that_is_taken_whole() {
        assert!(check_list(r#"{"number": 1, "extensions": []}"#).is_err());
        let bad = r#"{"number": 1, "extensions": [{"id": "one", "files": {}}]}"#;
        let err = check_list(bad).err().unwrap().to_string();
        assert!(err.contains("one: no extension.toml"), "{err}");
        assert!(check_list("{\r\n}").is_err());
    }

    #[test]
    fn only_signs_files_that_match() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.zip");
        std::fs::write(&file, "abc").unwrap();
        let sums = format!("{}  a.zip\n", update::sha256_file(&file).unwrap());
        assert_eq!(check_files(dir.path(), &sums, None).unwrap(), ["a.zip"]);
        // Not what this version should have.
        assert!(check_files(dir.path(), &sums, Some("0.2.0")).is_err());
        // One more listed than there is, one more there than listed, and another content.
        let more = format!("{sums}{}  b.zip\n", "b".repeat(64));
        assert!(check_files(dir.path(), &more, None).is_err());
        assert!(check_files(dir.path(), "", None).is_err());
        std::fs::write(&file, "abd").unwrap();
        assert!(check_files(dir.path(), &sums, None).is_err());
    }

    #[test]
    fn the_key_of_the_store_goes_to_github_and_nowhere_else() {
        let dir = tempfile::tempdir().unwrap();
        let public = dir.path().join("store.pub");
        std::fs::write(&public, "untrusted comment: none yet\n").unwrap();
        // Without the secret there, the public half would be of no use.
        assert!(new_store_key(&public, |_| bail!("offline")).is_err());
        assert!(update::keys(&std::fs::read_to_string(&public).unwrap()).is_empty());

        let there = std::cell::RefCell::new(String::new());
        new_store_key(&public, |key| {
            *there.borrow_mut() = key.into();
            Ok(())
        })
        .unwrap();
        let key = SecretKeyBox::from_string(&there.borrow())
            .unwrap()
            .into_unencrypted_secret_key()
            .unwrap();
        let signature = sign(&key, "list", "test").unwrap();
        let keys = std::fs::read_to_string(&public).unwrap();
        assert!(update::verify_with(&keys, "list", &signature).is_ok());
        // Not good for a release of Lamhix.
        assert!(update::verify("list", &signature).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        assert!(new_store_key(&public, |_| Ok(())).is_err());
    }

    #[test]
    fn a_key_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let (secret, public) = (dir.path().join("k/lamhix.key"), dir.path().join("pub"));
        let pair = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        std::fs::write(&public, public_text(&pair.pk, "test").unwrap()).unwrap();
        assert!(new_key(&secret, &public).is_err());
        write_secret(&secret, b"key").unwrap();
        assert!(write_secret(&secret, b"another").is_err());
        assert!(new_key(&secret, &public).is_err());
        assert_eq!(std::fs::read(&secret).unwrap(), b"key");
    }
}
