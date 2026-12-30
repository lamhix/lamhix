use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, Global, Task};
use lamhix_core::clipboard::{Clip, ClipImage, History, RemoteFiles, human_size, images_dir};
use lamhix_core::now_secs;
pub use lamhix_link::{Code, JoinError};
use lamhix_link::{Config, Device, Event, Link, PORT};

use crate::clip_images::{self, Ready};
use crate::clipboard_watch;
use crate::{config, native};

const SHARE: bool = cfg!(any(windows, target_os = "macos"));
const AT_ONCE: Duration = Duration::from_secs(3);
const KEEP_FILES: Duration = Duration::from_secs(24 * 60 * 60);

pub struct Devices {
    link: Option<Link>,
    lists: Vec<(Device, History)>,
    fetching: Vec<Fetching>,
}
impl Global for Devices {}

struct Fetching {
    id: String,
    progress: Arc<Progress>,
}

#[derive(Default)]
struct Progress {
    stop: AtomicBool,
    done: AtomicU64,
    total: AtomicU64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paired {
    pub id: String,
    pub name: String,
    pub connected: bool,
}

pub fn init(cx: &mut App) {
    let (send, events) = async_channel::unbounded();
    let link = start(move |event| {
        let _ = send.try_send(event);
    })
    .inspect_err(|err| log::error!("other computers can't be connected: {err:#}"))
    .ok();
    let mut devices = Devices {
        link,
        lists: Vec::new(),
        fetching: Vec::new(),
    };
    devices.sync();
    let lists: Vec<_> = devices
        .lists
        .iter_mut()
        .filter_map(|(device, history)| Some((pictures(device)?, history.snapshot())))
        .collect();
    cx.set_global(devices);
    cx.background_spawn(async move {
        delete_old_files();
        for (dir, snapshot) in lists {
            snapshot.delete_strays(&dir);
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Ok(event) = events.recv().await {
            cx.update(|cx| took_place(event, cx));
        }
    })
    .detach();
}

fn start(on_event: impl Fn(Event) + Send + Sync + 'static) -> anyhow::Result<Link> {
    let dir = lamhix_core::data_dir().ok_or_else(|| anyhow::anyhow!("no data folder"))?;
    let bind = std::env::var("LAMHIX_BIND").ok();
    let bind = bind.and_then(|bind| bind.parse().ok());
    Link::start(
        Config {
            file: dir.join("devices.json"),
            name: std::env::var("LAMHIX_NAME").unwrap_or_else(|_| native::computer_name()),
            os: std::env::consts::OS.into(),
            bind: bind.unwrap_or(Ipv4Addr::UNSPECIFIED),
            port: PORT,
        },
        on_event,
    )
}

fn short(device: &str) -> Option<&str> {
    device.get(..16)
}

fn list_path(device: &Device) -> Option<PathBuf> {
    let id = short(&device.id)?;
    Some(lamhix_core::data_dir()?.join(format!("clipboard-{id}.json")))
}

fn pictures(device: &Device) -> Option<PathBuf> {
    Some(images_dir()?.join(short(&device.id)?))
}

fn received_dir() -> Option<PathBuf> {
    lamhix_core::data_dir().map(|dir| dir.join("received"))
}

fn delete_old_files() {
    let folders = received_dir().and_then(|dir| std::fs::read_dir(dir).ok());
    for folder in folders.into_iter().flatten().flatten() {
        let age = folder.metadata().and_then(|about| about.modified());
        if age.is_ok_and(|at| at.elapsed().is_ok_and(|age| age > KEEP_FILES)) {
            let _ = std::fs::remove_dir_all(folder.path());
        }
    }
}

impl Devices {
    fn sync(&mut self) {
        let paired = self.link.as_ref().map(Link::devices).unwrap_or_default();
        self.lists.retain(|(device, _)| {
            let still = paired.iter().any(|(d, _)| d.id == device.id);
            if !still {
                if let Some(path) = list_path(device) {
                    let _ = std::fs::remove_file(path);
                }
                if let Some(dir) = pictures(device) {
                    let _ = std::fs::remove_dir_all(dir);
                }
            }
            still
        });
        for (device, _) in paired {
            match self.lists.iter_mut().find(|(d, _)| d.id == device.id) {
                Some((known, _)) => *known = device,
                None => {
                    let history = History::of_device(&device.id, list_path(&device));
                    self.lists.push((device, history));
                }
            }
        }
    }
}

fn took_place(event: Event, cx: &mut App) {
    cx.global_mut::<Devices>().sync();
    match event {
        Event::Changed => crate::sync::meet(cx),
        Event::Note { device, text } => crate::sync::heard(device, text, cx),
        Event::Text { device, text, age } => {
            let clip = Clip::text(text, now_secs().saturating_sub(age));
            arrived(&device, clip, cx);
        }
        Event::Image { device, png, age } => image_arrived(device, png, age, cx),
        Event::Files {
            device,
            token,
            names,
            count,
            bytes,
            age,
        } => {
            let remote = RemoteFiles {
                token,
                count,
                bytes,
            };
            let clip = Clip::remote_files(names, remote, now_secs().saturating_sub(age));
            arrived(&device, clip, cx);
        }
        Event::Paired(device) => {
            log::info!("paired with {}", device.name);
            native::notify(
                format!("Connected to {}", device.name),
                "What you copy there is in the clipboard history here: type clip and a space, \
                 then Tab."
                    .into(),
            );
        }
        Event::Removed(device) => native::notify(
            format!("{} is no longer connected", device.name),
            "This computer was removed there.".into(),
        ),
    }
}

fn arrived(device: &str, clip: Clip, cx: &mut App) {
    let lists = &mut cx.global_mut::<Devices>().lists;
    let Some((from, history)) = lists.iter_mut().find(|(d, _)| d.id == device) else {
        return;
    };
    let what = match (&clip.image, &clip.remote) {
        (Some(image), _) => format!("an image of {} x {}", image.width, image.height),
        (_, Some(remote)) => format!("the names of {} files", remote.count),
        _ => format!("{} characters", clip.text.chars().count()),
    };
    log::info!("{what} from {}", from.name);
    if history.push(clip) {
        save(device, cx);
    }
}

fn image_arrived(device: String, png: Vec<u8>, age: u64, cx: &mut App) {
    let copied_at = now_secs().saturating_sub(age);
    let Some(dir) = short(&device).map(str::to_string) else {
        return;
    };
    let Some(folder) = images_dir().map(|images| images.join(&dir)) else {
        return;
    };
    let stored = cx.background_spawn({
        let folder = folder.clone();
        async move {
            let prepared = clip_images::prepare(&png)?;
            prepared.store(&folder)?;
            anyhow::Ok(ClipImage {
                dir,
                ..prepared.image
            })
        }
    });
    cx.spawn(async move |cx| match stored.await {
        Ok(image) => cx.update(|cx| {
            if !paired(cx).iter().any(|paired| paired.id == device) {
                let _ = std::fs::remove_dir_all(folder);
                return;
            }
            arrived(&device, Clip::image(image, copied_at), cx);
        }),
        Err(err) => log::warn!("an image from another computer isn't kept: {err:#}"),
    })
    .detach();
}

fn save(device: &str, cx: &mut App) {
    let lists = &mut cx.global_mut::<Devices>().lists;
    let Some((_, history)) = lists.iter_mut().find(|(d, _)| d.id == device) else {
        return;
    };
    let snapshot = history.snapshot();
    cx.background_spawn(async move {
        if let Err(err) = snapshot.save() {
            log::warn!("could not save the copies of another computer: {err:#}");
        }
    })
    .detach();
}

fn link(cx: &App) -> Option<&Link> {
    cx.try_global::<Devices>()?.link.as_ref()
}

pub fn paired(cx: &App) -> Vec<Paired> {
    let devices = link(cx).map(Link::devices).unwrap_or_default();
    devices
        .into_iter()
        .map(|(device, connected)| Paired {
            id: device.id,
            name: device.name,
            connected,
        })
        .collect()
}

pub fn any_paired(cx: &App) -> bool {
    cx.try_global::<Devices>()
        .is_some_and(|devices| !devices.lists.is_empty())
}

pub fn code(cx: &App) -> Option<Code> {
    link(cx)?.code()
}

pub fn show_code(cx: &App) -> anyhow::Result<()> {
    let link = link(cx).ok_or_else(|| anyhow::anyhow!("see the log for why it can't"))?;
    let code = link.show_code()?;
    if std::env::var_os("LAMHIX_BIND").is_some() {
        log::debug!("code {} at {:?}", code.digits, code.address);
    }
    Ok(())
}

pub fn hide_code(cx: &App) {
    if let Some(link) = link(cx) {
        link.hide_code();
    }
}

pub struct Joining(Arc<AtomicBool>);

impl Drop for Joining {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub fn join(typed: String, cx: &App) -> (Joining, Task<Result<String, JoinError>>) {
    let stop = Arc::new(AtomicBool::new(false));
    let joining = Joining(stop.clone());
    let Some(link) = link(cx).cloned() else {
        let err = anyhow::anyhow!("see the log for why it can't");
        return (joining, Task::ready(Err(JoinError::Other(err))));
    };
    let task =
        cx.background_spawn(async move { link.join(&typed, &stop).map(|device| device.name) });
    (joining, task)
}

pub fn remove(id: &str, cx: &App) {
    if let Some(link) = link(cx) {
        link.remove(id);
    }
}

pub fn send_note(device: &str, text: &str, cx: &App) {
    if let Some(link) = link(cx)
        && let Err(err) = link.send_note(device, text)
    {
        log::warn!("not sent to another computer: {err:#}");
    }
}

pub fn wake(cx: &App) {
    if any_paired(cx)
        && let Some(link) = link(cx)
    {
        link.wake();
    }
}

pub fn sharing(cx: &App) -> bool {
    any_paired(cx) && config::get(cx).share_copies.unwrap_or(SHARE)
}

pub fn may_share(cx: &App) -> bool {
    if !sharing(cx) || native::clipboard_stays_here() {
        return false;
    }
    let left_out = &config::get(cx).share_not_from;
    let stays = !left_out.trim().is_empty() && is_left_out(left_out, &native::clipboard_source());
    if stays {
        log::info!("a copy from an app that is left out stays here");
    }
    !stays
}

pub fn share(text: &str, cx: &App) {
    if let Some(link) = link(cx) {
        link.send(text);
    }
}

pub fn share_image(png: Vec<u8>, cx: &App) {
    if let Some(link) = link(cx)
        && let Err(err) = link.send_image(png)
    {
        log::info!("a copied image stays here: {err:#}");
    }
}

pub fn share_files(files: Vec<PathBuf>, cx: &App) {
    let Some(link) = link(cx).cloned() else {
        return;
    };
    cx.background_spawn(async move {
        if let Err(err) = link.send_files(files) {
            log::warn!("copied files aren't shared: {err:#}");
        }
    })
    .detach();
}

fn is_left_out(list: &str, names: &[String]) -> bool {
    let plain = |name: &str| {
        let name = name.trim().to_lowercase();
        let name = name.trim_end_matches(".exe").trim_end_matches(".app");
        name.replace(' ', "")
    };
    list.split(',')
        .map(plain)
        .filter(|left_out| !left_out.is_empty())
        .any(|left_out| names.iter().any(|name| plain(name) == left_out))
}

pub fn toggle_sharing(cx: &mut App) {
    let on = !config::get(cx).share_copies.unwrap_or(SHARE);
    let saved = config::change(cx, |doc| {
        lamhix_core::preferences::set_bool(doc, "share_copies", on)
    });
    let (title, text) = match (saved, on) {
        (Err(err), _) => ("Could not change it".to_string(), format!("{err:#}")),
        (Ok(()), true) => (
            "Sharing what you copy".into(),
            "Your other computers get what you copy here.".into(),
        ),
        (Ok(()), false) => (
            "Sharing is paused".into(),
            "What you copy stays on this computer until you turn it on again.".into(),
        ),
    };
    native::notify(title, text);
}

pub fn clips<'a>(device: &str, cx: &'a App) -> &'a [Clip] {
    cx.try_global::<Devices>()
        .and_then(|devices| devices.lists.iter().find(|(d, _)| d.id == device))
        .map_or(&[], |(_, history)| history.clips())
}

pub fn clip<'a>(id: &str, cx: &'a App) -> Option<&'a Clip> {
    let devices = cx.try_global::<Devices>()?;
    let mut clips = devices
        .lists
        .iter()
        .flat_map(|(_, history)| history.clips());
    clips.find(|clip| clip.id() == id)
}

