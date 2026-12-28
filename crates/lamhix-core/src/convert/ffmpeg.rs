//! What FFmpeg is told, and what it says: it does video, sound and the newer kinds of
//! pictures. Where it comes from is the app's business.

use std::ffi::OsString;
use std::path::Path;

use super::{Job, Kind, Target, ending, kind};

/// What is in a file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct About {
    pub seconds: Option<f64>,
    pub picture: Option<Moving>,
    /// How the sound is stored.
    pub sound: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Moving {
    pub codec: String,
    /// How its points are stored: old players know only one way.
    pub pixels: String,
    pub width: u32,
    pub height: u32,
    pub per_second: f64,
}

/// What to say to be told about `source`. It ends with an error, for nothing is made.
pub fn ask_about(source: &Path) -> Vec<OsString> {
    vec!["-hide_banner".into(), "-i".into(), source.into()]
}

pub fn about(told: &str) -> About {
    let mut about = About::default();
    for line in told.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("Duration: ") {
            about.seconds = rest.split(',').next().and_then(seconds);
        }
        let Some((_, stream)) = line.split_once("Stream #") else {
            continue;
        };
        if let Some((_, sound)) = stream.split_once("Audio: ") {
            about.sound.get_or_insert_with(|| word(sound));
        }
        let Some((_, video)) = stream.split_once("Video: ") else {
            continue;
        };
        // The cover of an album is a video of one picture.
        if about.picture.is_none() && !video.contains("(attached pic)") {
            about.picture = moving(video);
        }
    }
    about
}

fn word(text: &str) -> String {
    let end = text.find([' ', ',', '(']).unwrap_or(text.len());
    text[..end].to_string()
}

fn seconds(time: &str) -> Option<f64> {
    let parts = time.trim().split(':');
    parts
        .map(|part| part.parse::<f64>().ok())
        .try_fold(0., |sum, part| Some(sum * 60. + part?))
}

/// "h264 (High), yuv420p(tv, bt709), 1920x1080 [SAR 1:1], 30 fps, 30 tbr".
fn moving(video: &str) -> Option<Moving> {
    // Commas in brackets don't part anything.
    let mut parts = vec![String::new()];
    let mut depth = 0;
    for c in video.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(String::new());
                continue;
            }
            _ => {}
        }
        parts.last_mut()?.push(c);
    }
    let size = parts.iter().find_map(|part| {
        let (width, height) = part.trim().split(' ').next()?.split_once('x')?;
        Some((width.parse().ok()?, height.parse().ok()?))
    })?;
    let per_second = parts.iter().find_map(|part| {
        let number = part.trim().strip_suffix(" fps")?;
        number.parse::<f64>().ok()
    });
    Some(Moving {
        codec: word(video),
        pixels: word(parts.get(1).map_or("", |part| part.trim())),
        width: size.0,
        height: size.1,
        per_second: per_second.unwrap_or(30.),
    })
}

/// How far it is, from 0 to 1, by a line of `-progress`.
pub fn progress(line: &str, seconds: f64) -> Option<f32> {
    let done = line.trim().strip_prefix("out_time_us=")?;
    let done = done.parse::<f64>().ok()? / 1e6;
    (seconds > 0.).then(|| (done / seconds).clamp(0., 1.) as f32)
}

/// What this can't be done without, for an FFmpeg that somebody else built.
pub fn needed(job: &Job) -> &'static [&'static str] {
    let source = &job.sources[0];
    match &*job.wish.target.ending(source) {
        _ if job.wish.target == Target::NoDetails => &[],
        "mp4" | "mov" => &["libx264"],
        "webm" => &["libvpx-vp9", "libopus"],
        "mp3" => &["libmp3lame"],
        "ogg" => &["libvorbis"],
        "opus" => &["libopus"],
        "webp" => &["libwebp"],
        "avif" => &["libsvtav1"],
        _ => &[],
    }
}

/// Whether the FFmpeg that says this about itself can do `job`: `version` is what it answers
/// to `-version`, `encoders` to `-encoders`.
pub fn can_do(job: &Job, version: &str, encoders: &str) -> bool {
    let has = |name: &&str| encoders.split_whitespace().any(|word| word == *name);
    // Photos of iPhones are stored as many tiles, which older ones don't put together.
    let photo = ["heic", "heif"].contains(&&*ending(&job.sources[0]));
    needed(job).iter().all(has) && (!photo || since(version, (8, 1)))
}

