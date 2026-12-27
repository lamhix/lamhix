//! The steps of a release. Each looks first whether it is done already.

use anyhow::{Context as _, ensure};
use lamhix_core::update::{REPO, SIGNATURE, SUMS, is_newer};
use serde_json::{Value, json};

use crate::files::{self, File};

const TAP: &str = "lamhix/homebrew-tap";
pub const AUR: &str = "lamhix-bin";
const WINGET: &str = "microsoft/winget-pkgs";
const WINGET_FOLDER: &str = "manifests/l/Lamhix/Lamhix";

/// What a release needs from outside. The tests have a GitHub of their own.
pub trait World {
    /// Run the GitHub CLI.
    fn gh(&self, args: &[&str], input: Option<&str>) -> anyhow::Result<String>;
    fn git_config(&self, name: &str) -> anyhow::Result<String>;
    /// Whether the package in the AUR has these files. With a message, it gets them.
    fn aur(&self, files: &[File], message: Option<&str>) -> anyhow::Result<bool>;
    /// Whether the key that signs releases is on this computer.
    fn has_key(&self) -> bool;
    /// Sign the drafted release.
    fn sign(&self, version: &str) -> anyhow::Result<()>;
    fn verify(&self, sums: &str, signature: &str) -> anyhow::Result<()>;
    fn ask(&self, question: &str) -> anyhow::Result<bool>;
    fn say(&self, text: &str);
    fn wait(&self, seconds: u64);
}

/// Say what is ready for `version` and what isn't.
pub fn check(world: &dyn World, version: &str) -> anyhow::Result<()> {
    let hub = Hub::new(world)?;
    world.say(&format!("GitHub account: {}", hub.login));
    world.say(match world.has_key() {
        true => "Signing key: on this computer",
        false => "Signing key: NOT on this computer",
    });
    let latest = hub.latest()?;
    world.say(&format!("Newest release: {latest}"));
    let toml = hub.read(REPO, "Cargo.toml")?;
    let now = files::version(&toml)?;
    let changelog = hub.read(REPO, "CHANGELOG.md")?;
    if hub.tag(version)?.is_none() {
        ensure!(is_newer(version, &latest), "{version} is not newer");
        if now != version {
            files::set_version(&toml, version)?;
            files::set_lock(&hub.read(REPO, "Cargo.lock")?, now, version)?;
        }
        let new = files::take_next(&changelog, version)?;
        world.say(&format!(
            "Not started yet. Its notes:\n\n{}",
            notes(&new, version)?
        ));
    } else {
        world.say(&match hub.release(version)? {
            None => format!("v{version} is there, its files aren't yet"),
            Some(release) if release.draft && release.signed => "Drafted and signed".into(),
            Some(release) if release.draft => "Drafted, not signed".into(),
            Some(_) => "Published".into(),
        });
    }
    // With the sums of the newest one: only to see that the files still fit.
    let sums = hub.asset(&latest, SUMS)?;
    let waiting = hub.packages(&latest, &sums)?.len();
    world.say(&format!(
        "Files for package managers that {latest} would change: {waiting}"
    ));
    let cask = files::without_notes(&hub.read(REPO, files::CASK)?);
    world.say(match hub.read(TAP, "Casks/lamhix.rb")? == cask {
        true => "Homebrew: up to date",
        false => "Homebrew: not up to date",
    });
    world.say(&match hub.winget(&latest)? {
        Winget::There => format!("winget: has {latest}"),
        Winget::Sent(url, state) => format!("winget: {latest} is {state}, {url}"),
        Winget::Missing { .. } => format!("winget: {latest} was not sent"),
    });
    world.say(match world.aur(&hub.arch()?, None)? {
        true => "AUR: up to date",
        false => "AUR: not up to date",
    });
    world.say("\nNothing was changed.");
    Ok(())
}

