//! Whole releases on a GitHub made of maps.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use anyhow::bail;
use lamhix_core::update::{Os, asset_name};

use super::*;

#[derive(Default)]
struct Fake {
    /// The files of every commit, and what branches and tags point to, as "repo name".
    commits: RefCell<Vec<BTreeMap<String, String>>>,
    refs: RefCell<BTreeMap<String, usize>>,
    /// Draft or not, signed or not.
    releases: RefCell<BTreeMap<String, (bool, bool)>>,
    notes: RefCell<String>,
    /// Pull requests: repository, branch, title, state.
    pulls: RefCell<Vec<[String; 4]>>,
    /// How the next runs end, before all others succeed.
    ends: RefCell<Vec<&'static str>>,
    yes: Cell<bool>,
    no_key: Cell<bool>,
    /// The files of the package in the AUR.
    aur: RefCell<Vec<File>>,
    bad_signature: Cell<bool>,
    log: RefCell<Vec<String>>,
}

impl Fake {
    fn new() -> Self {
        let fake = Self::default();
        let here = |path: &str| {
            let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../");
            let text = std::fs::read_to_string(format!("{root}{path}")).unwrap();
            (path.to_owned(), text.replace("\r\n", "\n"))
        };
        let mut files: BTreeMap<_, _> = files::PACKAGES.into_iter().map(here).collect();
        // Whatever is out by now, here it is 0.2.0.
        let out = files[files::CASK].split("version \"").nth(1).unwrap();
        let out = out.split('"').next().unwrap().to_owned();
        for text in files.values_mut() {
            *text = text.replace(&out, "0.2.0");
        }
        let cask = files::without_notes(&files[files::CASK]);
        files.extend([here("packaging/arch/lamhix.install")]);
        files.insert("Cargo.toml".into(), "version = \"0.2.0\"\n".into());
        let lock = "\n[[package]]\nname = \"lamhix\"\nversion = \"0.2.0\"\n";
        files.insert("Cargo.lock".into(), lock.into());
        let changelog = "# New\n\n## Next\n\n- Faster\n\n## 0.2.0\n\n- Old\n";
        files.insert("CHANGELOG.md".into(), changelog.into());
        fake.put(&format!("{REPO} main"), files);
        fake.put(
            &format!("{TAP} main"),
            [("Casks/lamhix.rb".into(), cask)].into(),
        );
        let old = [(format!("{WINGET_FOLDER}/0.2.0/x"), String::new())];
        fake.put(&format!("{WINGET} main"), old.into());
        fake.put("me/winget-pkgs master", BTreeMap::new());
        fake.releases
            .borrow_mut()
            .insert("v0.2.0".into(), (false, true));
        fake.yes.set(true);
        fake
    }

    fn put(&self, name: &str, files: BTreeMap<String, String>) {
        self.commits.borrow_mut().push(files);
        let commit = self.commits.borrow().len() - 1;
        self.refs.borrow_mut().insert(name.into(), commit);
    }

    fn files(&self, name: &str) -> BTreeMap<String, String> {
        self.commits.borrow()[self.refs.borrow()[name]].clone()
    }

    fn did(&self, what: &str) -> usize {
        let log = self.log.borrow();
        log.iter().filter(|line| line.contains(what)).count()
    }

    /// Everything that changes something at GitHub.
    fn changes(&self) -> usize {
        self.did("-X") + self.did("pr create") + self.did("pr merge") + self.did("release edit")
    }

