//! Placing the window under the mouse by moving the mouse while two keys are held: left for
//! the left half, on for two thirds and a third, up to maximize, into a corner for a quarter,
//! down to put it back. Pure geometry; the app watches the keys and the pointer.

use crate::placement::{Placement, Rect, display_of, find};

/// The pairs of keys to choose from: as in settings.toml, and as shown.
pub const KEYS: &[(&str, &str)] = if cfg!(target_os = "macos") {
    &[
        ("", "Off"),
        ("Ctrl+Option", "Ctrl + Option"),
        ("Ctrl+Cmd", "Ctrl + Cmd"),
        ("Option+Cmd", "Option + Cmd"),
        ("Ctrl+Shift", "Ctrl + Shift"),
    ]
} else if cfg!(windows) {
    &[
        ("", "Off"),
        ("Ctrl+Alt", "Ctrl + Alt"),
        ("Ctrl+Super", "Ctrl + Win"),
        ("Alt+Super", "Alt + Win"),
        ("Ctrl+Shift", "Ctrl + Shift"),
    ]
} else {
    &[
        ("", "Off"),
        ("Ctrl+Alt", "Ctrl + Alt"),
        ("Ctrl+Super", "Ctrl + Super"),
        ("Alt+Super", "Alt + Super"),
        ("Ctrl+Shift", "Ctrl + Shift"),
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
    /// Two keys as in the settings; `None` where the setting is off or a mistake.
    pub fn parse(text: &str) -> Option<Self> {
        let mut held = Self::default();
        let mut count = 0;
        for key in text.split('+') {
            let key = match key.trim().to_lowercase().as_str() {
                "ctrl" | "control" => &mut held.ctrl,
                "alt" | "option" => &mut held.alt,
                "shift" => &mut held.shift,
                "super" | "win" | "cmd" | "command" => &mut held.command,
                _ => return None,
            };
            count += u32::from(!std::mem::replace(key, true));
        }
        (count == 2).then_some(held)
    }
}

/// How far the mouse has to go for a place, how far for two thirds of the screen, and how far
/// for a third, in pixels of a usual screen.
const NEAR: f32 = 36.;
const FURTHER: f32 = 230.;
const FURTHEST: f32 = 400.;
/// On a display it has just come to, the movement that brought it there goes on a little.
const ARRIVED: f32 = 90.;

/// A movement of the mouse with the keys held.
#[derive(Debug, Clone)]
pub struct Gesture {
    from: (i32, i32),
    display: usize,
    /// It came here from another display.
    arrived: bool,
    /// How many of the pixels it counts in are one of a usual screen.
    scale: f32,
}

impl Gesture {
    pub fn new(at: (i32, i32), displays: &[Rect], scale: f32) -> Self {
        Self {
            from: at,
            display: on(at, displays).unwrap_or(0),
            arrived: false,
            scale,
        }
    }

    /// What letting go here does; `None` too near to where it began.
    pub fn at(&mut self, at: (i32, i32), displays: &[Rect]) -> Option<Placement> {
        if let Some(display) = on(at, displays)
            && display != self.display
        {
            (self.from, self.display, self.arrived) = (at, display, true);
        }
        let far = |from: i32, to: i32| (to - from) as f32 / self.scale;
        let (x, y) = (far(self.from.0, at.0), far(self.from.1, at.1));
        let far = x.hypot(y);
        if far < if self.arrived { ARRIVED } else { NEAR } {
            return self.arrived.then_some(Placement::Center);
        }
        // Eight directions, clockwise from the right.
        let eighth = (y.atan2(x) / std::f32::consts::FRAC_PI_4).round() as i32;
        let id = match eighth.rem_euclid(8) {
            0 if far >= FURTHEST => "right3",
            0 if far >= FURTHER => "right23",
            0 => "right",
            1 => "bottomright",
            2 => return Some(Placement::Restore),
            3 => "bottomleft",
            4 if far >= FURTHEST => "left3",
            4 if far >= FURTHER => "left23",
            4 => "left",
            5 => "topleft",
            6 => "max",
            _ => "topright",
        };
        find(id).map(|position| position.placement)
    }

    /// The display it is on now, once it left the one it began on.
    pub fn other_display(&self) -> bool {
        self.arrived
    }
}

fn on((x, y): (i32, i32), displays: &[Rect]) -> Option<usize> {
    display_of(Rect::new(x, y, 1, 1), displays)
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

    fn at(by: (i32, i32), scale: f32) -> Option<Placement> {
        let from = (900, 500);
        let mut gesture = Gesture::new(from, &DISPLAYS, scale);
        gesture.at((from.0 + by.0, from.1 + by.1), &DISPLAYS)
    }

    fn named(id: &str) -> Option<Placement> {
        find(id).map(|position| position.placement)
    }

    #[test]
    fn each_direction_has_its_place() {
        for (by, id) in [
            ((-60, 5), "left"),
            ((-250, 20), "left23"),
            ((-450, -30), "left3"),
            ((60, 0), "right"),
            ((300, 0), "right23"),
            ((500, 0), "right3"),
            ((0, -60), "max"),
            ((-50, -50), "topleft"),
            ((50, -50), "topright"),
            ((-50, 50), "bottomleft"),
            ((50, 50), "bottomright"),
            ((0, 80), "restore"),
        ] {
            assert_eq!(at(by, 1.), named(id), "{id}");
        }
        assert_eq!(at((10, 10), 1.), None);
        // As far for the hand on a screen with twice the pixels.
        assert_eq!(at((-60, 0), 2.), None);
        assert_eq!(at((-250, 0), 2.), named("left"));
    }

    #[test]
    fn it_starts_over_on_another_display() {
        let mut gesture = Gesture::new((1800, 500), &DISPLAYS, 1.);
        assert_eq!(gesture.at((1900, 500), &DISPLAYS), named("right"));
        assert!(!gesture.other_display());
        // Just there: the window comes along, in the middle.
        assert_eq!(gesture.at((1930, 500), &DISPLAYS), named("center"));
        assert!(gesture.other_display());
        assert_eq!(gesture.at((1990, 500), &DISPLAYS), named("center"));
        assert_eq!(gesture.at((2040, 500), &DISPLAYS), named("right"));
        assert_eq!(gesture.at((1960, 380), &DISPLAYS), named("max"));
    }

    #[test]
    fn two_keys_are_read_as_written() {
        for (keys, _) in KEYS {
            assert_eq!(Held::parse(keys).is_some(), !keys.is_empty(), "{keys}");
        }
        let both = Held::parse("Ctrl+Win").unwrap();
        assert!(both.ctrl && both.command && !both.alt && !both.shift);
        for wrong in ["Ctrl", "Ctrl+Ctrl", "Ctrl+Alt+Shift", "Ctrl+K"] {
            assert_eq!(Held::parse(wrong), None, "{wrong}");
        }
    }
}
