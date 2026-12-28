//! Windows on X11, the way the freedesktop.org specification (EWMH) has all window managers
//! do it. dwm knows only a part of that, and the rest is asked of X itself.

use std::path::PathBuf;

use anyhow::Context as _;
use lamhix_core::placement::{Rect, display_of};
use lamhix_core::workspaces::Display;
use x11rb::connection::Connection as _;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt as _, EventMask,
    MapState, Window,
};
use x11rb::rust_connection::RustConnection;

use super::{Desktop, Found, NO_DESKTOP};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        I3_SOCKET_PATH,
        UTF8_STRING,
        WM_CHANGE_STATE,
        WM_PROTOCOLS,
        WM_DELETE_WINDOW,
        _GTK_FRAME_EXTENTS,
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST,
        _NET_CLIENT_LIST_STACKING,
        _NET_CLOSE_WINDOW,
        _NET_CURRENT_DESKTOP,
        _NET_FRAME_EXTENTS,
        _NET_MOVERESIZE_WINDOW,
        _NET_NUMBER_OF_DESKTOPS,
        _NET_SUPPORTED,
        _NET_SUPPORTING_WM_CHECK,
        _NET_WM_DESKTOP,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_STATE,
        _NET_WM_STATE_FULLSCREEN,
        _NET_WM_STATE_HIDDEN,
        _NET_WM_STATE_MAXIMIZED_HORZ,
        _NET_WM_STATE_MAXIMIZED_VERT,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_STRUT,
        _NET_WM_STRUT_PARTIAL,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DIALOG,
        _NET_WM_WINDOW_TYPE_NORMAL,
        _NET_WM_WINDOW_TYPE_UTILITY,
    }
}

/// On every desktop.
const EVERYWHERE: u32 = u32::MAX;

pub struct X11 {
    x: RustConnection,
    root: Window,
    size: (i32, i32),
    atoms: Atoms,
    /// The window manager's name, where it tells.
    manager: String,
}

/// A window's place: what is seen of it, and what X calls its place.
struct Frame {
    seen: Rect,
    /// How much wider each side is seen than X says: left, right, top, bottom. Below zero
    /// for a window that draws its own shadow.
    around: [i32; 4],
    border: i32,
}

impl X11 {
    pub fn connect() -> anyhow::Result<Self> {
        let (x, screen) = x11rb::connect(None)?;
        let atoms = Atoms::new(&x)?.reply()?;
        let screen = &x.setup().roots[screen];
        let root = screen.root;
        let size = (
            i32::from(screen.width_in_pixels),
            i32::from(screen.height_in_pixels),
        );
        let mut this = Self {
            x,
            root,
            size,
            atoms,
            manager: String::new(),
        };
        if let Some(check) = this.numbers(root, atoms._NET_SUPPORTING_WM_CHECK).first() {
            this.manager = this.text(*check, atoms._NET_WM_NAME);
        }
        Ok(this)
    }

    pub fn i3_socket(&self) -> Option<PathBuf> {
        let path = self.text(self.root, self.atoms.I3_SOCKET_PATH);
        (!path.is_empty()).then(|| path.into())
    }

    fn is_dwm(&self) -> bool {
        self.manager.starts_with("dwm")
    }

    /// A property of 32-bit numbers; empty where the window has none or is gone.
    fn numbers(&self, window: Window, property: Atom) -> Vec<u32> {
        let ask = || -> anyhow::Result<Vec<u32>> {
            let property = self
                .x
                .get_property(false, window, property, AtomEnum::ANY, 0, 4096)?;
            let reply = property.reply()?;
            let numbers = reply.value32().map(Iterator::collect);
            Ok(numbers.unwrap_or_default())
        };
        ask().unwrap_or_default()
    }

    fn text(&self, window: Window, property: impl Into<Atom>) -> String {
        let property = property.into();
        let ask = || -> anyhow::Result<String> {
            let property = self
                .x
                .get_property(false, window, property, AtomEnum::ANY, 0, 1024)?;
            Ok(String::from_utf8_lossy(&property.reply()?.value).into())
        };
        ask().unwrap_or_default()
    }

    pub fn pid(&self, window: Window) -> Option<u32> {
        self.numbers(window, self.atoms._NET_WM_PID)
            .first()
            .copied()
    }