/// "ffmpeg version n8.1.3-2-gabc Copyright…" is at least 8.1. One built from the newest
/// source has a date or a commit instead: that is taken for older.
fn since(version: &str, wanted: (u32, u32)) -> bool {
    let word = version.strip_prefix("ffmpeg version ").unwrap_or_default();
    let word = word.trim_start_matches('n');
    let mut numbers = word
        .split(|c: char| !c.is_ascii_digit())
        .map(|number| number.parse().unwrap_or(0));
    let found = (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0));
    found >= wanted && found.0 < 1000
}

/// The most that is tried to get under a size.
pub const TRIES: u32 = 5;

/// What to say for `job`, with `copy` to write to. `less`: 1 at first, and smaller each time
/// the copy came out larger than was asked for.
pub fn say(job: &Job, about: &About, copy: &Path, less: f64) -> Result<Vec<OsString>, String> {
    let source = &job.sources[0];
    let ending = job.wish.target.ending(source);
    let mut all: Vec<OsString> = ["-hide_banner", "-nostdin", "-y", "-loglevel", "error"]
        .map(OsString::from)
        .to_vec();
    all.extend(["-progress", "pipe:1", "-nostats", "-i"].map(OsString::from));
    all.push(source.into());
    let still = kind(source) == Some(Kind::Picture)
        && !(super::ending(source) == "gif" && ["mp4", "webm", "webp", "gif"].contains(&&*ending));
    let how = if job.wish.target == Target::NoDetails {
        words("-map 0:v -map 0:a? -c copy -map_metadata -1 -movflags +faststart")
    } else if still {
        picture(&ending, job, about, less)
    } else {
        match &*ending {
            "gif" => gif(job, about, less),
            "webp" => words(&format!(
                "-c:v libwebp_anim -quality {} -loop 0",
                (75. * less).round().max(10.)
            )),
            "mp4" | "mov" | "mkv" | "webm" => video(&ending, job, about, less)?,
            _ => sound(&ending, job, about, less)?,
        }
    };
    all.extend(how);
    all.push(copy.into());
    Ok(all)
}

fn words(text: &str) -> Vec<OsString> {
    text.split(' ').map(OsString::from).collect()
}

/// Bits for each second so that the copy stays under the limit, with some for the file itself.
fn rate(job: &Job, about: &About, less: f64) -> Result<Option<f64>, String> {
    let Some(limit) = job.wish.limit else {
        return Ok(None);
    };
    let seconds = about.seconds.filter(|seconds| *seconds > 0.);
    let seconds = seconds.ok_or("It doesn't say how long it is, so it can't be made to fit.")?;
    Ok(Some(limit as f64 * 8. * 0.96 / seconds * less))
}

