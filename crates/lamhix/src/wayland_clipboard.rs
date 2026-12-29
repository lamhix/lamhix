//! What other apps copy on Wayland, for the clipboard history. There an app can read the
//! clipboard only while it has the keyboard, except through the "data control" protocols
//! made for clipboard tools: the desktop then says when something is copied, and by which
//! kinds it can be had. sway, Hyprland and KDE have one of the two; GNOME has neither, so
//! there, and on X11, `x11_clipboard` does it.

use std::io::Read as _;
use std::os::fd::AsFd as _;
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::Duration;

use gpui::{ClipboardItem, Image, ImageFormat};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy as _, QueueHandle, delegate_noop, event_created_child,
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self as ext_device, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::{self as ext_offer, ExtDataControlOfferV1},
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self as wlr_device, ZwlrDataControlDeviceV1},
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_offer_v1::{self as wlr_offer, ZwlrDataControlOfferV1},
};

/// How long an app may take to hand over what it copied.
const PATIENCE: Duration = Duration::from_secs(2);
/// More than this is left alone.
pub const LARGEST: u64 = 64 * 1024 * 1024;
pub const TEXT: [&str; 4] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
];
pub const PICTURE: &str = "image/png";
/// Password managers offer this kind too, to say that it is one.
pub const SECRET: &str = "x-kde-passwordManagerHint";

/// What was copied last.
#[derive(Default)]
pub struct Copied {
    /// Goes up with every copy, once it was read.
    token: u32,
    secret: bool,
    item: Option<ClipboardItem>,
}

impl Copied {
    /// Something new was copied: `None` when it is neither text nor a picture.
    pub fn put(&mut self, item: Option<ClipboardItem>) {
        self.token = self.token.wrapping_add(1);
        self.secret = false;
        self.item = item;
    }

    pub fn put_secret(&mut self) {
        self.put(None);
        self.secret = true;
    }
}

/// Set once, when it is first asked for: `None` where the desktop can't do it.
static COPIED: OnceLock<Option<Arc<Mutex<Copied>>>> = OnceLock::new();

fn copied<T>(read: impl FnOnce(&Copied) -> T) -> Option<T> {
    let copied = COPIED.get_or_init(
        || match watch().or_else(|_| crate::x11_clipboard::watch()) {
            Ok(copied) => Some(copied),
            Err(err) => {
                log::info!("copies are seen only while Lamhix is open: {err:#}");
                None
            }
        },
    );
    Some(read(&copied.as_ref()?.lock().unwrap()))
}

/// Changes with every copy; `None` where that can't be told.
pub fn token() -> Option<u32> {
    copied(|copied| copied.token)
}

pub fn is_private() -> bool {
    copied(|copied| copied.secret).unwrap_or(false)
}

/// Text or a picture, whichever was copied.
pub fn read() -> Option<ClipboardItem> {
    copied(|copied| copied.item.clone()).flatten()
}

fn watch() -> anyhow::Result<Arc<Mutex<Copied>>> {
    anyhow::ensure!(crate::native::on_wayland(), "this is not Wayland");
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Watcher>(&connection)?;
    let handle = queue.handle();
    let seat: WlSeat = globals.bind(&handle, 1..=1, ())?;
    if let Ok(manager) = globals.bind::<ExtDataControlManagerV1, _, _>(&handle, 1..=1, ()) {
        manager.get_data_device(&seat, &handle, ());
    } else {
        globals
            .bind::<ZwlrDataControlManagerV1, _, _>(&handle, 1..=1, ())?
            .get_data_device(&seat, &handle, ());
    }
    // What is on the clipboard now comes with this answer. It is no new copy.
    let mut watcher = Watcher::default();
    queue.roundtrip(&mut watcher)?;
    watcher.changed = false;

    let copied = Arc::new(Mutex::new(Copied::default()));
    let shared = copied.clone();
    std::thread::Builder::new()
        .name("clipboard".into())
        .spawn(move || {
            if let Err(err) = watcher.run(&connection, &mut queue, &shared) {
                log::warn!("the clipboard is no longer watched: {err:#}");
            }
        })?;
    Ok(copied)
}

/// Something copied, which its app hands over in any of the kinds it named.
struct Offer {
    from: Protocol,
    kinds: Kinds,
}
enum Protocol {
    Ext(ExtDataControlOfferV1),
    Wlr(ZwlrDataControlOfferV1),
}
type Kinds = Arc<Mutex<Vec<String>>>;