    fn supports(&self, message: Atom) -> bool {
        self.numbers(self.root, self.atoms._NET_SUPPORTED)
            .contains(&message)
    }

    fn active(&self) -> Option<Window> {
        self.numbers(self.root, self.atoms._NET_ACTIVE_WINDOW)
            .first()
            .copied()
            .filter(|window| *window != 0)
    }

    /// Ask the window manager something about a window.
    fn tell(&self, window: Window, message: Atom, data: [u32; 5]) -> anyhow::Result<()> {
        let event = ClientMessageEvent::new(32, window, message, data);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        self.x.send_event(false, self.root, mask, event)?;
        Ok(self.x.flush()?)
    }

    fn frame(&self, window: Window) -> anyhow::Result<Frame> {
        let geometry = self.x.get_geometry(window)?.reply()?;
        let at = self
            .x
            .translate_coordinates(window, self.root, 0, 0)?
            .reply()?;
        let border = i32::from(geometry.border_width);
        let sides = |property| -> [i32; 4] {
            let sides = self.numbers(window, property);
            let sides: Result<[u32; 4], _> = sides.try_into();
            sides.unwrap_or_default().map(|side| side as i32)
        };
        let shadow = sides(self.atoms._GTK_FRAME_EXTENTS);
        let mut around = sides(self.atoms._NET_FRAME_EXTENTS);
        for (side, shadow) in around.iter_mut().zip(shadow) {
            *side += border - shadow;
        }
        let [left, right, top, bottom] = around;
        Ok(Frame {
            seen: Rect::new(
                i32::from(at.dst_x) - left,
                i32::from(at.dst_y) - top,
                i32::from(geometry.width) + left + right,
                i32::from(geometry.height) + top + bottom,
            ),
            around,
            border,
        })
    }

    fn monitors(&self) -> anyhow::Result<Vec<Rect>> {
        let monitors = self
            .x
            .randr_get_monitors(self.root, true)?
            .reply()?
            .monitors;
        let mut all: Vec<Rect> = monitors
            .iter()
            .map(|monitor| {
                Rect::new(
                    monitor.x.into(),
                    monitor.y.into(),
                    monitor.width.into(),
                    monitor.height.into(),
                )
            })
            .collect();
        if all.is_empty() {
            all.push(Rect::new(0, 0, self.size.0, self.size.1));
        }
        Ok(all)
    }

    /// What bars keep for themselves, as an area at an edge of the whole screen.
    fn bars(&self) -> Vec<Rect> {
        let mut windows = self.numbers(self.root, self.atoms._NET_CLIENT_LIST);
        // Those the window manager leaves alone, its own bar among them.
        let children = self.x.query_tree(self.root).ok();
        if let Some(tree) = children.and_then(|asked| asked.reply().ok()) {
            windows.extend(tree.children);
        }
        let (width, height) = self.size;
        let mut bars = Vec::new();
        for window in windows {
            let mut strut = self.numbers(window, self.atoms._NET_WM_STRUT_PARTIAL);
            if strut.len() != 12 {
                strut = self.numbers(window, self.atoms._NET_WM_STRUT);
                strut.resize(4, 0);
                let (width, height) = (width as u32, height as u32);
                strut.extend([0, height, 0, height, 0, width, 0, width]);
            }
            let s: Vec<i32> = strut.into_iter().map(|it| it as i32).collect();
            if s[0] > 0 {
                bars.push(Rect::new(0, s[4], s[0], s[5] - s[4] + 1));
            }
            if s[1] > 0 {
                bars.push(Rect::new(width - s[1], s[6], s[1], s[7] - s[6] + 1));
            }
            if s[2] > 0 {
                bars.push(Rect::new(s[8], 0, s[9] - s[8] + 1, s[2]));
            }
            if s[3] > 0 {
                bars.push(Rect::new(s[10], height - s[3], s[11] - s[10] + 1, s[3]));
            }
            if self.is_dwm()
                && s[..4].iter().all(|side| *side == 0)
                && self.text(window, AtomEnum::WM_CLASS).starts_with("dwm\0")
                && self.is_shown(window)
                && let Ok(frame) = self.frame(window)
            {
                bars.push(frame.seen);
            }
        }
        bars
    }