fn latest(cx: &App) -> Option<Clip> {
    let devices = cx.try_global::<Devices>()?;
    let newest = devices
        .lists
        .iter()
        .filter_map(|(_, history)| history.clips().first())
        .max_by_key(|clip| clip.at)?;
    Some(newest.clone())
}

fn change(id: &str, cx: &mut App, change: impl FnOnce(&mut History) -> bool) {
    let Some(devices) = cx.try_global::<Devices>() else {
        return;
    };
    let Some(ix) = devices.lists.iter().position(|(_, h)| h.has(id)) else {
        return;
    };
    let (device, history) = &mut cx.global_mut::<Devices>().lists[ix];
    let device = device.id.clone();
    if change(history) {
        save(&device, cx);
    }
}

pub fn remove_clip(id: &str, cx: &mut App) {
    let mut removed = None;
    change(id, cx, |history| {
        removed = history.remove(id);
        removed.is_some()
    });
    crate::undo::deleted(removed.into_iter().collect(), cx);
}

pub fn put_back(clip: Clip, cx: &mut App) {
    if !cx.has_global::<Devices>() {
        return;
    }
    let lists = &mut cx.global_mut::<Devices>().lists;
    let list = lists.iter_mut().find(|(_, history)| history.is_of(&clip));
    if let Some((device, history)) = list {
        let device = device.id.clone();
        history.put_back(clip);
        save(&device, cx);
    }
}