impl Offer {
    fn receive(&self, kind: &str, connection: &Connection) -> anyhow::Result<Vec<u8>> {
        let (mut reader, writer) = std::io::pipe()?;
        match &self.from {
            Protocol::Ext(offer) => offer.receive(kind.into(), writer.as_fd()),
            Protocol::Wlr(offer) => offer.receive(kind.into(), writer.as_fd()),
        }
        connection.flush()?;
        drop(writer);
        // An app that hangs keeps only this thread waiting.
        let (done, answer) = mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let read = reader.by_ref().take(LARGEST + 1).read_to_end(&mut bytes);
            done.send(read.map(|_| bytes)).ok();
        });
        let bytes = answer.recv_timeout(PATIENCE)??;
        anyhow::ensure!(bytes.len() as u64 <= LARGEST, "it is too large");
        Ok(bytes)
    }
}
impl Drop for Offer {
    fn drop(&mut self) {
        match &self.from {
            Protocol::Ext(offer) => offer.destroy(),
            Protocol::Wlr(offer) => offer.destroy(),
        }
    }
}

#[derive(Default)]
struct Watcher {
    selection: Option<Offer>,
    changed: bool,
    finished: bool,
}

impl Watcher {
    fn run(
        mut self,
        connection: &Connection,
        queue: &mut EventQueue<Self>,
        copied: &Mutex<Copied>,
    ) -> anyhow::Result<()> {
        while !self.finished {
            queue.blocking_dispatch(&mut self)?;
            if !std::mem::take(&mut self.changed) {
                continue;
            }
            // Nothing is on it when the app that copied was closed.
            let Some(offer) = &self.selection else {
                continue;
            };
            let kinds = offer.kinds.lock().unwrap().clone();
            let secret = kinds.iter().any(|kind| kind == SECRET);
            if secret {
                copied.lock().unwrap().put_secret();
                continue;
            }
            let item = take(offer, &kinds, connection).unwrap_or_else(|err| {
                log::info!("could not read what was copied: {err:#}");
                None
            });
            copied.lock().unwrap().put(item);
        }
        anyhow::bail!("the desktop ended it")
    }
}

/// The text of what was copied, or the picture where there is none.
fn take(
    offer: &Offer,
    kinds: &[String],
    connection: &Connection,
) -> anyhow::Result<Option<ClipboardItem>> {
    if let Some(kind) = best_text(kinds) {
        let text = String::from_utf8_lossy(&offer.receive(kind, connection)?).into_owned();
        return Ok(Some(ClipboardItem::new_string(text)));
    }
    if kinds.iter().any(|kind| kind == PICTURE) {
        let bytes = offer.receive(PICTURE, connection)?;
        let image = Image::from_bytes(ImageFormat::PNG, bytes);
        return Ok(Some(ClipboardItem::new_image(&image)));
    }
    Ok(None)
}

fn best_text(kinds: &[String]) -> Option<&'static str> {
    TEXT.into_iter()
        .find(|text| kinds.iter().any(|kind| kind.eq_ignore_ascii_case(text)))
}

/// The two protocols say the same with different names.
macro_rules! protocol {
    ($name:ident, $manager:ty, $device:ty, $device_event:ident, $offer:ty, $offer_event:ident) => {
        delegate_noop!(Watcher: ignore $manager);

        impl Dispatch<$device, ()> for Watcher {
            fn event(
                watcher: &mut Self,
                _: &$device,
                event: $device_event::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match event {
                    $device_event::Event::Selection { id } => {
                        watcher.selection = id.map(|offer| Offer {
                            kinds: offer.data::<Kinds>().cloned().unwrap_or_default(),
                            from: Protocol::$name(offer),
                        });
                        watcher.changed = true;
                    }
                    // Text that is only selected.
                    $device_event::Event::PrimarySelection { id: Some(offer) } => offer.destroy(),
                    $device_event::Event::Finished => watcher.finished = true,
                    _ => {}
                }
            }

            event_created_child!(Watcher, $device, [
                $device_event::EVT_DATA_OFFER_OPCODE => ($offer, Kinds::default()),
            ]);
        }

        impl Dispatch<$offer, Kinds> for Watcher {
            fn event(
                _: &mut Self,
                _: &$offer,
                event: $offer_event::Event,
                kinds: &Kinds,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                if let $offer_event::Event::Offer { mime_type } = event {
                    kinds.lock().unwrap().push(mime_type);
                }
            }
        }
    };
}
protocol!(
    Ext,
    ExtDataControlManagerV1,
    ExtDataControlDeviceV1,
    ext_device,
    ExtDataControlOfferV1,
    ext_offer
);
protocol!(
    Wlr,
    ZwlrDataControlManagerV1,
    ZwlrDataControlDeviceV1,
    wlr_device,
    ZwlrDataControlOfferV1,
    wlr_offer
);
delegate_noop!(Watcher: ignore WlSeat);

impl Dispatch<WlRegistry, GlobalListContents> for Watcher {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as wayland_client::Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_read_in_the_kind_that_says_its_encoding() {
        let kinds = |names: &[&str]| {
            names
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<_>>()
        };
        let gtk = kinds(&["STRING", "text/plain", "text/plain;charset=UTF-8"]);
        assert_eq!(best_text(&gtk), Some("text/plain;charset=utf-8"));
        assert_eq!(best_text(&kinds(&["text/plain"])), Some("text/plain"));
        assert_eq!(best_text(&kinds(&["image/png", "text/html"])), None);
    }
}