fn video(ending: &str, job: &Job, about: &About, less: f64) -> Result<Vec<OsString>, String> {
    let moving = about.picture.as_ref().ok_or("There is no picture in it.")?;
    let rate = rate(job, about, less)?;
    let smaller = job.wish.target == Target::Smaller;
    let has = |list: &[&str]| {
        about
            .sound
            .as_ref()
            .is_none_or(|own| list.contains(&&**own))
    };
    let mut all = words("-map 0:v:0 -map 0:a:0?");
    if rate.is_none() && !smaller {
        // Only another box around the same film: done at once, and nothing is lost.
        let plays = moving.codec == "h264" && moving.pixels.trim_end_matches('j') == "yuv420p";
        let same = match ending {
            "mkv" => true,
            "mp4" => {
                (plays || moving.pixels == "yuvj420p" && moving.codec == "h264")
                    && has(&["aac", "mp3"])
            }
            "mov" => {
                ["h264", "hevc", "prores", "mpeg4", "mjpeg"].contains(&&*moving.codec)
                    && has(&["aac", "mp3", "alac", "pcm_s16le", "pcm_s16be"])
            }
            _ => ["vp8", "vp9", "av1"].contains(&&*moving.codec) && has(&["opus", "vorbis"]),
        };
        if same {
            all.extend(words("-c copy"));
            if ending == "mkv" {
                all = words("-map 0:v:0 -map 0:a? -map 0:s? -c copy -c:s srt");
            }
            if ending != "mkv" && ending != "webm" {
                all.extend(words("-movflags +faststart"));
            }
            if ending == "mov" && moving.codec == "hevc" {
                all.extend(words("-tag:v hvc1"));
            }
            return Ok(all);
        }
    }
    let sound = match rate {
        Some(rate) if about.sound.is_some() => (rate * 0.15).clamp(32e3, 128e3),
        _ if about.sound.is_none() => 0.,
        _ if smaller => 96e3,
        _ => 160e3,
    };
    let mut height = moving.height;
    let web = ending == "webm";
    if let Some(rate) = rate {
        let left = rate - sound;
        if left < 40e3 {
            return Err("It is too long to be that small.".into());
        }
        // Few bits look better on fewer points.
        let wide = f64::from(moving.width) / f64::from(moving.height.max(1));
        let enough = |high: &u32| {
            let points = f64::from(*high).powi(2) * wide * moving.per_second.min(30.);
            left / points > if web { 0.025 } else { 0.035 }
        };
        let sizes = [2160, 1440, 1080, 720, 540, 480, 360, 240];
        let mut sizes = std::iter::once(height).chain(sizes.into_iter().filter(|h| *h < height));
        let found = sizes.find(enough);
        height = found.unwrap_or(height.min(240));
        let (rate, most, buffer) = (left as u64, (left * 1.2) as u64, (left * 2.) as u64);
        let codec = if web {
            "libvpx-vp9 -row-mt 1 -deadline good -cpu-used 4"
        } else {
            "libx264 -preset medium"
        };
        all.extend(words(&format!(
            "-c:v {codec} -b:v {rate} -maxrate {most} -bufsize {buffer}"
        )));
    } else {
        if smaller {
            // The short side counts for a film that stands.
            height = height.min(1080);
        }
        all.extend(words(&match (web, smaller) {
            (true, false) => {
                "-c:v libvpx-vp9 -crf 32 -b:v 0 -row-mt 1 -deadline good -cpu-used 4".to_string()
            }
            (true, true) => {
                "-c:v libvpx-vp9 -crf 38 -b:v 0 -row-mt 1 -deadline good -cpu-used 4".to_string()
            }
            (false, false) => "-c:v libx264 -preset fast -crf 20".to_string(),
            (false, true) => "-c:v libx264 -preset medium -crf 27".to_string(),
        }));
    }
    // The coders want even sides.
    let scale = if height < moving.height {
        format!("scale=-2:{height}")
    } else {
        "scale=trunc(iw/2)*2:trunc(ih/2)*2".to_string()
    };
    all.extend(words(&format!("-vf {scale} -pix_fmt yuv420p")));
    if about.sound.is_some() {
        let codec = if web { "libopus" } else { "aac" };
        all.extend(words(&format!("-c:a {codec} -b:a {} -ac 2", sound as u64)));
    }
    if ending == "mp4" || ending == "mov" {
        all.extend(words("-movflags +faststart"));
    }
    Ok(all)
}

fn sound(ending: &str, job: &Job, about: &About, less: f64) -> Result<Vec<OsString>, String> {
    let own = about.sound.as_deref();
    let own = own.ok_or("There is no sound in it.")?;
    let rate = rate(job, about, less)?;
    // The first sound only, with the name of the song but not its cover.
    let mut all = words("-vn -map 0:a:0");
    if let Some(rate) = rate {
        if ["wav", "flac"].contains(&ending) {
            return Err("This kind can't be made to fit a size. MP3 can.".into());
        }
        if rate < 16e3 {
            return Err("It is too long to be that small.".into());
        }
        let steps = [
            320, 256, 224, 192, 160, 128, 112, 96, 80, 64, 56, 48, 40, 32, 24, 16,
        ];
        let step = steps
            .into_iter()
            .find(|step| f64::from(step * 1000) <= rate);
        let codec = coder(ending);
        let few = if rate < 48e3 { " -ac 1" } else { "" };
        // Few bits don't reach the highest tones.
        let low = if rate < 32e3 && ending != "opus" {
            " -ar 22050"
        } else {
            ""
        };
        let step = step.unwrap_or(16);
        all.extend(words(&format!("-c:a {codec} -b:a {step}k{few}{low}")));
        return Ok(all);
    }
    let how = match (ending, job.wish.target == Target::Smaller) {
        ("opus", true) => "-c:a libopus -b:a 64k",
        (_, true) => return Ok([all, words(&format!("-c:a {} -b:a 96k", coder(ending)))].concat()),
        ("mp3", _) if own == "mp3" => "-c:a copy",
        ("mp3", _) => "-c:a libmp3lame -q:a 2",
        ("m4a", _) if own == "aac" || own == "alac" => "-c:a copy",
        ("m4a", _) => "-c:a aac -b:a 192k",
        ("wav", _) => "-c:a pcm_s16le",
        ("flac", _) => "-c:a flac",
        ("ogg", _) if own == "vorbis" => "-c:a copy",
        ("ogg", _) => "-c:a libvorbis -q:a 6",
        _ if own == "opus" => "-c:a copy",
        _ => "-c:a libopus -b:a 128k",
    };
    all.extend(words(how));
    Ok(all)
}

