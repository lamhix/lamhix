//! Images and files: more than fits in a message, so the side that wants them asks for one
//! piece after the other, on the connection there is. Texts still get through in between.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, UNIX_EPOCH};

use anyhow::{Context as _, Result, bail, ensure};

use crate::channel::{Message, PIECE};
use crate::files::{self, Entry, MAX_ENTRIES, Places};
use crate::{Event, Link};

/// Asked for at once: enough to keep a fast network busy, little enough that a text copied
/// meanwhile doesn't wait.
const WINDOW: u64 = 8 * PIECE as u64;
const ASKED: usize = 64;
/// No answer for this long, or no connection: given up.
const PATIENCE: Duration = Duration::from_secs(40);
/// Tries that got nothing at all.
const TRIES: u32 = 3;
/// Files of the last few copies asked for.
const LISTED: usize = 4;
/// A page of a listing, in about the bytes it takes.
const PAGE: usize = 400_000;

/// The user stopped it.
#[derive(Debug)]
pub struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("stopped")
    }
}
impl std::error::Error for Stopped {}

/// A copy being fetched: where its answers go, and the connection they come on.
pub(crate) struct Fetch {
    serial: u64,
    answers: mpsc::SyncSender<Message>,
}

impl Fetch {
    pub(crate) fn is_on(&self, serial: u64) -> bool {
        self.serial == serial
    }
}

/// Every file and folder of a copy.
type Contents = Arc<Vec<(PathBuf, Entry)>>;

/// What the other side was told is in a copy, so it means the same files when it asks.
#[derive(Default)]
pub(crate) struct Listed(VecDeque<(u64, Contents)>);

impl Listed {
    fn get(&self, token: u64) -> Option<Contents> {
        self.0
            .iter()
            .find(|(t, _)| *t == token)
            .map(|(_, all)| all.clone())
    }

    fn put(&mut self, token: u64, all: Contents) {
        self.0.retain(|(t, _)| *t != token);
        self.0.push_front((token, all));
        self.0.truncate(LISTED);
    }
}

/// Answers a device's questions, off the thread that reads them, until the connection ends.
pub(crate) fn serve(link: &Link, device: &str, serial: u64, asks: &mpsc::Receiver<Message>) {
    // Pieces of a file follow each other.
    let mut open: Option<((u64, u32), File)> = None;
    while let Ok(ask) = asks.recv() {
        let (token, answer) = match ask {
            Message::List { token, from } => (token, link.list(token, from)),
            Message::Ask { token, file, at } => {
                (token, link.piece(device, token, file, at, &mut open))
            }
            _ => continue,
        };
        let answer = answer.unwrap_or_else(|err| {
            log::info!("not sent: {err:#}");
            Message::Gone {
                token,
                why: format!("{err:#}"),
            }
        });
        if !link.answer(serial, answer) {
            return;
        }
    }
}

impl Link {
    fn list(&self, token: u64, from: usize) -> Result<Message> {
        if from == 0 {
            let offer = self.state().offers.get(token).cloned();
            let offer = offer.context("it was copied too long ago")?;
            let all = Arc::new(files::walk(&offer.paths)?);
            self.state().listed.put(token, all);
        }
        let all = self.state().listed.get(token);
        let all = all.context("it was asked for too long ago")?;
        let mut bytes = 0;
        let entries: Vec<Entry> = all
            .iter()
            .skip(from)
            .map(|(_, entry)| entry.clone())
            .take_while(|entry| {
                bytes += entry.path.len() * 2 + 100;
                bytes < PAGE
            })
            .collect();
        ensure!(!entries.is_empty(), "it has no more files");
        Ok(Message::Listing {
            token,
            from,
            last: from + entries.len() == all.len(),
            entries,
        })
    }