pub fn all_clips(cx: &App) -> impl Iterator<Item = &Clip> {
    let devices = cx.try_global::<Devices>().into_iter();
    devices
        .flat_map(|devices| &devices.lists)
        .flat_map(|(_, history)| history.clips())
}

pub fn set_pinned(id: &str, pinned: bool, cx: &mut App) {
    change(id, cx, |history| history.set_pinned(id, pinned));
}

pub fn clear(cx: &mut App) -> Vec<Clip> {
    if !cx.has_global::<Devices>() {
        return Vec::new();
    }
    let (mut cleared, mut clips) = (Vec::new(), Vec::new());
    for (device, history) in &mut cx.global_mut::<Devices>().lists {
        clips.extend(history.clear());
        cleared.push(device.id.clone());
    }
    for device in cleared {
        save(&device, cx);
    }
    clips
}

pub fn paste_latest(cx: &mut App) {
    match latest(cx) {
        Some(clip) if progress(clip.id(), cx).is_some() => {}
        Some(clip) => take(&clip, true, cx),
        None => native::notify(
            "Nothing to paste".into(),
            "Nothing has been copied on your other computer since they were connected.".into(),
        ),
    }
}

enum Content {
    Text(String),
    Image(ClipImage, Ready),
    Files(Vec<String>),
}

