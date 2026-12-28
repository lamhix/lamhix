//! Collects the licenses of everything built into Lamhix, which have to go along with it.
//!
//! ```sh
//! cargo run -p licenses                # check that Lamhix may use all of them
//! cargo run -p licenses -- FILE.txt    # and write them to a file, for a release
//! ```

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, Result, bail, ensure};
use serde_json::Value;

/// What Lamhix is released for (`.github/workflows/release.yml`).
const TARGETS: [&str; 4] = [
    "x86_64-unknown-linux-gnu",
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-pc-windows-msvc",
];

/// Licenses that a GPL-3.0 program may contain. Look a new one up before adding it here.
const ALLOWED: [&str; 15] = [
    "0BSD",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "CC0-1.0",
    "CDLA-Permissive-2.0",
    "IJG",
    "ISC",
    "MIT",
    "MIT-0",
    "MPL-2.0",
    "Unicode-3.0",
    "Zlib",
];

const MIT: &str = include_str!("mit.txt");
const APACHE: &str = include_str!("apache-2.0.txt");
const TWEMOJI: &str = include_str!("../../../crates/lamhix/resources/twemoji.md");

#[derive(Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Library {
    name: String,
    version: String,
    license: String,
    authors: String,
    website: String,
    folder: String,
}

fn main() -> Result<()> {
    let libraries = libraries()?;
    let refused: Vec<_> = libraries
        .iter()
        .filter(|library| !allowed(&library.license))
        .map(|library| format!("{} ({})", library.name, library.license))
        .collect();
    ensure!(
        refused.is_empty(),
        "not in the list of licenses that Lamhix may contain: {}",
        refused.join(", ")
    );
    println!(
        "{} libraries, all with a license that fits",
        libraries.len()
    );
    if let Some(file) = std::env::args_os().nth(1) {
        let text = notices(&libraries)?;
        std::fs::write(&file, &text).with_context(|| format!("could not write {file:?}"))?;
        println!("{} KB in {}", text.len() / 1024, Path::new(&file).display());
    }
    Ok(())
}

/// Every library that ends up in Lamhix on one of the systems.
fn libraries() -> Result<BTreeSet<Library>> {
    let mut all = BTreeSet::new();
    for target in TARGETS {
        let out = Command::new(std::env::var_os("CARGO").unwrap_or("cargo".into()))
            .args(["metadata", "--format-version", "1", "--locked"])
            .args(["--filter-platform", target])
            .output()?;
        if !out.status.success() {
            bail!("cargo metadata: {}", String::from_utf8_lossy(&out.stderr));
        }
        all.extend(built_in(&serde_json::from_slice(&out.stdout)?)?);
    }
    Ok(all)
}

/// Those that `cargo metadata` has for one system, without what only builds or tests it.
fn built_in(metadata: &Value) -> Result<Vec<Library>> {
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let packages: HashMap<String, Value> = list(&metadata["packages"])
        .into_iter()
        .map(|package| (text(&package["id"]), package))
        .collect();
    let needs: HashMap<String, Vec<String>> = list(&metadata["resolve"]["nodes"])
        .iter()
        .map(|node| {
            let built_in =
                |dep: &&Value| list(&dep["dep_kinds"]).iter().any(|k| k["kind"].is_null());
            let deps = list(&node["deps"]);
            let deps = deps.iter().filter(built_in).map(|dep| text(&dep["pkg"]));
            (text(&node["id"]), deps.collect())
        })
        .collect();
    let app = packages
        .iter()
        .find(|(_, package)| package["name"] == "lamhix");
    let mut next = vec![app.context("no package named lamhix")?.0.clone()];
    let mut seen = BTreeSet::new();
    while let Some(id) = next.pop() {
        if seen.insert(id.clone()) {
            next.extend(needs.get(&id).into_iter().flatten().cloned());
        }
    }
    let theirs = |package: &&Value| !package["source"].is_null();
    let found = seen.iter().filter_map(|id| packages.get(id)).filter(theirs);
    Ok(found
        .map(|package| Library {
            name: text(&package["name"]),
            version: text(&package["version"]),
            license: text(&package["license"]),
            authors: list(&package["authors"])
                .iter()
                .map(text)
                .collect::<Vec<_>>()
                .join(", "),
            website: text(&package["repository"]),
            folder: Path::new(&text(&package["manifest_path"]))
                .parent()
                .map(|folder| folder.display().to_string())
                .unwrap_or_default(),
        })
        .collect())
}