    fn api(&self, method: &str, path: &str, body: &str) -> anyhow::Result<String> {
        let body: Value = serde_json::from_str(body).unwrap_or_default();
        if path == "user" {
            return Ok("me\n".into());
        }
        let parts: Vec<&str> = path
            .strip_prefix("repos/")
            .unwrap()
            .splitn(4, '/')
            .collect();
        let (repo, rest) = (format!("{}/{}", parts[0], parts[1]), parts[2..].join("/"));
        let missing = || anyhow::anyhow!("gh: Not Found (HTTP 404)");
        let refs = || self.refs.borrow().clone();
        Ok(match (method, rest.as_str()) {
            ("GET", "") => json!({}).to_string(),
            ("GET", "releases/latest") => {
                let releases = self.releases.borrow();
                let latest = releases.iter().rfind(|(_, (draft, _))| !draft).unwrap();
                json!({ "tag_name": latest.0 }).to_string()
            }
            ("GET", rest) if rest.starts_with("contents/") => {
                let path = &rest["contents/".len()..];
                let files = self.files(&format!("{repo} main"));
                if let Some(text) = files.get(path) {
                    return Ok(text.clone());
                }
                let inside: Vec<Value> = files
                    .keys()
                    .filter_map(|name| name.strip_prefix(path)?.split('/').nth(1))
                    .map(|name| json!({ "name": name }))
                    .collect();
                if inside.is_empty() {
                    return Err(missing());
                }
                Value::from(inside).to_string()
            }
            ("GET", rest) if rest.starts_with("git/ref/") => {
                let name = rest.rsplit('/').next().unwrap();
                let commit = *refs().get(&format!("{repo} {name}")).ok_or_else(missing)?;
                json!({ "object": { "sha": commit.to_string() } }).to_string()
            }
            ("GET", rest) if rest.starts_with("git/commits/") => {
                json!({ "tree": { "sha": rest.rsplit('/').next() } }).to_string()
            }
            ("GET", rest) if rest.starts_with("commits/") => {
                let name = rest.rsplit('/').next().unwrap();
                refs()
                    .get(&format!("{repo} {name}"))
                    .ok_or_else(missing)?
                    .to_string()
            }
            ("POST", "git/trees") => {
                let base: usize = text(&body["base_tree"])?.parse()?;
                let mut files = self.commits.borrow()[base].clone();
                for file in body["tree"].as_array().unwrap() {
                    files.insert(text(&file["path"])?.into(), text(&file["content"])?.into());
                }
                self.commits.borrow_mut().push(files);
                json!({ "sha": (self.commits.borrow().len() - 1).to_string() }).to_string()
            }
            ("POST", "git/commits") => {
                assert_eq!(body["author"]["email"], "me@example.org");
                json!({ "sha": body["tree"] }).to_string()
            }
            ("POST", "git/refs") => {
                let name = text(&body["ref"])?.rsplit('/').next().unwrap();
                let commit = text(&body["sha"])?.parse()?;
                self.refs
                    .borrow_mut()
                    .insert(format!("{repo} {name}"), commit);
                "{}".into()
            }
            ("PATCH", rest) => {
                let name = rest.rsplit('/').next().unwrap();
                let commit = text(&body["sha"])?.parse()?;
                self.refs
                    .borrow_mut()
                    .insert(format!("{repo} {name}"), commit);
                "{}".into()
            }
            ("POST", "merge-upstream") => "{}".into(),
            ("GET", rest) if rest.starts_with("actions/runs?") => {
                let end = self.ends.borrow_mut().pop().unwrap_or("success");
                let run = json!({
                    "id": 7, "status": "completed", "conclusion": end,
                    "name": if rest.contains("event=push") { "Release" } else { "CI" },
                    "html_url": "https://example.org/run", "run_attempt": 1,
                });
                // The build makes the draft.
                if rest.contains("event=push") && end == "success" {
                    self.releases
                        .borrow_mut()
                        .insert("v0.3.0".into(), (true, false));
                }
                json!({ "workflow_runs": [run] }).to_string()
            }
            ("GET", "actions/runs/7/jobs?per_page=50") => {
                let bad = if self.did("the build is broken") > 0 {
                    "failure"
                } else {
                    "cancelled"
                };
                let jobs = json!([{ "conclusion": "success" }, { "conclusion": bad }]);
                json!({ "jobs": jobs }).to_string()
            }
            ("POST", "actions/runs/7/rerun-failed-jobs") => String::new(),
            other => bail!("no answer for {other:?}"),
        })
    }
}

