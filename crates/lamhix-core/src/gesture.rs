//! Placing a window with the mouse while some keys are held: at the left of the screen for the
//! left half, nearer the middle for two thirds, in a corner for a quarter, at the top for the
//! whole screen, at the bottom to put it back. Pure geometry; the app watches the keys and the
//! pointer.

use crate::placement::{Placement, Rect, display_of, find};

/// The keys to choose from, one or more: as in settings.toml, and as shown.
pub const KEYS: [(&str, &str); 4] = if cfg!(target_os = "macos") {
    [
        ("Ctrl", "Ctrl"),
        ("Option", "Option"),
        ("Shift", "Shift"),
        ("Cmd", "Cmd"),
    ]
} else if cfg!(windows) {
    [
        ("Ctrl", "Ctrl"),
        ("Alt", "Alt"),
        ("Shift", "Shift"),
        ("Super", "Win"),
    ]
} else {
    [
        ("Ctrl", "Ctrl"),
        ("Alt", "Alt"),
        ("Shift", "Shift"),
        ("Super", "Super"),
    ]
};

/// Which of Ctrl, Alt, Shift and Super (Win, Cmd) are down.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Held {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub command: bool,
}

impl Held {
    /// The keys as in the settings; `None` where the setting is off or a mistake.
    pub fn parse(text: &str) -> Option<Self> {
        let mut held = Self::default();
        for key in text.split('+') {
            let key = match key.trim().to_lowercase().as_str() {
                "ctrl" | "control" => &mut held.ctrl,
                "alt" | "option" => &mut held.alt,
                "shift" => &mut held.shift,
                "super" | "win" | "cmd" | "command" => &mut held.command,
                _ => return None,
            };
            *key = true;
        }
        Some(held)
    }

    /// Those that are down, as [`KEYS`] writes them.
    pub fn names(self) -> Vec<&'static str> {
        let down = [self.ctrl, self.alt, self.shift, self.command];
        let names = KEYS.iter().zip(down).filter(|(_, down)| *down);
        names.map(|((name, _), _)| *name).collect()
    }
}

/// How far the mouse has to go before this is about a window, in pixels of a usual screen.
const NEAR: f32 = 36.;
/// Where the display is divided, in parts of it: a side, two thirds, the middle, and the same
/// again on the right; above, between and below.
const ACROSS: [f32; 4] = [0.25, 0.4, 0.6, 0.75];
const DOWN: [f32; 2] = [0.25, 0.75];
/// How far past a line the mouse has to be, so that a place doesn't flicker on it.
const PAST: f32 = 0.015;

/// A movement of the mouse with the keys held. Where the mouse is on the display says where
/// the window goes; where it came from doesn't matter.
#[derive(Debug, Clone)]
pub struct Gesture {
    from: (i32, i32),
    /// How many of the pixels it counts in are one of a usual screen.
    scale: f32,
    /// The display and the part of it that the mouse was on, once it has moved.
    was: Option<(usize, usize, usize)>,
}

impl Gesture {
    pub fn new(from: (i32, i32), scale: f32) -> Self {
        Self {
            from,
            scale,
            was: None,
        }
    }

    /// What letting go here does; `None` while it hasn't really moved.
    pub fn at(&mut self, at: (i32, i32), displays: &[Rect]) -> Option<Placement> {
        let far = |from: i32, to: i32| (to - from) as f32 / self.scale;
        let moved = far(self.from.0, at.0).hypot(far(self.from.1, at.1));
        if self.was.is_none() && moved < NEAR {
            return None;
        }
        let on = display_of(Rect::new(at.0, at.1, 1, 1), displays)?;
        let display = displays[on];
        let part = |at: i32, from: i32, size: i32| (at - from) as f32 / size.max(1) as f32;
        let was = self.was.filter(|was| was.0 == on);
        let column = between(
            part(at.0, display.x, display.width),
            &ACROSS,
            was.map(|was| was.1),
        );
        let row = between(
            part(at.1, display.y, display.height),
            &DOWN,
            was.map(|was| was.2),
        );
        self.was = Some((on, column, row));
        let id = match (column, row) {
            (0, 0) => "topleft",
            (4, 0) => "topright",
            (_, 0) => "max",
            (0, 1) => "left",
            (1, 1) => "left23",
            // Of one size there, whatever the window had: letting go does what the shadow shows.
            (2, 1) => "reasonable",
            (3, 1) => "right23",
            (_, 1) => "right",
            (0, _) => "bottomleft",
            (4, _) => "bottomright",
            _ => return Some(Placement::Restore),
        };
        find(id).map(|position| position.placement)
    }
}

