//! What other apps copy on X11, and on GNOME's Wayland, for the clipboard history. X11 says
//! when something is copied and lets any app ask for it. GNOME keeps that from Wayland apps
//! (see `wayland_clipboard`), but shares every copy with the X11 apps it still runs, so
//! Lamhix listens as one of those.

use std::sync::{Arc, Mutex};

use gpui::{ClipboardItem, Image, ImageFormat};
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, Property, WindowClass,
};
use x11rb::rust_connection::RustConnection;

use crate::wayland_clipboard::{Copied, LARGEST, PICTURE, SECRET, TEXT};

x11rb::atom_manager! {
    Atoms:
    AtomsCookie {
        CLIPBOARD,
        TARGETS,
        INCR,
        LAMHIX_COPIED,
    }
}

struct Watcher {
    x: RustConnection,
    window: u32,
    atoms: Atoms,
}

pub fn watch() -> anyhow::Result<Arc<Mutex<Copied>>> {
    let (x, screen) = x11rb::connect(None)?;
    let atoms = Atoms::new(&x)?.reply()?;
    // Never shown: answers come to a window.
    let window = x.generate_id()?;
    x.create_window(
        0,
        window,
        x.setup().roots[screen].root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        x11rb::COPY_FROM_PARENT,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )?
    .check()?;
    x.xfixes_query_version(5, 0)?.reply()?;
    x.xfixes_select_selection_input(
        window,
        atoms.CLIPBOARD,
        SelectionEventMask::SET_SELECTION_OWNER,
    )?
    .check()?;
    let copied = Arc::new(Mutex::new(Copied::default()));
    let shared = copied.clone();
    let watcher = Watcher { x, window, atoms };
    std::thread::Builder::new()
        .name("clipboard".into())
        .spawn(move || {
            if let Err(err) = watcher.run(&shared) {
                log::warn!("the clipboard is no longer watched: {err:#}");
            }
        })?;
    Ok(copied)
}

/// How far the question to the app that copied has come. One that never answers is
/// forgotten with the next copy.
enum Asked {
    Nothing,
    Kinds,
    /// The first of these, and then the others: some apps name kinds they then refuse.
    For(Vec<(&'static str, Atom)>),
    /// Large things come in pieces.
    Pieces(&'static str, Vec<u8>),
}

impl Watcher {
    fn run(&self, copied: &Mutex<Copied>) -> anyhow::Result<()> {
        let mut asked = Asked::Nothing;
        loop {
            match self.x.wait_for_event()? {
                Event::XfixesSelectionNotify(event) if event.owner != x11rb::NONE => {
                    self.ask(self.atoms.TARGETS)?;
                    asked = Asked::Kinds;
                }
                // The app does not have it in the kind it was asked for.
                Event::SelectionNotify(event) if event.property == x11rb::NONE => {
                    asked = match asked {
                        Asked::For(mut kinds) => {
                            kinds.remove(0);
                            self.ask_for(kinds)?
                        }
                        _ => Asked::Nothing,
                    };
                }
                Event::SelectionNotify(_) => {
                    asked = match asked {
                        Asked::Kinds => self.kinds(copied)?,
                        Asked::For(kinds) => {
                            let kind = kinds[0].0;
                            let (incoming, bytes) = self.take()?;
                            if incoming == self.atoms.INCR {
                                Asked::Pieces(kind, Vec::new())
                            } else {
                                copied.lock().unwrap().put(item(kind, bytes));
                                Asked::Nothing
                            }
                        }
                        other => other,
                    };
                }
                Event::PropertyNotify(event)
                    if event.atom == self.atoms.LAMHIX_COPIED
                        && event.state == Property::NEW_VALUE =>
                {
                    let (kind, mut all) = match asked {
                        Asked::Pieces(kind, all) => (kind, all),
                        other => {
                            asked = other;
                            continue;
                        }
                    };
                    let (_, piece) = self.take()?;
                    asked = if piece.is_empty() {
                        copied.lock().unwrap().put(item(kind, all));
                        Asked::Nothing
                    } else if (all.len() + piece.len()) as u64 > LARGEST {
                        log::info!("could not read what was copied: it is too large");
                        Asked::Nothing
                    } else {
                        all.extend(piece);
                        Asked::Pieces(kind, all)
                    };
                }
                _ => {}
            }
        }
    }

    fn ask(&self, kind: Atom) -> anyhow::Result<()> {
        self.x.convert_selection(
            self.window,
            self.atoms.CLIPBOARD,
            kind,
            self.atoms.LAMHIX_COPIED,
            x11rb::CURRENT_TIME,
        )?;
        self.x.flush()?;
        Ok(())
    }

    fn ask_for(&self, kinds: Vec<(&'static str, Atom)>) -> anyhow::Result<Asked> {
        let Some((_, first)) = kinds.first() else {
            return Ok(Asked::Nothing);
        };
        self.ask(*first)?;
        Ok(Asked::For(kinds))
    }

    /// The answer and what kind it is, off the window. That also asks for the next piece.
    fn take(&self) -> anyhow::Result<(Atom, Vec<u8>)> {
        let answer = self
            .x
            .get_property(
                true,
                self.window,
                self.atoms.LAMHIX_COPIED,
                AtomEnum::ANY,
                0,
                (LARGEST / 4) as u32,
            )?
            .reply()?;
        Ok((answer.type_, answer.value))
    }

    /// The kinds it can be had in have come: ask for the best.
    fn kinds(&self, copied: &Mutex<Copied>) -> anyhow::Result<Asked> {
        let answer = self
            .x
            .get_property(
                true,
                self.window,
                self.atoms.LAMHIX_COPIED,
                AtomEnum::ANY,
                0,
                4096,
            )?
            .reply()?;
        let atoms: Vec<Atom> = answer.value32().into_iter().flatten().collect();
        let mut names = Vec::new();
        for name in atoms.iter().map(|atom| self.x.get_atom_name(*atom)) {
            // An app may name kinds that don't exist.
            let name = name?.reply().map(|answer| answer.name).unwrap_or_default();
            names.push(String::from_utf8_lossy(&name).into_owned());
        }
        if names.iter().any(|name| name == SECRET) {
            copied.lock().unwrap().put_secret();
            return Ok(Asked::Nothing);
        }
        // Text before a picture of it, and the best kind of text first.
        let kinds = TEXT.iter().chain([&PICTURE]).filter_map(|kind| {
            let at = names
                .iter()
                .position(|name| name.eq_ignore_ascii_case(kind))?;
            Some((*kind, atoms[at]))
        });
        let kinds: Vec<_> = kinds.collect();
        if kinds.is_empty() {
            copied.lock().unwrap().put(None);
        }
        self.ask_for(kinds)
    }
}

fn item(kind: &str, bytes: Vec<u8>) -> Option<ClipboardItem> {
    Some(if kind == PICTURE {
        ClipboardItem::new_image(&Image::from_bytes(ImageFormat::PNG, bytes))
    } else {
        // X11's oldest kind of text is Latin-1.
        ClipboardItem::new_string(match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(text) => text.as_bytes().iter().map(|&byte| byte as char).collect(),
        })
    })
}
