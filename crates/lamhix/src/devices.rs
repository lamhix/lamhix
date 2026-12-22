//! Paired computers: what is copied here goes to them, and what is copied there is kept in
//! a list of its own. The clipboard itself stays as it is until you paste from that list.
//!
//! The connection is `lamhix_link`'s; this decides what is sent and keeps what arrives.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{App, AppContext as _, Global, Task};
use lamhix_core::clipboard::{Clip, History};
use lamhix_core::now_secs;
pub use lamhix_link::{Code, JoinError};
use lamhix_link::{Config, Device, Event, Link, PORT};

use crate::{clipboard_watch, config, native};

/// On by default only where private copies can be recognised.
const SHARE: bool = cfg!(any(windows, target_os = "macos"));

pub struct Devices {
    /// `None` if it couldn't start; the log says why.
    link: Option<Link>,
    /// By device, in the order they were paired.
    lists: Vec<(Device, History)>,
}
impl Global for Devices {}

/// A paired computer, for the lists and the settings screen.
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
    };
    devices.sync();
    cx.set_global(devices);
    cx.spawn(async move |cx| {
        while let Ok(event) = events.recv().await {
            cx.update(|cx| took_place(event, cx));
        }
    })
    .detach();
}

fn start(on_event: impl Fn(Event) + Send + Sync + 'static) -> anyhow::Result<Link> {
    let dir = lamhix_core::data_dir().ok_or_else(|| anyhow::anyhow!("no data folder"))?;
    // The test runs have two copies on one computer and stay off the network.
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

/// Where the copies of a device are kept.
fn list_path(device: &Device) -> Option<PathBuf> {
    // The start of its key, which is hex: enough to tell a few devices apart.
    let id = device.id.get(..16)?;
    Some(lamhix_core::data_dir()?.join(format!("clipboard-{id}.json")))
}

impl Devices {
    /// Have a list for each device that is paired now, and for no other.
    fn sync(&mut self) {
        let paired = self.link.as_ref().map(Link::devices).unwrap_or_default();
        self.lists.retain(|(device, _)| {
            let still = paired.iter().any(|(d, _)| d.id == device.id);
            if !still && let Some(path) = list_path(device) {
                let _ = std::fs::remove_file(path);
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

/// Something the link told.
fn took_place(event: Event, cx: &mut App) {
    cx.global_mut::<Devices>().sync();
    match event {
        Event::Changed => {}
        Event::Text { device, text, age } => {
            let lists = &mut cx.global_mut::<Devices>().lists;
            let Some((from, history)) = lists.iter_mut().find(|(d, _)| d.id == device) else {
                return;
            };
            log::info!("{} characters from {}", text.chars().count(), from.name);
            if history.push(Clip::text(text, now_secs().saturating_sub(age))) {
                save(&device, cx);
            }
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

// ---- the settings screen ---------------------------------------------------------------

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

/// The code shown for another computer to type.
pub fn code(cx: &App) -> Option<Code> {
    link(cx)?.code()
}

pub fn show_code(cx: &App) -> anyhow::Result<()> {
    let link = link(cx).ok_or_else(|| anyhow::anyhow!("see the log for why it can't"))?;
    let code = link.show_code()?;
    // The test runs type it into the other copy.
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

/// Looking for the computer whose code was typed; dropping it stops that.
pub struct Joining(Arc<AtomicBool>);

impl Drop for Joining {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Pair with the computer that shows the code in `typed`; gives its name.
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

/// Look for computers that aren't connected: the user is here and may be about to paste.
pub fn wake(cx: &App) {
    if any_paired(cx)
        && let Some(link) = link(cx)
    {
        link.wake();
    }
}

// ---- what is copied here ---------------------------------------------------------------

/// Whether what is copied here is sent now.
pub fn sharing(cx: &App) -> bool {
    any_paired(cx) && config::get(cx).share_copies.unwrap_or(SHARE)
}

/// Whether what is on the clipboard now may be sent: neither the app that copied it nor the
/// settings say it stays here.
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

/// Send copied text to the paired computers.
pub fn share(text: &str, cx: &App) {
    if let Some(link) = link(cx) {
        link.send(text);
    }
}

/// Whether `list` ("KeePassXC, Signal") has one of the names an app goes by.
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

/// Stop or go on sending, and say which.
pub fn toggle_sharing(cx: &mut App) {
    let on = !config::get(cx).share_copies.unwrap_or(SHARE);
    let saved = config::change(cx, |doc| {
        lamhix_core::preferences::set_bool(doc, "share_copies", on)
    });
    let (title, text) = match (saved, on) {
        (Err(err), _) => ("Could not change it".to_string(), format!("{err:#}")),
        (Ok(()), true) => (
            "Sharing what you copy".into(),
            "Your other computers get the text you copy here.".into(),
        ),
        (Ok(()), false) => (
            "Sharing is paused".into(),
            "What you copy stays on this computer until you turn it on again.".into(),
        ),
    };
    native::notify(title, text);
}

// ---- what is copied there --------------------------------------------------------------

/// What was copied on a paired computer, newest first.
pub fn clips<'a>(device: &str, cx: &'a App) -> &'a [Clip] {
    cx.try_global::<Devices>()
        .and_then(|devices| devices.lists.iter().find(|(d, _)| d.id == device))
        .map_or(&[], |(_, history)| history.clips())
}

/// The copy with this row id.
pub fn clip<'a>(id: &str, cx: &'a App) -> Option<&'a Clip> {
    let devices = cx.try_global::<Devices>()?;
    let mut clips = devices
        .lists
        .iter()
        .flat_map(|(_, history)| history.clips());
    clips.find(|clip| clip.id() == id)
}

/// The text copied last on any of them.
fn latest(cx: &App) -> Option<String> {
    let devices = cx.try_global::<Devices>()?;
    let newest = devices
        .lists
        .iter()
        .filter_map(|(_, history)| history.clips().first())
        .max_by_key(|clip| clip.at)?;
    Some(newest.text.clone())
}

/// Change the list a row is in, and save it.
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
    change(id, cx, |history| history.remove(id));
}

pub fn set_pinned(id: &str, pinned: bool, cx: &mut App) {
    change(id, cx, |history| history.set_pinned(id, pinned));
}

/// Forget what was copied on other computers, except what is pinned.
pub fn clear(cx: &mut App) {
    if !cx.has_global::<Devices>() {
        return;
    }
    let mut cleared = Vec::new();
    for (device, history) in &mut cx.global_mut::<Devices>().lists {
        history.clear();
        cleared.push(device.id.clone());
    }
    for device in cleared {
        save(&device, cx);
    }
}

/// Paste the text copied last on another computer.
pub fn paste_latest(cx: &mut App) {
    match latest(cx) {
        Some(text) => paste(text, cx),
        None => native::notify(
            "Nothing to paste".into(),
            "Nothing has been copied on your other computer since they were connected.".into(),
        ),
    }
}

/// Paste text from another computer into the app in front, and put back what was on the
/// clipboard: that stays what was copied here.
pub fn paste(text: String, cx: &mut App) {
    use std::time::Duration;
    clipboard_watch::pause(cx);
    cx.spawn(async move |cx| {
        // Until the app has the focus back.
        cx.background_executor()
            .timer(Duration::from_millis(120))
            .await;
        crate::launcher::keys_released(cx).await;
        let before = cx.update(native::save_clipboard);
        cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(text)));
        native::paste_keystroke();
        // It reads the clipboard when it gets to the key press.
        cx.background_executor()
            .timer(Duration::from_millis(400))
            .await;
        cx.update(|cx| {
            native::restore_clipboard(before, cx);
            clipboard_watch::resume(cx);
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::is_left_out;

    #[test]
    fn apps_are_left_out_by_name() {
        let app = |name: &str| vec![name.to_string()];
        let list = "KeePassXC, signal.exe,1Password 8";
        for name in ["KeePassXC", "Signal", "1Password8"] {
            assert!(is_left_out(list, &app(name)), "{name}");
        }
        assert!(!is_left_out(list, &app("KeePass")));
        assert!(!is_left_out(list, &[]));
        // An app without a name isn't on an empty list.
        assert!(!is_left_out(" , ", &app("")));
    }
}