fn coder(ending: &str) -> &'static str {
    match ending {
        "m4a" => "aac",
        "ogg" => "libvorbis",
        "opus" => "libopus",
        _ => "libmp3lame",
    }
}

/// With the colours that fit it best, not the same few for every film.
fn gif(job: &Job, about: &About, less: f64) -> Vec<OsString> {
    let own = about.picture.as_ref();
    let (wide, high) = own.map_or((640, 480), |own| (own.width, own.height));
    let smaller = job.wish.target == Target::Smaller;
    let longest = wide.max(high);
    let side = match ending(&job.sources[0]) == "gif" {
        true if smaller && job.wish.limit.is_none() => f64::from(longest) * 0.7,
        true => f64::from(longest),
        false => f64::from(longest.min(640)),
    };
    let side = (side * less).max(80.) as u32;
    let per_second = own
        .map_or(15., |own| own.per_second)
        .min(if less < 0.7 { 10. } else { 15. });
    let scale = if wide >= high {
        format!("scale={side}:-1")
    } else {
        format!("scale=-1:{side}")
    };
    let colours = "split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle";
    words(&format!(
        "-an -vf fps={per_second:.0},{scale}:flags=lanczos,{colours} -loop 0"
    ))
}

fn picture(ending: &str, job: &Job, about: &About, less: f64) -> Vec<OsString> {
    let smaller = job.wish.target == Target::Smaller;
    let good = if smaller { 65. } else { 82. };
    // Under a size: first fewer details, then fewer points too.
    let good = (good * less).max(12.);
    let side = match about.picture.as_ref() {
        Some(own) if less < 0.5 => f64::from(own.width.max(own.height)) * (less * 2.).max(0.1),
        _ => 0.,
    };
    let mut all = words("-frames:v 1");
    all.extend(match ending {
        "webp" => words(&format!("-c:v libwebp -quality {good:.0}")),
        "avif" => {
            // From 0, the best, to 63.
            let worse = 63. - good * 0.45;
            words(&format!(
                "-c:v libsvtav1 -preset 6 -crf {worse:.0} -pix_fmt yuv420p10le"
            ))
        }
        "jpg" => words(&format!("-q:v {:.0}", (31. - good * 0.34).clamp(2., 31.))),
        _ => Vec::new(),
    });
    if side > 0. {
        let filter = format!("scale='if(gte(iw,ih),{side:.0},-2)':'if(gte(iw,ih),-2,{side:.0})'");
        all.extend(["-vf".into(), filter.into()]);
    }
    all
}

/// How much less to say next time for a copy of `made` bytes to come under `limit`.
pub fn less(before: f64, made: u64, limit: u64) -> f64 {
    before * (limit as f64 / made.max(1) as f64).min(0.95) * 0.95
}

/// What went wrong, for people.
pub fn problem(told: &str) -> String {
    let has = |what: &str| told.contains(what);
    if has("No space left") {
        "The disk is full.".into()
    } else if has("Permission denied") {
        "It can't be read, or the copy can't be written.".into()
    } else if has("Invalid data found") || has("moov atom not found") {
        "It can't be read. It may be damaged.".into()
    } else {
        "It could not be converted.".into()
    }
}

#[cfg(test)]
mod tests {
    use super::super::Wish;
    use super::*;

    const FILM: &str = "Input #0, mov,mp4,m4a, from 'a.mov':
  Metadata:
    title           : Video: x, 3x4
  Duration: 00:01:40.50, start: 0.000000, bitrate: 5205 kb/s
  Stream #0:0[0x1](und): Video: hevc (Main 10) (hvc1 / 0x31637668), yuv420p10le(tv, bt2020nc/bt2020/arib-std-b67), 1920x1080 [SAR 1:1 DAR 16:9], 5000 kb/s, 29.97 fps, 30 tbr, 600 tbn (default)
  Stream #0:1[0x2](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo, fltp, 192 kb/s (default)
At least one output file must be specified";

    fn told(name: &str, target: Target, limit: Option<u64>, about: &About) -> String {
        let job = Job {
            sources: vec![name.into()],
            wish: Wish { target, limit },
            copy: "copy".into(),
        };
        let say = say(&job, about, Path::new("copy"), 1.).unwrap();
        let say: Vec<_> = say.iter().map(|word| word.to_string_lossy()).collect();
        say.join(" ")
    }