/// Between which of `lines` it is, staying where it `was` until it is well past the line.
fn between(at: f32, lines: &[f32], was: Option<usize>) -> usize {
    let is = |at: f32| lines.iter().filter(|line| at >= **line).count();
    match was {
        Some(was) if is(at) > was => is(at - PAST).max(was),
        Some(was) if is(at) < was => is(at + PAST).min(was),
        _ => is(at),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISPLAYS: [Rect; 2] = [
        Rect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        },
        Rect {
            x: 1920,
            y: 0,
            width: 1920,
            height: 1080,
        },
    ];

    fn named(id: &str) -> Option<Placement> {
        find(id).map(|position| position.placement)
    }

    #[test]
    fn each_part_of_the_display_has_its_place() {
        // From wherever it starts.
        for from in [(1850, 540), (60, 100), (900, 500)] {
            for (at, id) in [
                ((200, 540), "left"),
                ((600, 540), "left23"),
                ((960, 540), "reasonable"),
                ((1300, 540), "right23"),
                ((1700, 540), "right"),
                ((960, 100), "max"),
                ((600, 100), "max"),
                ((100, 100), "topleft"),
                ((1800, 100), "topright"),
                ((100, 1000), "bottomleft"),
                ((1800, 1000), "bottomright"),
                ((960, 1000), "restore"),
            ] {
                let mut gesture = Gesture::new(from, 1.);
                assert_eq!(gesture.at(at, &DISPLAYS), named(id), "{id} from {from:?}");
            }
        }
    }

    #[test]
    fn the_way_back_gives_the_same_places() {
        let mut gesture = Gesture::new((1880, 540), 1.);
        for (x, id) in [
            (1700, "right"),
            (960, "reasonable"),
            (100, "left"),
            (960, "reasonable"),
            (1700, "right"),
            (1880, "right"),
        ] {
            assert_eq!(gesture.at((x, 540), &DISPLAYS), named(id), "{x}");
        }
    }

    #[test]
    fn it_has_to_move_first() {
        let mut gesture = Gesture::new((900, 500), 1.);
        assert_eq!(gesture.at((910, 510), &DISPLAYS), None);
        // As far for the hand on a screen with twice the pixels.
        let mut gesture = Gesture::new((900, 500), 2.);
        assert_eq!(gesture.at((840, 500), &DISPLAYS), None);
        assert_eq!(gesture.at((820, 500), &DISPLAYS), named("reasonable"));
    }

    #[test]
    fn a_place_does_not_flicker_on_its_line() {
        // The line is at 480.
        let mut gesture = Gesture::new((100, 540), 1.);
        for (x, id) in [
            (470, "left"),
            (490, "left"),
            (520, "left23"),
            (470, "left23"),
            (440, "left"),
        ] {
            assert_eq!(gesture.at((x, 540), &DISPLAYS), named(id), "{x}");
        }
    }

    #[test]
    fn another_display_has_the_same_places() {
        let mut gesture = Gesture::new((1800, 540), 1.);
        assert_eq!(gesture.at((1900, 540), &DISPLAYS), named("right"));
        assert_eq!(gesture.at((1930, 540), &DISPLAYS), named("left"));
        assert_eq!(gesture.at((2880, 540), &DISPLAYS), named("reasonable"));
        assert_eq!(gesture.at((3800, 100), &DISPLAYS), named("topright"));
    }

    #[test]
    fn keys_are_read_as_written() {
        for (key, _) in KEYS {
            assert_eq!(Held::parse(key).unwrap().names(), [key]);
        }
        let all = KEYS.map(|(key, _)| key);
        assert_eq!(Held::parse(&all.join("+")).unwrap().names(), all);
        let both = Held::parse("Ctrl+Win").unwrap();
        assert!(both.ctrl && both.command && !both.alt && !both.shift);
        for wrong in ["", "Ctrl+", "K", "Ctrl+K"] {
            assert_eq!(Held::parse(wrong), None, "{wrong}");
        }
    }
}