impl World for Fake {
    fn gh(&self, args: &[&str], input: Option<&str>) -> anyhow::Result<String> {
        self.log.borrow_mut().push(args.join(" "));
        let input = input.unwrap_or_default();
        let after = |name: &str| {
            let at = args.iter().position(|arg| *arg == name).unwrap();
            args[at + 1].to_owned()
        };
        let mut releases = self.releases.borrow_mut();
        Ok(match args {
            ["api", "-X", method, path, ..] => {
                drop(releases);
                self.api(method, path, input)?
            }
            ["api", path, ..] => {
                drop(releases);
                self.api("GET", path, input)?
            }
            ["release", "view", tag, ..] => {
                let Some((draft, signed)) = releases.get(*tag) else {
                    bail!("release not found");
                };
                let name = if *signed { SIGNATURE } else { SUMS };
                let assets = json!([{ "name": name }]);
                json!({ "isDraft": draft, "assets": assets, "url": "https://example.org" })
                    .to_string()
            }
            ["release", "download", tag, ..] => [Os::Linux, Os::MacOs, Os::Windows]
                .into_iter()
                .map(|os| format!("{}  {}\n", "5".repeat(64), asset_name(os, &tag[1..])))
                .collect(),
            ["release", "edit", _, .., "--notes-file", "-"] => {
                *self.notes.borrow_mut() = input.into();
                String::new()
            }
            ["release", "edit", tag, ..] => {
                assert!(args.contains(&"--draft=false"));
                releases.get_mut(*tag).unwrap().0 = false;
                String::new()
            }
            ["pr", "list", ..] => {
                let pulls = self.pulls.borrow();
                let mut pulls = pulls.iter().filter(|pull| pull[0] == after("-R"));
                if args.contains(&"--head") {
                    let head = after("--head");
                    let open = pulls.find(|pull| pull[1] == head && pull[3] == "OPEN");
                    open.map(|pull| pull[1].clone()).unwrap_or_default()
                } else {
                    let pull = |pull: &[String; 4]| json!({ "url": pull[1], "title": pull[2], "state": pull[3] });
                    Value::from(pulls.map(pull).collect::<Vec<_>>()).to_string()
                }
            }
            ["pr", "create", ..] => {
                let pull = [after("-R"), after("-H"), after("-t"), "OPEN".into()];
                self.pulls.borrow_mut().push(pull);
                after("-H")
            }
            ["pr", "merge", branch, ..] => {
                let files = self.files(&format!("{REPO} {branch}"));
                self.put(&format!("{REPO} main"), files);
                let mut pulls = self.pulls.borrow_mut();
                pulls.iter_mut().find(|pull| pull[1] == *branch).unwrap()[3] = "MERGED".into();
                String::new()
            }
            other => bail!("no answer for {other:?}"),
        })
    }

    fn git_config(&self, name: &str) -> anyhow::Result<String> {
        Ok(if name == "user.email" {
            "me@example.org"
        } else {
            "Me"
        }
        .into())
    }

    fn aur(&self, files: &[File], message: Option<&str>) -> anyhow::Result<bool> {
        if *self.aur.borrow() == files {
            return Ok(true);
        }
        if let Some(message) = message {
            self.log.borrow_mut().push(format!("pushed {message}"));
            *self.aur.borrow_mut() = files.into();
        }
        Ok(message.is_some())
    }

    fn has_key(&self) -> bool {
        !self.no_key.get()
    }

    fn sign(&self, version: &str) -> anyhow::Result<()> {
        self.log.borrow_mut().push("sign".into());
        self.releases
            .borrow_mut()
            .get_mut(&name(version))
            .unwrap()
            .1 = true;
        Ok(())
    }

    fn verify(&self, _: &str, _: &str) -> anyhow::Result<()> {
        ensure!(!self.bad_signature.get(), "forged");
        Ok(())
    }

    fn ask(&self, _: &str) -> anyhow::Result<bool> {
        self.log.borrow_mut().push("the question".into());
        Ok(self.yes.get())
    }

    fn say(&self, _: &str) {}

    fn wait(&self, _: u64) {}
}