    #[test]
    fn it_is_understood() {
        let film = about(FILM);
        assert_eq!(film.seconds, Some(100.5));
        assert_eq!(film.sound.as_deref(), Some("aac"));
        let picture = film.picture.unwrap();
        assert_eq!((picture.width, picture.height), (1920, 1080));
        assert_eq!((&*picture.codec, &*picture.pixels), ("hevc", "yuv420p10le"));
        assert_eq!(picture.per_second, 29.97);
        let song = about(
            "  Duration: N/A, start: 0\n  Stream #0:0: Audio: mp3, 44100 Hz\n  Stream #0:1: Video: mjpeg (Baseline), yuvj420p(pc), 500x500, 90k tbr (attached pic)\n",
        );
        assert_eq!((song.seconds, song.picture), (None, None));
        assert_eq!(progress("out_time_us=5000000\n", 10.), Some(0.5));
        assert_eq!(progress("out_time_us=N/A", 10.), None);
        assert_eq!(progress("frame=5", 10.), None);
    }

    #[test]
    fn another_ffmpeg_is_used_if_it_can_do_it() {
        let job = |name: &str, target| Job {
            sources: vec![name.into()],
            wish: Wish::new(target),
            copy: "copy".into(),
        };
        let encoders = " V....D libx264    H.264\n A....D libmp3lame    MP3\n";
        let version = "ffmpeg version 7.1.1-1ubuntu1 Copyright (c) 2000-2025";
        assert!(can_do(&job("a.mov", Target::Mp4), version, encoders));
        assert!(!can_do(&job("a.mov", Target::Webm), version, encoders));
        assert!(!can_do(&job("a.heic", Target::Jpg), version, encoders));
        for new in ["ffmpeg version n8.1.3-2-g1", "ffmpeg version 9.0"] {
            assert!(can_do(&job("a.heic", Target::Jpg), new, encoders), "{new}");
        }
        for old in ["ffmpeg version 8.0", "ffmpeg version 2026-01-01-git", ""] {
            assert!(!can_do(&job("a.heic", Target::Jpg), old, encoders), "{old}");
        }
    }

    #[test]
    fn a_film_is_only_written_anew_where_it_has_to_be() {
        let film = about(FILM);
        assert!(told("a.mov", Target::Mp4, None, &film).contains("libx264"));
        assert!(told("a.mp4", Target::Mov, None, &film).contains("-c copy"));
        assert!(told("a.mov", Target::Mkv, None, &film).contains("-c copy"));
        let mut plain = film.clone();
        let picture = plain.picture.as_mut().unwrap();
        (picture.codec, picture.pixels) = ("h264".into(), "yuv420p".into());
        assert!(told("a.mkv", Target::Mp4, None, &plain).contains("-c copy"));
        assert!(told("a.mp4", Target::Smaller, None, &plain).contains("libx264"));
        assert!(told("a.mp4", Target::Webm, None, &plain).contains("libvpx-vp9"));
        assert!(told("a.mp4", Target::M4a, None, &plain).contains("-c:a copy"));
        assert!(told("a.mp4", Target::Mp3, None, &plain).contains("libmp3lame"));
        assert!(told("a.mp4", Target::Gif, None, &plain).contains("scale=640:-1"));
        assert!(told("a.mp4", Target::NoDetails, None, &plain).contains("-map_metadata -1"));
    }

    #[test]
    fn a_size_decides_how_much_is_kept() {
        let film = about(FILM);
        // 100 seconds in 10 MB: 760 kilobits each, which are too few for all the points.
        let small = told("a.mov", Target::Mp4, Some(10_000_000), &film);
        assert!(
            small.contains("scale=-2:720") || small.contains("scale=-2:540"),
            "{small}"
        );
        let large = told("a.mov", Target::Mp4, Some(100_000_000), &film);
        assert!(large.contains("trunc(iw/2)"), "{large}");
        let song = told("a.wav", Target::Mp3, Some(1_000_000), &film);
        assert!(song.contains("-b:a 64k"), "{song}");
        let job = |target, limit| Job {
            sources: vec!["a.mov".into()],
            wish: Wish {
                target,
                limit: Some(limit),
            },
            copy: "copy".into(),
        };
        for wrong in [
            job(Target::Mp4, 100_000),
            job(Target::Wav, 1_000_000),
            job(Target::Mp3, 10_000),
        ] {
            assert!(
                say(&wrong, &film, Path::new("copy"), 1.).is_err(),
                "{wrong:?}"
            );
        }
        assert!(less(1., 12_000_000, 10_000_000) < 0.8);
        assert!(less(1., 10_000_001, 10_000_000) < 0.95);
    }
}