/// Make the release `version`, or go on with it.
pub fn release(world: &dyn World, version: &str) -> anyhow::Result<()> {
    let hub = Hub::new(world)?;
    let latest = hub.latest()?;
    let tag = hub.tag(version)?;
    ensure!(
        latest == version || is_newer(version, &latest),
        "{version} is older than {latest}, which is out"
    );
    let done = hub.release(version)?;
    if !done.as_ref().is_some_and(|it| it.signed || !it.draft) {
        // Better now than after an hour of building.
        ensure!(
            world.has_key(),
            "The key that signs releases is not on this computer (docs/development.md)"
        );
    }

    let tag = match tag {
        Some(tag) => tag,
        None => hub.start(version)?,
    };
    let release = match done {
        Some(release) => release,
        None => {
            world.say("GitHub builds the files for Linux, macOS and Windows.");
            hub.wait_for("push", &tag, Some("Release"))?;
            hub.release(version)?
                .context("GitHub built it but made no draft")?
        }
    };
    if release.draft {
        if !release.signed {
            world.sign(version)?;
        }
        let (sums, signature) = (hub.asset(version, SUMS)?, hub.asset(version, SIGNATURE)?);
        world
            .verify(&sums, &signature)
            .context("The signature doesn't fit. Nothing was published")?;
        let notes = notes(&hub.read(REPO, "CHANGELOG.md")?, version)?;
        hub.gh_with(
            &[
                "release",
                "edit",
                &name(version),
                "-R",
                REPO,
                "--notes-file",
                "-",
            ],
            &notes,
        )?;
        world.say(&format!(
            "\nLamhix {version} is built, signed and has its notes. Look at it and try the files:\n{}",
            release.url
        ));
        let question = "Publish it? Everybody gets it as an update, and it goes to Homebrew, winget and \
            the AUR.";
        if !world.ask(question)? {
            world.say("Nothing was published. Run the same line again to go on.");
            return Ok(());
        }
        hub.gh(&[
            "release",
            "edit",
            &name(version),
            "-R",
            REPO,
            "--draft=false",
            "--latest",
        ])?;
        world.say("Published.");
    }
    hub.send_packages(version)?;
    world.say(&format!("\nLamhix {version} is out."));
    Ok(())
}

fn name(version: &str) -> String {
    format!("v{version}")
}

fn notes(changelog: &str, version: &str) -> anyhow::Result<String> {
    let text = files::section(changelog, version)
        .with_context(|| format!("CHANGELOG.md has nothing under {version}"))?;
    Ok(format!("## What's new\n\n{text}\n"))
}

struct Release {
    draft: bool,
    signed: bool,
    url: String,
}

enum Winget {
    There,
    /// The address of the pull request, and "open", "merged" or "closed".
    Sent(String, String),
    /// Whether it knows no Lamhix at all yet.
    Missing {
        new: bool,
    },
}

struct Hub<'a> {
    world: &'a dyn World,
    login: String,
    author: Value,
}

impl<'a> Hub<'a> {
    fn new(world: &'a dyn World) -> anyhow::Result<Self> {
        let login = world.gh(&["api", "user", "--jq", ".login"], None)?;
        Ok(Self {
            world,
            login: login.trim().into(),
            author: json!({
                "name": world.git_config("user.name")?,
                "email": world.git_config("user.email")?,
            }),
        })
    }

    fn gh(&self, args: &[&str]) -> anyhow::Result<String> {
        Ok(self.world.gh(args, None)?.trim().into())
    }

    fn gh_with(&self, args: &[&str], input: &str) -> anyhow::Result<String> {
        Ok(self.world.gh(args, Some(input))?.trim().into())
    }

    fn get(&self, path: &str) -> anyhow::Result<Value> {
        Ok(serde_json::from_str(&self.gh(&["api", path])?)?)
    }

    fn send(&self, method: &str, path: &str, body: &Value) -> anyhow::Result<Value> {
        let args = ["api", "-X", method, path, "--input", "-"];
        Ok(serde_json::from_str(
            &self.gh_with(&args, &body.to_string())?,
        )?)
    }

    /// A file on the main branch.
    fn read(&self, repo: &str, path: &str) -> anyhow::Result<String> {
        let path = format!("repos/{repo}/contents/{path}");
        self.world.gh(
            &["api", &path, "-H", "Accept: application/vnd.github.raw"],
            None,
        )
    }

    /// The version of the newest release that is published.
    fn latest(&self) -> anyhow::Result<String> {
        let latest = self.get(&format!("repos/{REPO}/releases/latest"))?;
        Ok(text(&latest["tag_name"])?.trim_start_matches('v').into())
    }

    /// The commit a version is made from.
    fn tag(&self, version: &str) -> anyhow::Result<Option<String>> {
        let name = name(version);
        let Some(_) = found(self.get(&format!("repos/{REPO}/git/ref/tags/{name}")))? else {
            return Ok(None);
        };
        // Not what the tag points to: that can be the tag's own text.
        self.head(REPO, &name).map(Some)
    }

    fn head(&self, repo: &str, name: &str) -> anyhow::Result<String> {
        self.gh(&[
            "api",
            &format!("repos/{repo}/commits/{name}"),
            "--jq",
            ".sha",
        ])
    }