impl Content {
    fn put(self, cx: &mut App) {
        let clip = match &self {
            Self::Text(text) => Clip::text(text.clone(), 0),
            Self::Image(image, _) => Clip::image(image.clone(), 0),
            Self::Files(files) => Clip::files(files.clone(), 0),
        };
        clipboard_watch::stays_here(&clip, cx);
        match self {
            Self::Text(text) => native::copy_text(text, cx),
            Self::Image(_, ready) => clip_images::copy(ready, cx),
            Self::Files(files) => native::write_files(&files, cx),
        }
    }
}

pub fn take(clip: &Clip, paste: bool, cx: &mut App) {
    if let Some(image) = clip.image.clone() {
        let ready = cx.background_spawn(async move {
            let path = image
                .full()
                .ok_or_else(|| anyhow::anyhow!("no data folder"))?;
            Ok::<_, anyhow::Error>((clip_images::load(&path)?, image))
        });
        cx.spawn(async move |cx| match ready.await {
            Ok((ready, image)) => cx.update(|cx| give(Content::Image(image, ready), paste, cx)),
            Err(err) => {
                log::error!("could not read the image: {err:#}");
                native::notify("Could not paste the image".into(), format!("{err:#}"));
            }
        })
        .detach();
    } else if let Some(remote) = &clip.remote {
        fetch(clip, remote.token, paste, cx);
    } else {
        give(Content::Text(clip.text.clone()), paste, cx);
    }
}