/// Whether `license`, as in Cargo.toml ("MIT OR Apache-2.0"), leaves one we may use.
fn allowed(license: &str) -> bool {
    /// A choice of what has to hold together; the position is after it.
    fn any(words: &[String], at: &mut usize) -> bool {
        let mut fits = all(words, at);
        while words
            .get(*at)
            .is_some_and(|word| word == "OR" || word == "/")
        {
            *at += 1;
            fits |= all(words, at);
        }
        fits
    }
    fn all(words: &[String], at: &mut usize) -> bool {
        let mut fits = one(words, at);
        while words.get(*at).is_some_and(|word| word == "AND") {
            *at += 1;
            fits &= one(words, at);
        }
        fits
    }
    fn one(words: &[String], at: &mut usize) -> bool {
        let Some(word) = words.get(*at) else {
            return false;
        };
        *at += 1;
        if word == "(" {
            let fits = any(words, at);
            let closed = words.get(*at).is_some_and(|word| word == ")");
            *at += 1;
            return fits && closed;
        }
        let mut name = word.clone();
        if words.get(*at).is_some_and(|word| word == "WITH") {
            name += &format!(" WITH {}", words.get(*at + 1).map_or("", String::as_str));
            *at += 2;
        }
        ALLOWED.contains(&name.as_str())
    }
    let spaced = ["(", ")", "/"]
        .iter()
        .fold(license.to_string(), |text, sign| {
            text.replace(sign, &format!(" {sign} "))
        });
    let words: Vec<String> = spaced.split_whitespace().map(str::to_string).collect();
    let mut at = 0;
    any(&words, &mut at) && at == words.len()
}

/// The file for a release: the libraries, and then every text once, with whose it is.
fn notices(libraries: &BTreeSet<Library>) -> Result<String> {
    let mut texts: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    for library in libraries {
        let mut found = Vec::new();
        texts_in(Path::new(&library.folder), 3, &mut found)?;
        if let (true, Some(sibling)) = (found.is_empty(), sibling(library, libraries)) {
            texts_in(Path::new(&sibling.folder), 3, &mut found)?;
        }
        if found.is_empty() {
            found.push(standard(library)?);
        }
        for text in found {
            // The same text is often wrapped at another width.
            let key = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let (_, names) = texts.entry(key).or_insert_with(|| (text, Vec::new()));
            let name = format!("{} {}", library.name, library.version);
            if names.last() != Some(&name) {
                names.push(name);
            }
        }
    }
    let mut out = String::from(
        "Lamhix is free software under the GNU General Public License, version 3 or later (see\n\
         LICENSE). It contains the libraries below, each under its own license. Not all of them\n\
         are in the copy for every system.\n\n",
    );
    if libraries
        .iter()
        .any(|library| library.license.contains("IJG"))
    {
        // Its license asks for this sentence.
        out += "This software is based in part on the work of the Independent JPEG Group.\n\n";
    }
    for library in libraries {
        let Library {
            name,
            version,
            license,
            website,
            ..
        } = library;
        writeln!(out, "{name} {version}: {license}  {website}")?;
    }
    let line = "=".repeat(80);
    let mut texts: Vec<_> = texts.into_values().collect();
    texts.sort_by(|(_, a), (_, b)| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    for (text, names) in &texts {
        write!(out, "\n{line}\n{}\n\n{}\n", names.join(", "), text.trim())?;
    }
    write!(out, "\n{line}\n{}\n", TWEMOJI.replace('\r', "").trim())?;
    Ok(out)
}

/// The license files in a library's folder, and in those of the code it brings along.
fn texts_in(folder: &Path, deep: usize, found: &mut Vec<String>) -> Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(folder)
        .with_context(|| format!("no folder {}", folder.display()))?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    for path in entries {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let code = [".rs", ".toml", ".py", ".sh", ".json"]
            .iter()
            .any(|end| name.ends_with(end));
        let license = [
            "license",
            "licence",
            "copying",
            "notice",
            "unlicense",
            "copyright",
        ]
        .iter()
        .any(|start| name.starts_with(start));
        if path.is_dir() {
            if deep > 1 {
                texts_in(&path, deep - 1, found)?;
            }
        } else if license && !code {
            let text = String::from_utf8_lossy(&std::fs::read(&path)?).replace('\r', "");
            // On Windows, git leaves a link as a file with only where it leads.
            match folder.join(text.trim()) {
                to if text.lines().count() == 1 && to.is_file() => {
                    found.push(std::fs::read_to_string(to)?.replace('\r', ""));
                }
                _ => found.push(text),
            }
        }
    }
    Ok(())
}