    fn release(&self, version: &str) -> anyhow::Result<Option<Release>> {
        let fields = "isDraft,assets,url";
        let about = self.gh(&[
            "release",
            "view",
            &name(version),
            "-R",
            REPO,
            "--json",
            fields,
        ]);
        let Some(about) = found(about)? else {
            return Ok(None);
        };
        let about: Value = serde_json::from_str(&about)?;
        let assets = about["assets"].as_array().context("no list of files")?;
        Ok(Some(Release {
            draft: about["isDraft"] == true,
            signed: assets.iter().any(|asset| asset["name"] == SIGNATURE),
            url: text(&about["url"])?.into(),
        }))
    }

    /// What is in a small file of a release.
    fn asset(&self, version: &str, file: &str) -> anyhow::Result<String> {
        let name = name(version);
        self.world.gh(
            &[
                "release", "download", &name, "-R", REPO, "-p", file, "-O", "-",
            ],
            None,
        )
    }

    /// A commit on top of `branch` with `files` in it. No branch has it yet.
    fn commit(
        &self,
        repo: &str,
        branch: &str,
        files: &[File],
        message: &str,
    ) -> anyhow::Result<String> {
        let parent = self.head(repo, branch)?;
        let before = self.get(&format!("repos/{repo}/git/commits/{parent}"))?;
        let tree: Vec<Value> = files
            .iter()
            .map(|(path, text)| {
                json!({ "path": path, "mode": "100644", "type": "blob", "content": text })
            })
            .collect();
        let tree = self.send(
            "POST",
            &format!("repos/{repo}/git/trees"),
            &json!({ "base_tree": before["tree"]["sha"], "tree": tree }),
        )?;
        let commit = self.send(
            "POST",
            &format!("repos/{repo}/git/commits"),
            &json!({
                "message": message,
                "tree": tree["sha"],
                "parents": [parent],
                "author": self.author,
                "committer": self.author,
            }),
        )?;
        Ok(text(&commit["sha"])?.into())
    }

    /// Make a branch of `commit`, or put one that is left from an earlier try there.
    fn branch(&self, repo: &str, name: &str, commit: &str) -> anyhow::Result<()> {
        let path = format!("repos/{repo}/git/refs/heads/{name}");
        let there = found(self.get(&format!("repos/{repo}/git/ref/heads/{name}")))?;
        match there {
            Some(_) => self.send("PATCH", &path, &json!({ "sha": commit, "force": true }))?,
            None => self.send(
                "POST",
                &format!("repos/{repo}/git/refs"),
                &json!({ "ref": format!("refs/heads/{name}"), "sha": commit }),
            )?,
        };
        Ok(())
    }

    /// Change `files` of Lamhix in a pull request, wait for its checks and merge it.
    fn change(&self, branch: &str, files: &[File], title: &str, body: &str) -> anyhow::Result<()> {
        let list = [
            "pr", "list", "-R", REPO, "--head", branch, "--state", "open",
        ];
        let open = self.gh(&[&list[..], &["--json", "url", "--jq", ".[0].url"]].concat())?;
        let url = if open.is_empty() {
            let commit = self.commit(REPO, "main", files, title)?;
            self.branch(REPO, branch, &commit)?;
            let args = [
                "pr", "create", "-R", REPO, "-H", branch, "-B", "main", "-t", title,
            ];
            self.gh_with(&[&args[..], &["--body-file", "-"]].concat(), body)?
        } else {
            open
        };
        self.world.say(&format!("{url} waits for its checks."));
        let commit = self.head(REPO, branch)?;
        self.wait_for("pull_request", &commit, None)?;
        let merge = [
            "pr",
            "merge",
            &url,
            "--rebase",
            "--delete-branch",
            "--match-head-commit",
        ];
        self.gh(&[&merge[..], &[&commit]].concat())?;
        Ok(())
    }