fn give(content: Content, paste: bool, cx: &mut App) {
    content.put(cx);
    if paste {
        crate::launcher::paste_soon(cx);
    }
}

pub fn progress(id: &str, cx: &App) -> Option<String> {
    let devices = cx.try_global::<Devices>()?;
    let fetching = devices.fetching.iter().find(|f| f.id == id)?;
    let done = fetching.progress.done.load(Ordering::Relaxed);
    let total = fetching.progress.total.load(Ordering::Relaxed);
    Some(how_far(done, total))
}

fn how_far(done: u64, total: u64) -> String {
    match (u128::from(done) * 100).checked_div(u128::from(total)) {
        Some(percent) => format!("Getting it: {percent}% of {}", human_size(total)),
        None => "Getting it…".into(),
    }
}

pub fn stop(id: &str, cx: &mut App) -> bool {
    if progress(id, cx).is_none() {
        return false;
    }
    cx.global_mut::<Devices>().fetching.retain(|fetching| {
        let this = fetching.id == id;
        if this {
            fetching.progress.stop.store(true, Ordering::Relaxed);
        }
        !this
    });
    true
}

fn fetch(clip: &Clip, token: u64, paste: bool, cx: &mut App) {
    let id = clip.id().to_string();
    let (Some(link), Some(received)) = (link(cx).cloned(), received_dir()) else {
        return;
    };
    let devices = cx.global_mut::<Devices>();
    let Some((device, _)) = devices.lists.iter().find(|(_, list)| list.has(&id)) else {
        return;
    };
    let device = device.clone();
    let progress = Arc::new(Progress::default());
    devices.fetching.push(Fetching {
        id: id.clone(),
        progress: progress.clone(),
    });
    let title = match &clip.files[..] {
        [name] => name.clone(),
        _ => clip.size(),
    };
    log::info!("getting {title} from {}", device.name);
    let began = Instant::now();
    let mut fetched = cx.background_spawn({
        let (progress, device) = (progress.clone(), device.id.clone());
        async move {
            delete_old_files();
            let earlier = earlier_folders(&received, token);
            let into = new_folder(&received, token)?;
            let stop = &progress.stop;
            let files = link.fetch(&device, token, &into, &earlier, stop, |done, total| {
                progress.done.store(done, Ordering::Relaxed);
                progress.total.store(total, Ordering::Relaxed);
            })?;
            if let Some(folder) = files.first().and_then(|file| file.parent())
                && folder != into
            {
                log::info!("it is here already");
                keep_longer(folder);
            }
            let path = |file: PathBuf| file.to_string_lossy().into_owned();
            anyhow::Ok(files.into_iter().map(path).collect::<Vec<_>>())
        }
    });
    cx.spawn(async move |cx| {
        let mut told = false;
        let fetched = loop {
            let tick = cx.background_executor().timer(Duration::from_millis(300));
            match first(&mut fetched, tick).await {
                Some(fetched) => break fetched,
                None => cx.update(|cx| {
                    cx.global_mut::<Devices>();
                }),
            }
            if !told && began.elapsed() > AT_ONCE && !progress.stop.load(Ordering::Relaxed) {
                told = true;
                native::notify(
                    format!("Getting {title} from {}", device.name),
                    "You'll be told when it can be pasted. Enter on it in the clipboard list \
                     stops it."
                        .into(),
                );
            }
        };
        cx.update(|cx| {
            let fetching = &mut cx.global_mut::<Devices>().fetching;
            fetching.retain(|f| !Arc::ptr_eq(&f.progress, &progress));
        });
        match fetched {
            Ok(files) => {
                log::info!("got {title} from {}", device.name);
                cx.update(|cx| give(Content::Files(files), paste && !told, cx));
                if told {
                    let keys = if cfg!(target_os = "macos") {
                        "Cmd+V"
                    } else {
                        "Ctrl+V"
                    };
                    native::notify(format!("{title} is here"), format!("{keys} pastes it."));
                }
            }
            Err(err) if err.is::<lamhix_link::Stopped>() => log::info!("{title}: stopped"),
            Err(err) => {
                log::warn!("could not get {title}: {err:#}");
                native::notify(
                    format!("Could not get {title} from {}", device.name),
                    format!("{err:#}"),
                );
            }
        }
    })
    .detach();
}