    fn is_shown(&self, window: Window) -> bool {
        let asked = self.x.get_window_attributes(window).ok();
        asked
            .and_then(|asked| asked.reply().ok())
            .is_some_and(|its| its.map_state == MapState::VIEWABLE)
    }

    fn found(&self, window: Window, monitors: &[Rect], desktop: Option<u32>) -> Option<Found> {
        let atoms = &self.atoms;
        let kinds = self.numbers(window, atoms._NET_WM_WINDOW_TYPE);
        let ordinary = [
            atoms._NET_WM_WINDOW_TYPE_NORMAL,
            atoms._NET_WM_WINDOW_TYPE_DIALOG,
            atoms._NET_WM_WINDOW_TYPE_UTILITY,
        ];
        if !kinds.is_empty() && !kinds.iter().any(|kind| ordinary.contains(kind)) {
            return None;
        }
        let states = self.numbers(window, atoms._NET_WM_STATE);
        let is = |state: Atom| states.contains(&state);
        if is(atoms._NET_WM_STATE_SKIP_TASKBAR) {
            return None;
        }
        let frame = self.frame(window).ok()?.seen;
        let on = self.numbers(window, atoms._NET_WM_DESKTOP).first().copied();
        let elsewhere = on.is_some_and(|on| on != EVERYWHERE && Some(on) != desktop);
        // dwm has no desktops to tell of: it moves windows off the screen.
        let outside = !monitors.iter().any(|monitor| overlap(frame, *monitor));
        let title = self.text(window, atoms._NET_WM_NAME);
        Some(Found {
            id: window.into(),
            title: if title.is_empty() {
                self.text(window, AtomEnum::WM_NAME)
            } else {
                title
            },
            classes: self
                .text(window, AtomEnum::WM_CLASS)
                .split('\0')
                .map(Into::into)
                .collect(),
            pid: self.pid(window),
            frame: Some(frame),
            active: false,
            maximized: is(atoms._NET_WM_STATE_FULLSCREEN)
                || is(atoms._NET_WM_STATE_MAXIMIZED_HORZ) && is(atoms._NET_WM_STATE_MAXIMIZED_VERT),
            away: is(atoms._NET_WM_STATE_HIDDEN) || elsewhere || outside,
            tiled: false,
        })
    }

    /// dwm gives the keyboard to what is under the pointer: when that window moves away, the
    /// pointer goes along.
    fn keep_pointer(&self, from: Rect, to: Rect) -> anyhow::Result<()> {
        let pointer = self.x.query_pointer(self.root)?.reply()?;
        let at = Rect::new(pointer.root_x.into(), pointer.root_y.into(), 1, 1);
        if overlap(at, from) && !overlap(at, to) {
            self.point_at(to)?;
        }
        Ok(())
    }

    fn point_at(&self, window: Rect) -> anyhow::Result<()> {
        let (x, y) = (window.x + window.width / 2, window.y + window.height / 2);
        let none = x11rb::NONE;
        self.x
            .warp_pointer(none, self.root, 0, 0, 0, 0, x as i16, y as i16)?;
        Ok(self.x.flush()?)
    }

    /// Turn the maximised state on or off.
    fn maximize(&self, window: Window, on: bool) -> anyhow::Result<()> {
        let atoms = &self.atoms;
        let (wide, high) = (
            atoms._NET_WM_STATE_MAXIMIZED_HORZ,
            atoms._NET_WM_STATE_MAXIMIZED_VERT,
        );
        self.tell(window, atoms._NET_WM_STATE, [on.into(), wide, high, 2, 0])
    }
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

/// `display` without the bars at its edges.
fn without(display: Rect, bars: &[Rect]) -> Rect {
    let (mut left, mut top) = (display.x, display.y);
    let (mut right, mut bottom) = (display.x + display.width, display.y + display.height);
    for bar in bars.iter().filter(|bar| overlap(**bar, display)) {
        let (bar_right, bar_bottom) = (bar.x + bar.width, bar.y + bar.height);
        if bar.width >= bar.height {
            if bar.y <= display.y {
                top = top.max(bar_bottom);
            } else {
                bottom = bottom.min(bar.y);
            }
        } else if bar.x <= display.x {
            left = left.max(bar_right);
        } else {
            right = right.min(bar.x);
        }
    }
    if right <= left || bottom <= top {
        return display;
    }
    Rect::new(left, top, right - left, bottom - top)
}

impl Desktop for X11 {
    fn windows(&mut self) -> anyhow::Result<Vec<Found>> {
        let mut windows = self.numbers(self.root, self.atoms._NET_CLIENT_LIST_STACKING);
        if windows.is_empty() {
            windows = self.numbers(self.root, self.atoms._NET_CLIENT_LIST);
        }
        let desktop = self.numbers(self.root, self.atoms._NET_CURRENT_DESKTOP);
        let (monitors, active) = (self.monitors()?, self.active());
        let found = windows.into_iter().rev().filter_map(|window| {
            let mut found = self.found(window, &monitors, desktop.first().copied())?;
            found.active = Some(window) == active;
            Some(found)
        });
        Ok(found.collect())
    }