    /// Wait until what GitHub runs for `commit` is through. macOS is sometimes cancelled
    /// there because no computer is free: that is started again.
    fn wait_for(&self, event: &str, commit: &str, name: Option<&str>) -> anyhow::Result<()> {
        const EVERY: u64 = 30;
        let path = format!("repos/{REPO}/actions/runs?event={event}&head_sha={commit}&per_page=50");
        let (mut empty, mut errors, mut said) = (0, 0, String::new());
        // The runs of one push don't all begin in the same second.
        self.world.wait(EVERY);
        loop {
            let runs = match self.get(&path) {
                Ok(runs) => runs,
                // The internet may be away for a while.
                Err(err) if errors == 10 => return Err(err),
                Err(_) => {
                    errors += 1;
                    self.world.wait(EVERY);
                    continue;
                }
            };
            errors = 0;
            let runs: Vec<&Value> = runs["workflow_runs"]
                .as_array()
                .context("no list of runs")?
                .iter()
                .filter(|run| name.is_none_or(|name| run["name"] == name))
                .collect();
            if runs.is_empty() {
                empty += 1;
                ensure!(empty < 10, "GitHub started nothing for {commit}");
            }
            let mut open = Vec::new();
            for run in &runs {
                let name = text(&run["name"])?;
                if run["status"] != "completed" {
                    open.push(format!(
                        "{name}: {}",
                        text(&run["status"])?.replace('_', " ")
                    ));
                } else if run["conclusion"] != "success" && run["conclusion"] != "skipped" {
                    self.again(run)?;
                    open.push(format!("{name}: started again"));
                }
            }
            if open.is_empty() && !runs.is_empty() {
                return Ok(());
            }
            let now = open.join(", ");
            if now != said && !now.is_empty() {
                self.world.say(&format!("  {now}"));
            }
            said = now;
            self.world.wait(EVERY);
        }
    }

    /// Start the jobs of a run again that were cancelled, if none of them failed.
    fn again(&self, run: &Value) -> anyhow::Result<()> {
        let (id, url) = (&run["id"], text(&run["html_url"])?);
        let jobs = self.get(&format!("repos/{REPO}/actions/runs/{id}/jobs?per_page=50"))?;
        let jobs = jobs["jobs"].as_array().context("no list of jobs")?;
        let cancelled = |job: &Value| job["conclusion"] == "cancelled";
        let fine = |job: &Value| job["conclusion"] == "success" || job["conclusion"] == "skipped";
        let only_cancelled =
            jobs.iter().any(cancelled) && jobs.iter().all(|job| cancelled(job) || fine(job));
        ensure!(
            only_cancelled && run["run_attempt"].as_u64().unwrap_or(1) < 5,
            "It failed: {url}\nIf the reason is not in Lamhix, press \"Re-run failed jobs\" \
             there and run the same line here again. If it is, docs/development.md says how to \
             go on"
        );
        let path = format!("repos/{REPO}/actions/runs/{id}/rerun-failed-jobs");
        self.gh(&["api", "-X", "POST", &path])?;
        Ok(())
    }

    /// Put the version into the files and tag it, which makes GitHub build. The commit.
    fn start(&self, version: &str) -> anyhow::Result<String> {
        let toml = self.read(REPO, "Cargo.toml")?;
        let now = files::version(&toml)?;
        let changelog = self.read(REPO, "CHANGELOG.md")?;
        let new = files::take_next(&changelog, version)?;
        if now != version || new != changelog {
            let mut change = vec![("CHANGELOG.md".into(), new)];
            if now != version {
                let lock = files::set_lock(&self.read(REPO, "Cargo.lock")?, now, version)?;
                change.push(("Cargo.lock".into(), lock));
                change.push(("Cargo.toml".into(), files::set_version(&toml, version)?));
            }
            let title = format!("Lamhix {version}");
            self.change(
                &format!("release-{version}"),
                &change,
                &title,
                "The next release.",
            )?;
        }
        let commit = self.head(REPO, "main")?;
        let tag = json!({ "ref": format!("refs/tags/{}", name(version)), "sha": commit });
        self.send("POST", &format!("repos/{REPO}/git/refs"), &tag)?;
        Ok(commit)
    }

    /// The files for package managers that a release changes.
    fn packages(&self, version: &str, sums: &str) -> anyhow::Result<Vec<File>> {
        let mut changed = Vec::new();
        for path in files::PACKAGES {
            let text = self.read(REPO, path)?;
            let new = files::set_package(path, &text, version, sums)?;
            if new != text {
                changed.push((path.into(), new));
            }
        }
        Ok(changed)
    }