    fn piece(
        &self,
        device: &str,
        token: u64,
        file: u32,
        at: u64,
        open: &mut Option<((u64, u32), File)>,
    ) -> Result<Message> {
        let piece = |data| Message::Piece {
            token,
            file,
            at,
            data,
        };
        if let Some(image) = self.image(device, token) {
            let start = usize::try_from(at)?.min(image.len());
            let end = (start + PIECE).min(image.len());
            return Ok(piece(image[start..end].to_vec()));
        }
        // What isn't offered any more isn't given either.
        let all = {
            let state = self.state();
            ensure!(state.offers.get(token).is_some(), "it is no longer shared");
            state.listed.get(token)
        };
        let all = all.context("this computer was restarted")?;
        let (path, entry) = all.get(file as usize).context("no such file")?;
        ensure!(!entry.dir, "a folder has no content");
        let name = || format!("{} can't be read", entry.path);
        if open
            .as_ref()
            .is_none_or(|(which, _)| *which != (token, file))
        {
            *open = Some(((token, file), File::open(path).with_context(name)?));
        }
        let (_, source) = open.as_mut().context("just opened")?;
        source.seek(SeekFrom::Start(at)).with_context(name)?;
        let mut data = Vec::new();
        source
            .take(PIECE as u64)
            .read_to_end(&mut data)
            .with_context(name)?;
        Ok(piece(data))
    }

    /// Hand an answer to the fetch that waits for it.
    pub(crate) fn answered(&self, serial: u64, token: u64, answer: Message) {
        let state = self.state();
        if let Some(fetch) = state.fetches.get(&token)
            && fetch.serial == serial
        {
            // More than was asked for doesn't fit; the fetch then notices what is missing.
            let _ = fetch.answers.try_send(answer);
        }
    }