    fn displays(&mut self) -> anyhow::Result<Vec<Display>> {
        let bars = self.bars();
        let monitors = self.monitors()?.into_iter();
        Ok(monitors
            .map(|whole| Display {
                whole,
                work: without(whole, &bars),
            })
            .collect())
    }

    fn focus(&mut self, id: u64) -> anyhow::Result<()> {
        let window = id as Window;
        // As from a taskbar (2), which window managers don't refuse.
        let from = self.active().unwrap_or_default();
        let message = self.atoms._NET_ACTIVE_WINDOW;
        self.tell(window, message, [2, x11rb::CURRENT_TIME, from, 0, 0])?;
        if !self.is_dwm() {
            crate::x11_keyboard::give_next(window);
            return Ok(());
        }
        // dwm only marks its tag, unless it was built to do more. A window that is on the
        // screen it gives the keyboard to once the pointer is there.
        std::thread::sleep(std::time::Duration::from_millis(40));
        if self.active() == Some(window) {
            return Ok(());
        }
        let frame = self.frame(window)?.seen;
        if self
            .monitors()?
            .iter()
            .any(|monitor| overlap(frame, *monitor))
        {
            crate::x11_keyboard::give_to_pointed();
            self.point_at(frame)?;
        } else {
            crate::native::notify(
                "It is on another tag".into(),
                "dwm marks that tag in its bar. With the patch focusonnetactive, dwm goes there."
                    .into(),
            );
        }
        Ok(())
    }

    fn close(&mut self, id: u64) -> anyhow::Result<()> {
        let window = id as Window;
        if self.supports(self.atoms._NET_CLOSE_WINDOW) {
            return self.tell(
                window,
                self.atoms._NET_CLOSE_WINDOW,
                [x11rb::CURRENT_TIME, 2, 0, 0, 0],
            );
        }
        let ask = [self.atoms.WM_DELETE_WINDOW, x11rb::CURRENT_TIME, 0, 0, 0];
        let event = ClientMessageEvent::new(32, window, self.atoms.WM_PROTOCOLS, ask);
        self.x
            .send_event(false, window, EventMask::NO_EVENT, event)?;
        Ok(self.x.flush()?)
    }

    fn bring(&mut self, id: u64) -> anyhow::Result<()> {
        let window = id as Window;
        if let Some(desktop) = self
            .numbers(self.root, self.atoms._NET_CURRENT_DESKTOP)
            .first()
        {
            self.tell(window, self.atoms._NET_WM_DESKTOP, [*desktop, 2, 0, 0, 0])?;
        }
        let message = self.atoms._NET_ACTIVE_WINDOW;
        self.tell(window, message, [2, x11rb::CURRENT_TIME, 0, 0, 0])
    }