/// Another library of the same project under the same license: often only one has the text.
fn sibling<'a>(library: &Library, all: &'a BTreeSet<Library>) -> Option<&'a Library> {
    all.iter().find(|other| {
        other.name != library.name
            && !library.website.is_empty()
            && other.website == library.website
            && other.license == library.license
            && other.authors == library.authors
    })
}

/// For a library that comes without the text of its license.
fn standard(library: &Library) -> Result<String> {
    let whose = match library.authors.as_str() {
        "" => format!("the authors of {}", library.name),
        authors => authors.to_string(),
    };
    if library.license.contains("MIT") {
        return Ok(format!("MIT License\n\nCopyright (c) {whose}\n\n{MIT}"));
    }
    ensure!(
        library.license.contains("Apache-2.0"),
        "{} has no license file, and there is no text here for {}",
        library.name,
        library.license
    );
    Ok(format!("Copyright {whose}\n\n{APACHE}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn licenses_that_fit() {
        for fits in [
            "MIT",
            "MIT/Apache-2.0",
            "GPL-2.0-only OR Apache-2.0",
            "(MIT OR Apache-2.0) AND Unicode-3.0",
            "Apache-2.0 WITH LLVM-exception OR SSPL-1.0",
            "ISC AND (Apache-2.0 OR ISC) AND MIT",
        ] {
            assert!(allowed(fits), "{fits}");
        }
        for not in [
            "",
            "GPL-2.0-only",
            "MIT AND SSPL-1.0",
            "(MIT OR ISC) AND SSPL-1.0",
            "Apache-2.0 WITH other-exception",
            "(MIT",
            "MIT ISC",
        ] {
            assert!(!allowed(not), "{not}");
        }
    }

    #[test]
    fn a_text_of_the_same_project() {
        let library = |name: &str, website: &str| Library {
            name: name.into(),
            website: website.into(),
            ..Library::default()
        };
        let [one, two] = [library("one", "x.example"), library("two", "x.example")];
        let alone = library("alone", "");
        let all = BTreeSet::from([one, two, library("other", ""), library("far", "y.example")]);
        let found = sibling(&library("one", "x.example"), &all);
        assert_eq!(found.map(|library| library.name.as_str()), Some("two"));
        assert_eq!(sibling(&alone, &all), None);
    }

    #[test]
    fn only_what_is_built_in() {
        let metadata = serde_json::json!({
            "packages": [
                {"id": "app", "name": "lamhix", "source": null, "manifest_path": "app/Cargo.toml"},
                {"id": "used", "name": "used", "version": "1.0.0", "source": "registry",
                 "license": "MIT", "authors": ["Sam", "Kim"], "manifest_path": "used/Cargo.toml"},
                {"id": "deep", "name": "deep", "source": "registry", "manifest_path": "deep/Cargo.toml"},
                {"id": "test", "name": "test", "source": "registry", "manifest_path": "test/Cargo.toml"},
                {"id": "build", "name": "build", "source": "registry", "manifest_path": "b/Cargo.toml"},
            ],
            "resolve": {"nodes": [
                {"id": "app", "deps": [
                    {"pkg": "used", "dep_kinds": [{"kind": null}]},
                    {"pkg": "test", "dep_kinds": [{"kind": "dev"}]},
                    {"pkg": "build", "dep_kinds": [{"kind": "build"}]},
                ]},
                {"id": "used", "deps": [{"pkg": "deep", "dep_kinds": [{"kind": "build"}, {"kind": null}]}]},
            ]},
        });
        let found = built_in(&metadata).unwrap();
        let names: BTreeSet<_> = found.iter().map(|library| library.name.as_str()).collect();
        assert_eq!(names, ["deep", "used"].into());
        let used = found.iter().find(|library| library.name == "used").unwrap();
        assert_eq!(
            (used.authors.as_str(), used.folder.as_str()),
            ("Sam, Kim", "used")
        );
        assert!(standard(used).unwrap().contains("Copyright (c) Sam, Kim"));
    }
}
