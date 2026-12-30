mod files;
mod steps;

use std::io::Write as _;
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context as _, ensure};
use files::File;
use steps::AUR;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (version, check) = match args[..] {
        [version] => (version, false),
        [version, "--check"] | ["--check", version] => (version, true),
        _ => ("", false),
    };
    let version = version.trim_start_matches('v');
    if lamhix_core::update::parse_version(version).is_none() {
        eprintln!("usage: cargo run -p release -- 0.3.0 [--check]");
        std::process::exit(2);
    }
    let result = match check {
        true => steps::check(&Real, version),
        false => steps::release(&Real, version),
    };
    if let Err(err) = result {
        eprintln!("\n{err:#}");
        std::process::exit(1);
    }
}

struct Real;

impl steps::World for Real {
    fn gh(&self, args: &[&str], input: Option<&str>) -> anyhow::Result<String> {
        let mut gh = Command::new("gh")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("could not run gh, the GitHub CLI")?;
        let mut stdin = gh.stdin.take().context("gh takes no input")?;
        if let Some(input) = input {
            stdin.write_all(input.as_bytes())?;
        }
        drop(stdin);
        let out = gh.wait_with_output()?;
        ensure!(
            out.status.success(),
            "gh {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
        Ok(String::from_utf8(out.stdout)?)
    }

    fn git_config(&self, name: &str) -> anyhow::Result<String> {
        let out = Command::new("git").args(["config", name]).output()?;
        let value = String::from_utf8(out.stdout)?.trim().to_owned();
        ensure!(!value.is_empty(), "git has no {name}: git config {name} …");
        Ok(value)
    }

    fn aur(&self, files: &[File], message: Option<&str>) -> anyhow::Result<bool> {
        let dir = tempfile::tempdir()?;
        let git = |args: &[&str]| {
            let mut git = Command::new("git");
            git.args(["-c", "core.autocrlf=false"]).args(args);
            git.current_dir(dir.path());
            git
        };
        let from = format!("https://aur.archlinux.org/{AUR}.git");
        let cloned = git(&["clone", "--quiet", &from, "."]).status()?;
        ensure!(cloned.success(), "could not read {from}");
        for (name, text) in files {
            std::fs::write(dir.path().join(name), text)?;
            ensure!(git(&["add", name]).status()?.success(), "git add {name}");
        }
        if git(&["diff", "--cached", "--quiet"]).status()?.success() {
            return Ok(true);
        }
        let Some(message) = message else {
            return Ok(false);
        };
        let name = format!("user.name={}", self.git_config("user.name")?);
        let email = format!("user.email={}", self.git_config("user.email")?);
        let commit = [
            "-c", &name, "-c", &email, "commit", "--quiet", "-m", message,
        ];
        ensure!(git(&commit).status()?.success(), "git commit");
        let to = format!("ssh://aur@aur.archlinux.org/{AUR}.git");
        ensure!(
            git(&["push", "--quiet", &to, "HEAD:master"])
                .status()?
                .success(),
            "The AUR didn't take it. It needs the SSH key of this computer in your account \
             there. Everything else is done: run the same line again when it has it"
        );
        Ok(true)
    }

    fn has_key(&self) -> bool {
        std::env::var_os("LAMHIX_SIGNING_KEY")
            .map(Into::into)
            .or_else(|| Some(dirs::home_dir()?.join(".lamhix-signing/lamhix.key")))
            .is_some_and(|path| path.exists())
    }

    fn sign(&self, version: &str) -> anyhow::Result<()> {
        let status = Command::new(env!("CARGO"))
            .args(["run", "--quiet", "-p", "sign-release", "--", version])
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .status()?;
        ensure!(status.success(), "It isn't signed");
        Ok(())
    }

    fn verify(&self, sums: &str, signature: &str) -> anyhow::Result<()> {
        lamhix_core::update::verify(sums, signature)
    }

    fn ask(&self, question: &str) -> anyhow::Result<bool> {
        print!("\n{question} Type yes: ");
        std::io::stdout().flush()?;
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        Ok(answer.trim().eq_ignore_ascii_case("yes"))
    }

    fn say(&self, text: &str) {
        println!("{text}");
    }

    fn wait(&self, seconds: u64) {
        std::thread::sleep(Duration::from_secs(seconds));
    }
}