    /// Give a published release to Homebrew, winget and the AUR.
    fn send_packages(&self, version: &str) -> anyhow::Result<()> {
        let sums = self.asset(version, SUMS)?;
        let changed = self.packages(version, &sums)?;
        if !changed.is_empty() {
            let title = format!("Give the packages the sums of {version}");
            let body = "The checks install it with winget and Homebrew.";
            self.change(&format!("packages-{version}"), &changed, &title, body)?;
        }

        let cask = files::without_notes(&self.read(REPO, files::CASK)?);
        if self.read(TAP, "Casks/lamhix.rb")? != cask {
            let cask = [("Casks/lamhix.rb".into(), cask)];
            let commit = self.commit(TAP, "main", &cask, &format!("Lamhix {version}"))?;
            let path = format!("repos/{TAP}/git/refs/heads/main");
            self.send("PATCH", &path, &json!({ "sha": commit, "force": false }))?;
        }
        self.world.say("Homebrew has it.");

        match self.winget(version)? {
            Winget::There => self.world.say("winget has it."),
            Winget::Sent(url, state) => self.world.say(&format!("winget: {state}, {url}")),
            Winget::Missing { new } => {
                let url = self.send_winget(version, new)?;
                self.world.say(&format!(
                    "Sent to winget. Somebody there looks at it, and may ask something:\n{url}"
                ));
            }
        }

        // Last, as it needs more than an account at GitHub.
        self.world
            .aur(&self.arch()?, Some(&format!("{AUR} {version}")))?;
        self.world.say("The AUR has it.");
        Ok(())
    }

    /// The files of the package for Arch, under the names they have there.
    fn arch(&self) -> anyhow::Result<Vec<File>> {
        ["PKGBUILD", ".SRCINFO", "lamhix.install"]
            .into_iter()
            .map(|name| {
                let text = self.read(REPO, &format!("packaging/arch/{name}"))?;
                Ok((name.into(), text))
            })
            .collect()
    }

    fn winget(&self, version: &str) -> anyhow::Result<Winget> {
        let there = found(self.get(&format!("repos/{WINGET}/contents/{WINGET_FOLDER}")))?;
        let there = there.and_then(|list| list.as_array().cloned());
        if there
            .iter()
            .flatten()
            .any(|folder| folder["name"] == version)
        {
            return Ok(Winget::There);
        }
        let list = [
            "pr", "list", "-R", WINGET, "--author", "@me", "--state", "all",
        ];
        let search = [
            "--search",
            "Lamhix.Lamhix in:title",
            "--json",
            "url,state,title",
        ];
        let sent: Value = serde_json::from_str(&self.gh(&[&list[..], &search].concat())?)?;
        let end = format!(" {version}");
        for pull in sent.as_array().into_iter().flatten() {
            if text(&pull["title"])?.ends_with(&end) {
                let state = text(&pull["state"])?.to_lowercase();
                return Ok(Winget::Sent(text(&pull["url"])?.into(), state));
            }
        }
        Ok(Winget::Missing {
            new: there.is_none(),
        })
    }

    fn send_winget(&self, version: &str, new: bool) -> anyhow::Result<String> {
        let mut manifest = Vec::new();
        for path in files::PACKAGES {
            if let Some(file) = path.strip_prefix("packaging/winget/") {
                let text = files::without_notes(&self.read(REPO, path)?);
                manifest.push((format!("{WINGET_FOLDER}/{version}/{file}"), text));
            }
        }
        let fork = format!("{}/winget-pkgs", self.login);
        if found(self.get(&format!("repos/{fork}")))?.is_none() {
            self.gh(&[
                "repo",
                "fork",
                WINGET,
                "--clone=false",
                "--default-branch-only",
            ])?;
            for _ in 0..20 {
                self.world.wait(3);
                if self.head(&fork, "master").is_ok() {
                    break;
                }
            }
        }
        let branch = json!({ "branch": "master" });
        self.send("POST", &format!("repos/{fork}/merge-upstream"), &branch)?;

        let what = if new { "New package" } else { "New version" };
        let title = format!("{what}: Lamhix.Lamhix version {version}");
        let commit = self.commit(&fork, "master", &manifest, &title)?;
        let branch = format!("Lamhix.Lamhix-{version}");
        self.branch(&fork, &branch, &commit)?;
        let head = format!("{}:{branch}", self.login);
        let body = include_str!("winget.md").replace("VERSION", version);
        self.gh_with(
            &[
                "pr",
                "create",
                "-R",
                WINGET,
                "-H",
                &head,
                "-B",
                "master",
                "-t",
                &title,
                "--body-file",
                "-",
            ],
            &body,
        )
    }
}

fn text(value: &Value) -> anyhow::Result<&str> {
    value
        .as_str()
        .context("GitHub's answer has something missing")
}

/// None when GitHub has no such thing, and an error only for another reason.
fn found<T>(answer: anyhow::Result<T>) -> anyhow::Result<Option<T>> {
    match answer {
        Ok(answer) => Ok(Some(answer)),
        Err(err) => {
            let said = err.to_string();
            if said.contains("HTTP 404") || said.contains("release not found") {
                return Ok(None);
            }
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests;