    fn put(&mut self, id: u64, to: Rect, maximized: bool) -> anyhow::Result<()> {
        let window = id as Window;
        let knows = self.supports(self.atoms._NET_WM_STATE_MAXIMIZED_VERT);
        if maximized && knows {
            return self.maximize(window, true);
        }
        if knows {
            self.maximize(window, false)?;
        }
        let Frame {
            seen,
            around: [left, right, top, bottom],
            border,
        } = self.frame(window)?;
        let width = (to.width - left - right).max(1) as u32;
        let height = (to.height - top - bottom).max(1) as u32;
        if self.supports(self.atoms._NET_MOVERESIZE_WINDOW) {
            // The place of the window itself rather than of its frame (gravity 10), all four
            // numbers, as from a taskbar.
            let flags = 10 | 0b1111 << 8 | 2 << 12;
            let (x, y) = ((to.x + left) as u32, (to.y + top) as u32);
            return self.tell(
                window,
                self.atoms._NET_MOVERESIZE_WINDOW,
                [flags, x, y, width, height],
            );
        }
        let (mut x, mut y) = (to.x + left - border, to.y + top - border);
        if self.is_dwm() {
            // It counts from the monitor that the window is on.
            let monitors = self.monitors()?;
            let on = display_of(seen, &monitors).context("there is no display")?;
            x -= monitors[on].x;
            y -= monitors[on].y;
            self.keep_pointer(seen, to)?;
        }
        let place = ConfigureWindowAux::new()
            .x(x)
            .y(y)
            .width(width)
            .height(height);
        self.x.configure_window(window, &place)?;
        Ok(self.x.flush()?)
    }

    fn unmaximize(&mut self, id: u64) -> anyhow::Result<()> {
        let window = id as Window;
        let full = self.atoms._NET_WM_STATE_FULLSCREEN;
        self.tell(window, self.atoms._NET_WM_STATE, [0, full, 0, 2, 0])?;
        self.maximize(window, false)
    }

    fn minimize(&mut self, id: u64) -> anyhow::Result<()> {
        anyhow::ensure!(!self.is_dwm(), "dwm has no minimized windows.");
        const ICONIC: u32 = 3;
        let message = self.atoms.WM_CHANGE_STATE;
        self.tell(id as Window, message, [ICONIC, 0, 0, 0, 0])
    }

    fn full_screen(&mut self, id: u64) -> anyhow::Result<()> {
        const TOGGLE: u32 = 2;
        let full = self.atoms._NET_WM_STATE_FULLSCREEN;
        self.tell(
            id as Window,
            self.atoms._NET_WM_STATE,
            [TOGGLE, full, 0, 2, 0],
        )
    }

    fn to_desktop(&mut self, id: u64, by: i32) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.is_dwm(),
            "dwm moves windows to other tags itself, with Mod+Shift and a number."
        );
        let number = |property| self.numbers(self.root, property).first().copied();
        let now = number(self.atoms._NET_CURRENT_DESKTOP).unwrap_or_default() as i32;
        let count = number(self.atoms._NET_NUMBER_OF_DESKTOPS).unwrap_or(1) as i32;
        anyhow::ensure!((0..count).contains(&(now + by)), NO_DESKTOP);
        let to = (now + by) as u32;
        let window = id as Window;
        self.tell(window, self.atoms._NET_WM_DESKTOP, [to, 2, 0, 0, 0])?;
        let current = self.atoms._NET_CURRENT_DESKTOP;
        self.tell(self.root, current, [to, x11rb::CURRENT_TIME, 0, 0, 0])?;
        // Asked while it is still changing desktops, a window manager may forget it.
        let message = self.atoms._NET_ACTIVE_WINDOW;
        for _ in 0..8 {
            std::thread::sleep(std::time::Duration::from_millis(40));
            if self.active() == Some(window) {
                break;
            }
            self.tell(window, message, [2, x11rb::CURRENT_TIME, 0, 0, 0])?;
        }
        Ok(())
    }

    fn why_not(&self) -> &'static str {
        if self.is_dwm() {
            "dwm keeps it in its layout. Make it float first (Mod+Shift+Space), then move it."
        } else {
            "The window manager keeps it there. Make it float first, then move it."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_leave_the_rest_of_their_display() {
        let left = Rect::new(0, 0, 1920, 1080);
        let right = Rect::new(1920, 0, 1280, 1024);
        let bars = [
            Rect::new(0, 0, 1920, 24),
            Rect::new(1920, 984, 1280, 40),
            Rect::new(0, 24, 60, 1056),
        ];
        assert_eq!(without(left, &bars), Rect::new(60, 24, 1860, 1056));
        assert_eq!(without(right, &bars), Rect::new(1920, 0, 1280, 984));
        assert_eq!(without(left, &[left]), left);
    }
}