    /// Ask on the connection to `device`; waits for one if it is away.
    fn route(&self, device: &str, token: u64, stop: &AtomicBool) -> Result<Route<'_>> {
        let until = Instant::now() + PATIENCE;
        loop {
            {
                let state = &mut *self.state();
                ensure!(state.store.device(device).is_some(), "it was removed");
                if let Some(connection) = state.connections.iter().rfind(|c| c.device == device) {
                    ensure!(
                        !state.fetches.contains_key(&token),
                        "it is already under way"
                    );
                    let (answers, from) = mpsc::sync_channel(ASKED + 1);
                    let serial = connection.serial;
                    state.fetches.insert(token, Fetch { serial, answers });
                    return Ok(Route {
                        link: self,
                        serial,
                        token,
                        from,
                    });
                }
            }
            if stop.load(Ordering::Relaxed) {
                return Err(Stopped.into());
            }
            ensure!(Instant::now() < until, "the other computer isn't there");
            self.wake();
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    /// Everything in the copy `token` of `device`.
    fn listing(&self, device: &str, token: u64, stop: &AtomicBool) -> Result<Vec<Entry>> {
        let mut all: Vec<Entry> = Vec::new();
        let route = self.route(device, token, stop)?;
        loop {
            route.ask(Message::List {
                token,
                from: all.len(),
            });
            // Answers to a fetch of the same files that was stopped a moment ago come first.
            let answer = loop {
                let answer = route.wait(stop)?.context("the connection was lost")?;
                match &answer {
                    Message::Piece { .. } => {}
                    Message::Listing { from, .. } if *from != all.len() => {}
                    _ => break answer,
                }
            };
            match answer {
                Message::Listing { entries, last, .. } => {
                    ensure!(!entries.is_empty(), "an empty answer");
                    all.extend(entries);
                    ensure!(all.len() <= MAX_ENTRIES, "there are too many files in it");
                    if last {
                        return Ok(all);
                    }
                }
                Message::Gone { why, .. } => bail!(why),
                _ => bail!("an unexpected answer"),
            }
        }
    }

    /// Get files of these sizes, in order, going on where it was if the connection breaks.
    fn download(
        &self,
        device: &str,
        token: u64,
        sizes: &[u64],
        stop: &AtomicBool,
        mut take: impl FnMut(usize, &[u8]) -> Result<()>,
    ) -> Result<()> {
        let mut parts = Parts::new(sizes);
        let mut waiting: VecDeque<Part> = VecDeque::new();
        let mut tries = 0;
        loop {
            // What was asked for on a connection that is gone is asked for again.
            if let Some(first) = waiting.front() {
                parts.go_back(first);
                waiting.clear();
            }
            if parts.peek().is_none() {
                return Ok(());
            }
            ensure!(tries < TRIES, "the connection was lost");
            tries += 1;
            let route = self.route(device, token, stop)?;
            let mut asked = 0;
            loop {
                while (asked < WINDOW || waiting.is_empty())
                    && waiting.len() < ASKED
                    && let Some(part) = parts.next()
                {
                    route.ask(Message::Ask {
                        token,
                        file: part.file as u32,
                        at: part.at,
                    });
                    asked += part.length;
                    waiting.push_back(part);
                }
                let Some(part) = waiting.front() else {
                    return Ok(());
                };
                let Some(answer) = route.wait(stop)? else {
                    break;
                };
                match answer {
                    Message::Piece { file, at, data, .. } => {
                        ensure!(
                            (file as usize, at, data.len() as u64)
                                == (part.file, part.at, part.length),
                            "it was changed while it was copied"
                        );
                        take(part.file, &data)?;
                        asked -= part.length;
                        waiting.pop_front();
                        tries = 0;
                    }
                    Message::Gone { why, .. } => bail!(why),
                    // To a fetch before this one.
                    Message::Listing { .. } => {}
                    _ => bail!("an unexpected answer"),
                }
            }
        }
    }

    /// Get the files of a copy into the new folder `into`, telling `progress` how many bytes
    /// of how many are there. Returns the files and folders that were copied. Takes as long
    /// as it takes; ends with [`Stopped`] when `stop` is set.
    ///
    /// They are not sent again if one of the folders in `earlier` still has all of them as
    /// they are there now: then it returns those, and there is no `into`.
    pub fn fetch(
        &self,
        device: &str,
        token: u64,
        into: &Path,
        earlier: &[PathBuf],
        stop: &AtomicBool,
        progress: impl Fn(u64, u64),
    ) -> Result<Vec<PathBuf>> {
        let entries = self.listing(device, token, stop)?;
        if let Some(copied) = earlier.iter().find_map(|dir| files::still(&entries, dir)) {
            return Ok(copied);
        }
        let fetched = self.fetch_all(device, token, &entries, into, stop, progress);
        if fetched.is_err() {
            let _ = std::fs::remove_dir_all(into);
        }
        fetched
    }

    fn fetch_all(
        &self,
        device: &str,
        token: u64,
        entries: &[Entry],
        into: &Path,
        stop: &AtomicBool,
        progress: impl Fn(u64, u64),
    ) -> Result<Vec<PathBuf>> {
        std::fs::create_dir_all(into)?;
        let mut places = Places::default();
        let mut copied = Vec::new();
        let mut files = Vec::with_capacity(entries.len());
        let mut total: u64 = 0;
        for entry in entries {
            let place = places
                .of(&entry.path, entry.dir)
                .context("a file with a name that can't be")?;
            let place = into.join(place);
            if !entry.path.contains('/') {
                copied.push(place.clone());
            }
            if entry.dir {
                std::fs::create_dir_all(&place)?;
            } else {
                File::create_new(&place)
                    .with_context(|| format!("{} can't be written", entry.path))?;
                ensure!(entry.size < 1 << 50, "a file that can't be that big");
                total += entry.size;
            }
            files.push(place);
        }
        let sizes: Vec<u64> = entries.iter().map(|entry| entry.size).collect();
        let mut done = 0;
        let mut open: Option<(usize, File)> = None;
        progress(0, total);
        self.download(device, token, &sizes, stop, |file, data| {
            if open.as_ref().is_none_or(|(which, _)| *which != file) {
                let target = File::options().append(true).open(&files[file])?;
                open = Some((file, target));
            }
            if let Some((_, target)) = &mut open {
                target
                    .write_all(data)
                    .with_context(|| format!("{} can't be written", entries[file].path))?;
            }
            done += data.len() as u64;
            progress(done, total);
            Ok(())
        })?;
        drop(open);
        // Folders last, as what is put into them changes theirs.
        for (entry, place) in entries.iter().zip(&files).rev() {
            finish(entry, place);
        }
        Ok(copied)
    }

    /// Get an image a device has just copied, and tell the app.
    pub(crate) fn take_image(&self, device: &str, id: u64, age: u64, token: u64, bytes: u64) {
        let began = Instant::now();
        let mut png = Vec::new();
        let never = AtomicBool::new(false);
        let got = self.download(device, token, &[bytes], &never, |_, data| {
            png.extend_from_slice(data);
            Ok(())
        });
        if let Err(err) = got {
            // It is offered again with the next connection.
            log::info!("an image didn't arrive: {err:#}");
            return;
        }
        let serial = {
            let state = &mut *self.state();
            state.taken.push_front(token);
            state.taken.truncate(64);
            let connection = state.connections.iter().rfind(|c| c.device == device);
            connection.map(|c| c.serial)
        };
        if let Some(serial) = serial {
            self.answer(serial, Message::Got { id });
        }
        self.tell(Event::Image {
            device: device.into(),
            png,
            age: age.saturating_add(began.elapsed().as_secs()),
        });
    }
}

/// What the file was like there; not worth failing for.
fn finish(entry: &Entry, place: &Path) {
    #[cfg(unix)]
    if entry.runs {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(place, std::fs::Permissions::from_mode(0o755));
    }
    if entry.modified > 0
        && !entry.dir
        && let Ok(file) = File::options().write(true).open(place)
        && let Some(at) = UNIX_EPOCH.checked_add(Duration::from_secs(entry.modified))
    {
        let _ = file.set_modified(at);
    }
}

/// Asks for one copy on one connection.
struct Route<'a> {
    link: &'a Link,
    serial: u64,
    token: u64,
    from: mpsc::Receiver<Message>,
}