#[test]
fn a_release_goes_everywhere_and_only_once() {
    let hub = Fake::new();
    release(&hub, "0.3.0").unwrap();

    let main = hub.files(&format!("{REPO} main"));
    assert_eq!(main["Cargo.toml"], "version = \"0.3.0\"\n");
    assert!(main["Cargo.lock"].contains("0.3.0"));
    assert_eq!(*hub.notes.borrow(), "## What's new\n\n- Faster\n");
    assert_eq!(hub.releases.borrow()["v0.3.0"], (false, true));
    // The tag has the version in it, but not yet the sums, which come from the build.
    let tag = hub.files(&format!("{REPO} v0.3.0"));
    assert_eq!(tag["Cargo.toml"], main["Cargo.toml"]);
    assert!(!tag[files::CASK].contains("0.3.0") && main[files::CASK].contains("0.3.0"));
    let tap = hub.files(&format!("{TAP} main"));
    assert!(tap["Casks/lamhix.rb"].starts_with("cask \"lamhix\" do\n  version \"0.3.0\""));
    let sent = hub.files("me/winget-pkgs Lamhix.Lamhix-0.3.0");
    assert_eq!(sent.len(), 3);
    for (path, text) in &sent {
        assert!(path.starts_with("manifests/l/Lamhix/Lamhix/0.3.0/Lamhix.Lamhix"));
        assert!(text.contains("PackageVersion: 0.3.0") && !text.contains("tools/release"));
    }
    let aur = hub.aur.borrow().clone();
    assert_eq!(aur.len(), 3);
    assert!(aur[0].1.contains("\npkgver=0.3.0\n") && aur[1].1.contains("\tpkgver = 0.3.0\n"));
    let title = hub.pulls.borrow().last().unwrap()[2].clone();
    assert_eq!(title, "New version: Lamhix.Lamhix version 0.3.0");

    let before = hub.changes();
    release(&hub, "0.3.0").unwrap();
    check(&hub, "0.3.0").unwrap();
    assert_eq!(hub.changes(), before);
    assert_eq!((hub.did("sign"), hub.did("the question")), (1, 1));
    assert_eq!(hub.did("pushed lamhix-bin 0.3.0"), 1);
}

#[test]
fn nothing_is_published_without_a_yes() {
    let hub = Fake::new();
    hub.yes.set(false);
    release(&hub, "0.3.0").unwrap();
    assert_eq!(hub.releases.borrow()["v0.3.0"], (true, true));
    assert_eq!(hub.did("--draft=false"), 0);
    let main = hub.files(&format!("{REPO} main"));
    assert!(!main[files::CASK].contains("0.3.0"));
    assert!(!hub.files(&format!("{TAP} main"))["Casks/lamhix.rb"].contains("0.3.0"));
    assert_eq!(hub.pulls.borrow().len(), 1);
    assert!(hub.aur.borrow().is_empty());

    // Later, with a yes: it isn't built or signed again.
    hub.yes.set(true);
    release(&hub, "0.3.0").unwrap();
    assert_eq!(hub.did("sign"), 1);
    assert_eq!(hub.releases.borrow()["v0.3.0"], (false, true));
}

#[test]
fn nothing_is_published_with_a_wrong_signature() {
    let hub = Fake::new();
    hub.bad_signature.set(true);
    assert!(release(&hub, "0.3.0").is_err());
    assert_eq!((hub.did("the question"), hub.did("--draft=false")), (0, 0));
}

#[test]
fn what_was_cancelled_starts_again_and_what_failed_stops() {
    let hub = Fake::new();
    *hub.ends.borrow_mut() = vec!["cancelled", "success", "cancelled"];
    release(&hub, "0.3.0").unwrap();
    assert_eq!(hub.did("rerun-failed-jobs"), 2);

    let hub = Fake::new();
    hub.log.borrow_mut().push("the build is broken".into());
    *hub.ends.borrow_mut() = vec!["failure"];
    let err = release(&hub, "0.3.0").unwrap_err().to_string();
    assert!(err.contains("https://example.org/run"), "{err}");
    assert!(!hub.refs.borrow().contains_key(&format!("{REPO} v0.3.0")));
    // The pull request is still open: the next try takes it.
    hub.log.borrow_mut().clear();
    release(&hub, "0.3.0").unwrap();
    assert_eq!(hub.pulls.borrow().len(), 3);
}

#[test]
fn it_stops_before_it_changes_anything() {
    let hub = Fake::new();
    assert!(release(&hub, "0.1.0").is_err());
    hub.no_key.set(true);
    assert!(release(&hub, "0.3.0").is_err());
    hub.no_key.set(false);
    let mut files = hub.files(&format!("{REPO} main"));
    files.insert(
        "CHANGELOG.md".into(),
        "# New\n\n## Next\n\n## 0.2.0\n\n- Old\n".into(),
    );
    hub.put(&format!("{REPO} main"), files);
    assert!(release(&hub, "0.3.0").is_err());
    assert_eq!(hub.changes(), 0);
}
