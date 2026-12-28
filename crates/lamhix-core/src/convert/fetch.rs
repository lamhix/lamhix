//! FFmpeg for those who don't have it: which file it is for this computer, and taking the
//! program out of it. Jellyfin builds it, with all the coders used here, for each system.

use std::io::Read;
use std::path::Path;

use anyhow::{Context as _, bail};

pub struct Build {
    pub url: String,
    pub sha256: &'static str,
}

const VERSION: &str = "8.1.3-2";
/// The program in the archive.
pub const PROGRAM: &str = if cfg!(windows) {
    "ffmpeg.exe"
} else {
    "ffmpeg"
};

/// The build for this computer; `None` where there is none.
pub fn build() -> Option<Build> {
    let (name, sha256) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => (
            "linux64-gpl.tar.xz",
            "1df84d04c4322902dba81c290508cdf3d89524d210b9fe03154bea6c4e3bfbb6",
        ),
        ("linux", "aarch64") => (
            "linuxarm64-gpl.tar.xz",
            "6522585818059cc886363fb1dee86ac9b8579fec3b914337fb92974ef9eb9884",
        ),
        ("macos", "x86_64") => (
            "mac64-gpl.tar.xz",
            "d394180f1155f84857544a48a99869f5741ccc50c5a1f73d2797429a2b326448",
        ),
        ("macos", "aarch64") => (
            "macarm64-gpl.tar.xz",
            "d898cc819e7c4e9219d6410ddbdaada0838f14bec6ff89e283639915394cb43f",
        ),
        ("windows", "x86_64") => (
            "win64-clang-gpl.zip",
            "b65dd5011a80b5abec08bd559489cf188217238c8e38b5bf553504c974f5694d",
        ),
        ("windows", "aarch64") => (
            "winarm64-clang-gpl.zip",
            "e1e0373cb989440590ce2d124f40988e3165ed338971ae14a97476cd61284785",
        ),
        _ => return None,
    };
    let url = format!(
        "https://github.com/jellyfin/jellyfin-ffmpeg/releases/download/v{VERSION}/\
         jellyfin-ffmpeg_{VERSION}_portable_{name}"
    );
    Some(Build { url, sha256 })
}

/// Take the program out of `archive` and write it to `to`.
pub fn unpack(archive: &Path, to: &Path) -> anyhow::Result<()> {
    let file = std::io::BufReader::new(std::fs::File::open(archive)?);
    let mut out = std::fs::File::create(to)?;
    if archive.extension().is_some_and(|ending| ending == "zip") {
        let mut zip = zip::ZipArchive::new(file)?;
        let mut program = zip.by_name(PROGRAM).context("the program isn't in it")?;
        std::io::copy(&mut program, &mut out)?;
    } else {
        let mut tar = lzma_rust2::XzReader::new(file, true);
        if !untar(&mut tar, PROGRAM, &mut out)? {
            bail!("the program isn't in it");
        }
    }
    out.sync_all()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(to, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Copy the file called `name` out of a tar archive, whatever folder it is in there.
fn untar(tar: &mut impl Read, name: &str, out: &mut impl std::io::Write) -> anyhow::Result<bool> {
    let mut head = [0; 512];
    loop {
        tar.read_exact(&mut head)
            .context("the archive ends early")?;
        if head.iter().all(|byte| *byte == 0) {
            return Ok(false);
        }
        let text = |from: usize, to: usize| {
            let field = &head[from..to];
            let end = field
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(field.len());
            String::from_utf8_lossy(&field[..end]).trim().to_string()
        };
        let size = u64::from_str_radix(&text(124, 136), 8).context("not a tar archive")?;
        let is_file = matches!(head[156], b'0' | 0);
        let path = text(0, 100);
        let mut content = tar.by_ref().take(size);
        if is_file && path.rsplit('/').next() == Some(name) {
            let copied = std::io::copy(&mut content, out)?;
            anyhow::ensure!(copied == size, "the archive ends early");
            return Ok(true);
        }
        let rest = size.next_multiple_of(512);
        let skipped = std::io::copy(&mut tar.take(rest), &mut std::io::sink())?;
        anyhow::ensure!(skipped == rest, "the archive ends early");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn entry(name: &str, kind: u8, content: &[u8]) -> Vec<u8> {
        let mut head = [0u8; 512];
        head[..name.len()].copy_from_slice(name.as_bytes());
        head[124..135].copy_from_slice(format!("{:011o}", content.len()).as_bytes());
        head[156] = kind;
        let mut entry = [&head[..], content].concat();
        entry.resize(entry.len().next_multiple_of(512), 0);
        entry
    }

    #[test]
    fn the_program_comes_out_of_the_archive() {
        let dir = tempfile::tempdir().unwrap();
        let tar = [
            entry("tools/", b'5', b""),
            entry("tools/ffprobe", b'0', &[1; 700]),
            entry(&format!("tools/{PROGRAM}"), b'0', b"the program"),
            vec![0; 1024],
        ];
        let archive = dir.path().join("a.tar.xz");
        let options = lzma_rust2::XzOptions::with_preset(1);
        let file = std::fs::File::create(&archive).unwrap();
        let mut writer = lzma_rust2::XzWriter::new(file, options).unwrap();
        writer.write_all(&tar.concat()).unwrap();
        writer.finish().unwrap();
        let to = dir.path().join("program");
        unpack(&archive, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"the program");

        let archive = dir.path().join("a.zip");
        let mut writer = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        writer
            .start_file(PROGRAM, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"zipped").unwrap();
        writer.finish().unwrap();
        unpack(&archive, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"zipped");

        let mut cut = &tar.concat()[..900];
        assert!(untar(&mut cut, PROGRAM, &mut Vec::new()).is_err());
        let mut none = &vec![0u8; 1024][..];
        assert!(!untar(&mut none, PROGRAM, &mut Vec::new()).unwrap());
    }

    #[test]
    fn there_is_one_for_this_computer() {
        let build = build().unwrap();
        assert!(build.url.contains("/v8.1.3-2/") && build.sha256.len() == 64);
    }
}