impl Route<'_> {
    fn ask(&self, message: Message) {
        // Nobody there: `wait` finds out.
        self.link.answer(self.serial, message);
    }

    /// The next answer; `None` when the connection is gone.
    fn wait(&self, stop: &AtomicBool) -> Result<Option<Message>> {
        let until = Instant::now() + PATIENCE;
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err(Stopped.into());
            }
            match self.from.recv_timeout(Duration::from_millis(200)) {
                Ok(answer) => return Ok(Some(answer)),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(None),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    ensure!(Instant::now() < until, "the other computer doesn't answer");
                }
            }
        }
    }
}

impl Drop for Route<'_> {
    fn drop(&mut self) {
        let fetches: &mut HashMap<u64, Fetch> = &mut self.link.state().fetches;
        // Not one that has begun since on another connection.
        if fetches
            .get(&self.token)
            .is_some_and(|f| f.serial == self.serial)
        {
            fetches.remove(&self.token);
        }
    }
}

/// A piece of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Part {
    file: usize,
    at: u64,
    length: u64,
}

/// The pieces of files of these sizes, one after the other.
struct Parts<'a> {
    sizes: &'a [u64],
    file: usize,
    at: u64,
}

impl<'a> Parts<'a> {
    fn new(sizes: &'a [u64]) -> Self {
        Self {
            sizes,
            file: 0,
            at: 0,
        }
    }

    fn go_back(&mut self, to: &Part) {
        (self.file, self.at) = (to.file, to.at);
    }

    fn peek(&mut self) -> Option<Part> {
        while self.at >= *self.sizes.get(self.file)? {
            self.file += 1;
            self.at = 0;
        }
        Some(Part {
            file: self.file,
            at: self.at,
            length: (self.sizes[self.file] - self.at).min(PIECE as u64),
        })
    }
}

impl Iterator for Parts<'_> {
    type Item = Part;

    fn next(&mut self) -> Option<Part> {
        let part = self.peek()?;
        self.at += part.length;
        Some(part)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_of_files_and_going_back() {
        let piece = PIECE as u64;
        let sizes = [0, piece + 5, 0, 3];
        let mut parts = Parts::new(&sizes);
        let part = |file, at, length| Part { file, at, length };
        assert_eq!(parts.next(), Some(part(1, 0, piece)));
        assert_eq!(parts.next(), Some(part(1, piece, 5)));
        assert_eq!(parts.next(), Some(part(3, 0, 3)));
        assert_eq!(parts.next(), None);
        parts.go_back(&part(1, piece, 5));
        assert_eq!(parts.count(), 2);
        assert_eq!(Parts::new(&[0, 0]).count(), 0);
    }
}