async fn first<T: Unpin + 'static>(
    task: &mut Task<T>,
    timer: impl Future<Output = ()>,
) -> Option<T> {
    use std::pin::{Pin, pin};
    use std::task::Poll;
    let mut timer = pin!(timer);
    std::future::poll_fn(|cx| {
        if let Poll::Ready(done) = Pin::new(&mut *task).poll(cx) {
            return Poll::Ready(Some(done));
        }
        timer.as_mut().poll(cx).map(|()| None)
    })
    .await
}

fn new_folder(received: &Path, token: u64) -> anyhow::Result<PathBuf> {
    let name = format!("{token:016x}-{:016x}", lamhix_link::files::random()?);
    Ok(received.join(name))
}

fn earlier_folders(received: &Path, token: u64) -> Vec<PathBuf> {
    let start = format!("{token:016x}-");
    let folders = std::fs::read_dir(received).into_iter().flatten().flatten();
    folders
        .filter(|folder| folder.file_name().to_string_lossy().starts_with(&start))
        .map(|folder| folder.path())
        .collect()
}

fn keep_longer(folder: &Path) {
    let Ok(name) = lamhix_link::files::random() else {
        return;
    };
    let mark = folder.join(format!("{name:016x}"));
    if std::fs::create_dir(&mark).is_ok() {
        let _ = std::fs::remove_dir(&mark);
    }
}

#[cfg(test)]
mod tests {
    use super::{earlier_folders, how_far, is_left_out, keep_longer, new_folder};

    #[test]
    fn a_copy_finds_its_folders_again() {
        let received = tempfile::tempdir().unwrap();
        assert!(earlier_folders(&received.path().join("none"), 7).is_empty());
        let mut folders = [7, 7, 8].map(|token| new_folder(received.path(), token).unwrap());
        for folder in &folders {
            std::fs::create_dir(folder).unwrap();
        }
        let mut found = earlier_folders(received.path(), 7);
        found.sort();
        folders[..2].sort();
        assert_eq!(found, folders[..2]);

        let modified = || folders[2].metadata().unwrap().modified().unwrap();
        let before = modified();
        std::thread::sleep(std::time::Duration::from_millis(50));
        keep_longer(&folders[2]);
        assert!(modified() > before);
        assert!(std::fs::read_dir(&folders[2]).unwrap().next().is_none());
    }

    #[test]
    fn says_how_far_it_is() {
        assert_eq!(how_far(0, 0), "Getting it…");
        assert_eq!(how_far(0, 2048), "Getting it: 0% of 2 KB");
        assert_eq!(
            how_far(u64::MAX / 2, u64::MAX / 2 + 1).get(..15),
            Some("Getting it: 99%")
        );
    }

    #[test]
    fn apps_are_left_out_by_name() {
        let app = |name: &str| vec![name.to_string()];
        let list = "KeePassXC, signal.exe,1Password 8";
        for name in ["KeePassXC", "Signal", "1Password8"] {
            assert!(is_left_out(list, &app(name)), "{name}");
        }
        assert!(!is_left_out(list, &app("KeePass")));
        assert!(!is_left_out(list, &[]));
        assert!(!is_left_out(" , ", &app("")));
    }
}
