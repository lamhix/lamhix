//! Where windows go: "Left Half", "Center Third" and the rest, each a part of a screen's work
//! area. Pure geometry; the app moves the window.

use crate::items::{Action, Glyph, Item};

/// The sides of an [`Area`] count from 0 to this: halves, thirds, quarters and hundredths are
/// all whole numbers of it.
pub const WHOLE: i32 = 1200;

/// A part of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// The part from one side to another, in 24ths.
const fn area(left: i32, top: i32, right: i32, bottom: i32) -> Area {
    const STEP: i32 = WHOLE / 24;
    Area {
        left: left * STEP,
        top: top * STEP,
        right: right * STEP,
        bottom: bottom * STEP,
    }
}

impl Area {
    pub const ALL: Self = area(0, 0, 24, 24);

    /// Read "x y width height" in percent, as in the settings; nothing outside the screen.
    pub fn parse(text: &str) -> Option<Self> {
        let words = text.split([' ', ',', '%']).filter(|word| !word.is_empty());
        let numbers: Option<Vec<f64>> = words.map(|word| word.parse().ok()).collect();
        let [x, y, width, height] = numbers?[..] else {
            return None;
        };
        let part = |percent: f64| (percent * f64::from(WHOLE) / 100.).round() as i32;
        let area = Self {
            left: part(x),
            top: part(y),
            right: part(x + width),
            bottom: part(y + height),
        };
        area.is_on_screen().then_some(area)
    }

    fn is_on_screen(self) -> bool {
        // A tenth of the screen is about the least that shows anything.
        let fits = |from: i32, to: i32| from >= 0 && to <= WHOLE && to - from >= WHOLE / 10;
        fits(self.left, self.right) && fits(self.top, self.bottom)
    }

    /// The part a window at `window` takes of `work`, for a place of the user's own.
    pub fn of(window: Rect, work: Rect) -> Option<Self> {
        if work.width <= 0 || work.height <= 0 {
            return None;
        }
        // In whole percents, which is what the settings show.
        let part = |at: i32, from: i32, size: i32| {
            let percent = (f64::from(at - from) * 100. / f64::from(size)).round();
            (percent as i32).clamp(0, 100) * WHOLE / 100
        };
        let area = Self {
            left: part(window.x, work.x, work.width),
            top: part(window.y, work.y, work.height),
            right: part(window.x + window.width, work.x, work.width),
            bottom: part(window.y + window.height, work.y, work.height),
        };
        area.is_on_screen().then_some(area)
    }

    /// As in the settings: "x y width height" in percent.
    pub fn to_text(self) -> String {
        let percent = |part: i32| {
            let hundredths = part * 10_000 / WHOLE;
            match hundredths % 100 {
                0 => format!("{}", hundredths / 100),
                _ => format!("{}", f64::from(hundredths) / 100.),
            }
        };
        let (width, height) = (self.right - self.left, self.bottom - self.top);
        [self.left, self.top, width, height].map(percent).join(" ")
    }
}

/// What can be done with a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Placement {
    /// It takes this part of the screen.
    Area(Area),
    /// In the middle, as large as it is.
    Center,
    /// In the middle, in a size that is good to read in.
    Reasonable,
    AlmostMaximize,
    Maximize,
    Minimize,
    FullScreen,
    /// Back to where it was before Lamhix moved it.
    Restore,
    NextDisplay,
    PreviousDisplay,
    NextDesktop,
    PreviousDesktop,
}

/// Screen pixels: position and size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }

    /// Without `by` pixels on each side.
    fn inset(self, by: i32) -> Self {
        let by_x = by.clamp(0, self.width / 4);
        let by_y = by.clamp(0, self.height / 4);
        Self::new(
            self.x + by_x,
            self.y + by_y,
            self.width - 2 * by_x,
            self.height - 2 * by_y,
        )
    }
}

/// Room to leave, in pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Gaps {
    /// Between two windows.
    pub windows: i32,
    /// Between a window and the edge of the screen.
    pub screen: i32,
}

impl Gaps {
    /// For a screen whose pixels are this much smaller than usual ones.
    pub fn scaled(self, by: f32) -> Self {
        let scale = |gap: i32| (gap as f32 * by).round() as i32;
        Self {
            windows: scale(self.windows),
            screen: scale(self.screen),
        }
    }
}

/// Where a window at `current` goes in `work` (the screen minus taskbar or dock). What isn't
/// about its place, such as minimizing, leaves it where it is; for another display, `current`
/// is where it would be on it, see [`carried`].
pub fn place(placement: Placement, work: Rect, current: Rect, gaps: Gaps) -> Rect {
    use Placement::*;
    let room = work.inset(gaps.screen);
    let Rect {
        x,
        y,
        width: w,
        height: h,
    } = room;
    let (wide, high) = (current.width.min(w), current.height.min(h));
    let middle = |nw: i32, nh: i32| Rect::new(x + (w - nw) / 2, y + (h - nh) / 2, nw, nh);
    match placement {
        Area(area) => {
            // As if there were one more gap after the last window: then all parts of one
            // size are equally large.
            let side = |part: i32, from: i32, size: i32| {
                let whole = i64::from(size + gaps.windows);
                from + (whole * i64::from(part) / i64::from(WHOLE)) as i32
            };
            let (left, top) = (side(area.left, x, w), side(area.top, y, h));
            let right = side(area.right, x, w) - gaps.windows;
            let bottom = side(area.bottom, y, h) - gaps.windows;
            Rect::new(left, top, right - left, bottom - top)
        }
        Center => middle(wide, high),
        Reasonable => {
            // About as wide as a page with a list beside it, and never most of a large screen.
            let height = (h * 4 / 5).min(w * 3 / 5);
            middle((height * 7 / 5).min(w * 4 / 5), height)
        }
        AlmostMaximize => middle(w * 9 / 10, h * 9 / 10),
        // Without a gap it is maximized as by its own button.
        Maximize => room,
        NextDisplay | PreviousDisplay => {
            // Where it is now, but not over the edges.
            let left = current.x.clamp(x, x + w - wide);
            let top = current.y.clamp(y, y + h - high);
            Rect::new(left, top, wide, high)
        }
        Minimize | FullScreen | Restore | NextDesktop | PreviousDesktop => current,
    }
}

/// A window of one display on another: at the same part of it, and of the same part of its
/// size where it filled much of the first one.
pub fn carried(window: Rect, from: Rect, to: Rect) -> Rect {
    let size = |size: i32, from: i32, to: i32| {
        let filled = i64::from(size) * 10 >= i64::from(from) * 9;
        if filled { to } else { size.min(to) }
    };
    let (width, height) = (
        size(window.width, from.width, to.width),
        size(window.height, from.height, to.height),
    );
    // The room that is left on each side, shared as it was.
    let at = |at: i32, free: i32, to: i32, to_free: i32| {
        let part = if free > 0 {
            (f64::from(at) / f64::from(free)).clamp(0., 1.)
        } else {
            0.5
        };
        to + (part * f64::from(to_free)).round() as i32
    };
    Rect::new(
        at(
            window.x - from.x,
            from.width - window.width,
            to.x,
            to.width - width,
        ),
        at(
            window.y - from.y,
            from.height - window.height,
            to.y,
            to.height - height,
        ),
        width,
        height,
    )
}

/// What the same hotkey does when it is pressed again, `times` times: a half becomes two
/// thirds, then a third, then a half again. Others stay what they are.
pub fn again(placement: Placement, times: usize) -> Placement {
    let turns: &[Area] = match placement {
        Placement::Area(LEFT_HALF) => &[LEFT_HALF, area(0, 0, 16, 24), area(0, 0, 8, 24)],
        Placement::Area(RIGHT_HALF) => &[RIGHT_HALF, area(8, 0, 24, 24), area(16, 0, 24, 24)],
        Placement::Area(TOP_HALF) => &[TOP_HALF, area(0, 0, 24, 16), area(0, 0, 24, 8)],
        Placement::Area(BOTTOM_HALF) => &[BOTTOM_HALF, area(0, 8, 24, 24), area(0, 16, 24, 24)],
        _ => return placement,
    };
    Placement::Area(turns[times % turns.len()])
}

const LEFT_HALF: Area = area(0, 0, 12, 24);
const RIGHT_HALF: Area = area(12, 0, 24, 24);
const TOP_HALF: Area = area(0, 0, 24, 12);
const BOTTOM_HALF: Area = area(0, 12, 24, 24);

/// A command that does something with the window you were in.
pub struct Position {
    pub id: &'static str,
    /// The id of its command.
    pub command: &'static str,
    pub title: &'static str,
    /// Other words that find it.
    pub keywords: &'static [&'static str],
    pub placement: Placement,
}

/// Positions under one heading in the settings.
pub struct Group {
    pub title: &'static str,
    pub positions: &'static [Position],
}

/// The id of a command that places windows.
macro_rules! id {
    ($id:literal) => {
        [$id, concat!("layout:", $id)]
    };
}

const fn position(
    [id, command]: [&'static str; 2],
    title: &'static str,
    keywords: &'static [&'static str],
    placement: Placement,
) -> Position {
    Position {
        id,
        command,
        title,
        keywords,
        placement,
    }
}

const fn part(
    id: [&'static str; 2],
    title: &'static str,
    keywords: &'static [&'static str],
    [left, top, right, bottom]: [i32; 4],
) -> Position {
    position(
        id,
        title,
        keywords,
        Placement::Area(area(left, top, right, bottom)),
    )
}

/// All of them, as the settings list them.
pub const GROUPS: &[Group] = &[
    Group {
        title: "Halves",
        positions: &[
            part(
                id!("left"),
                "Left Half",
                &["left", "snap left"],
                [0, 0, 12, 24],
            ),
            part(
                id!("right"),
                "Right Half",
                &["right", "snap right"],
                [12, 0, 24, 24],
            ),
            part(id!("top"), "Top Half", &["top"], [0, 0, 24, 12]),
            part(id!("bottom"), "Bottom Half", &["bottom"], [0, 12, 24, 24]),
        ],
    },
    Group {
        title: "Corners",
        positions: &[
            part(
                id!("topleft"),
                "Top Left Quarter",
                &["corner", "upper left"],
                [0, 0, 12, 12],
            ),
            part(
                id!("topright"),
                "Top Right Quarter",
                &["corner", "upper right"],
                [12, 0, 24, 12],
            ),
            part(
                id!("bottomleft"),
                "Bottom Left Quarter",
                &["corner", "lower left"],
                [0, 12, 12, 24],
            ),
            part(
                id!("bottomright"),
                "Bottom Right Quarter",
                &["corner", "lower right"],
                [12, 12, 24, 24],
            ),
        ],
    },
    Group {
        title: "The whole screen",
        positions: &[
            position(
                id!("max"),
                "Maximize Window",
                &["maximize", "full", "fill"],
                Placement::Maximize,
            ),
            position(
                id!("almost"),
                "Almost Maximize",
                &["almost maximize"],
                Placement::AlmostMaximize,
            ),
            position(
                id!("fullscreen"),
                "Toggle Full Screen",
                &["full screen", "fullscreen"],
                Placement::FullScreen,
            ),
        ],
    },
    Group {
        title: "Size and place",
        positions: &[
            position(
                id!("center"),
                "Center Window",
                &["center", "centre"],
                Placement::Center,
            ),
            position(
                id!("reasonable"),
                "Reasonable Size",
                &["comfortable", "normal size"],
                Placement::Reasonable,
            ),
            position(
                id!("restore"),
                "Put Window Back",
                &["restore window", "previous size"],
                Placement::Restore,
            ),
            position(
                id!("min"),
                "Minimize Window",
                &["hide"],
                Placement::Minimize,
            ),
        ],
    },
    Group {
        title: "Thirds",
        positions: &[
            part(id!("left3"), "Left Third", &["first third"], [0, 0, 8, 24]),
            part(
                id!("center3"),
                "Center Third",
                &["middle third"],
                [8, 0, 16, 24],
            ),
            part(
                id!("right3"),
                "Right Third",
                &["last third"],
                [16, 0, 24, 24],
            ),
            part(
                id!("left23"),
                "Left Two Thirds",
                &["first two thirds"],
                [0, 0, 16, 24],
            ),
            part(
                id!("right23"),
                "Right Two Thirds",
                &["last two thirds"],
                [8, 0, 24, 24],
            ),
        ],
    },
    Group {
        title: "Displays and desktops",
        positions: &[
            position(
                id!("next"),
                "Next Display",
                &["next display", "other monitor", "move to screen"],
                Placement::NextDisplay,
            ),
            position(
                id!("previous"),
                "Previous Display",
                &["previous display", "other monitor"],
                Placement::PreviousDisplay,
            ),
            position(
                id!("nextdesktop"),
                "Move to Next Desktop",
                &["next workspace", "space"],
                Placement::NextDesktop,
            ),
            position(
                id!("previousdesktop"),
                "Move to Previous Desktop",
                &["previous workspace", "space"],
                Placement::PreviousDesktop,
            ),
        ],
    },
];

/// The one with this id, without `layout:`.
pub fn find(id: &str) -> Option<&'static Position> {
    all().find(|position| position.id == id)
}

/// What a placement is called.
pub fn title(placement: Placement) -> &'static str {
    all()
        .find(|position| position.placement == placement)
        .map_or("", |position| position.title)
}

/// What it does with the window, in the line under its name.
pub fn subtitle(placement: Placement) -> &'static str {
    use Placement::*;
    match placement {
        Area(_) => "Move the window you were in",
        Maximize => "Over the whole screen",
        AlmostMaximize => "Over nearly the whole screen",
        Center => "In the middle, as large as it is",
        Reasonable => "In the middle, in a size that is good to read in",
        FullScreen => "The window you were in, or back from it",
        Minimize => "Out of the way, until you open it again",
        Restore => "Where it was before Lamhix moved it",
        NextDisplay | PreviousDisplay => "The window you were in, to another display",
        NextDesktop | PreviousDesktop => "The window you were in, to another desktop",
    }
}

pub fn all() -> impl Iterator<Item = &'static Position> {
    GROUPS.iter().flat_map(|group| group.positions)
}

/// Screen, window and lighter parts of the drawings, on dark and on light.
const INK: &str = "#7d8f3f";

/// A drawing of what it does: the screen, and in it the place the window takes.
pub fn icon(placement: Placement) -> Glyph {
    // The screen's inside is 24 wide and 18 high, from 4, 7.
    let window = |area: Area| {
        let across = |part: i32| f64::from(part) * 24. / f64::from(WHOLE);
        let down = |part: i32| f64::from(part) * 18. / f64::from(WHOLE);
        format!(
            "<rect x='{:.2}' y='{:.2}' width='{:.2}' height='{:.2}' rx='1.6' fill='{INK}'/>",
            4.5 + across(area.left),
            7.5 + down(area.top),
            across(area.right - area.left) - 1.,
            down(area.bottom - area.top) - 1.,
        )
    };
    let lines = |path: &str, colour: &str| {
        format!(
            "<path d='{path}' fill='none' stroke='{colour}' stroke-width='2' \
             stroke-linecap='round' stroke-linejoin='round'/>"
        )
    };
    let ink = |path: &str| lines(path, INK);
    // On top of a window.
    let light = |path: &str| lines(path, "#fbfbf3");
    let inside = match placement {
        Placement::Area(area) => window(area),
        Placement::Maximize => window(Area::ALL),
        Placement::AlmostMaximize => window(area(2, 2, 22, 22)),
        Placement::Center => window(area(6, 6, 18, 18)),
        Placement::Reasonable => window(area(4, 3, 20, 21)) + &light("M12 13h8M12 16h8M12 19h4"),
        Placement::Minimize => {
            window(area(7, 18, 17, 24)) + &ink("M16 10v5.500M13.500 13.200l2.500 2.500 2.500-2.500")
        }
        Placement::FullScreen => ink("M8 14v-3h4M20 11h4v3M24 18v3h-4M12 21h-4v-3"),
        Placement::Restore => {
            ink("M11 11.500l-3 3 3 3M8.500 14.500h10a3.300 3.300 0 0 1 0 6.500h-4")
        }
        Placement::NextDisplay | Placement::PreviousDisplay => {
            let next = placement == Placement::NextDisplay;
            let arrow = if next {
                "M11 16h10M18 13l3 3-3 3"
            } else {
                "M21 16h-10M14 13l-3 3 3 3"
            };
            return framed(
                &ink(arrow),
                "<path d='M6 28.500h20' stroke='#7d8f3f' stroke-width='2' stroke-linecap='round'/>",
            );
        }
        Placement::NextDesktop | Placement::PreviousDesktop => {
            let next = placement == Placement::NextDesktop;
            let (full, empty) = if next { (18., 5.5) } else { (5.5, 18.) };
            format!(
                "<rect x='{full}' y='11' width='8.500' height='10' rx='1.600' fill='{INK}'/>\
                 <rect x='{empty}' y='11' width='8.500' height='10' rx='1.600' fill='{INK}' fill-opacity='.35'/>"
            )
        }
    };
    framed(&inside, "")
}

fn framed(inside: &str, below: &str) -> Glyph {
    Glyph::Svg(
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'>\
             <rect x='2' y='5' width='28' height='22' rx='4.500' fill='{INK}' fill-opacity='.16' \
             stroke='{INK}' stroke-opacity='.55' stroke-width='1.400'/>{inside}{below}</svg>"
        )
        .into(),
    )
}

/// What this system lets a program do with windows of others.
pub fn is_possible(placement: Placement) -> bool {
    // Windows and macOS keep moving a window between desktops to themselves.
    !matches!(
        placement,
        Placement::NextDesktop | Placement::PreviousDesktop
    ) || cfg!(all(unix, not(target_os = "macos")))
}

/// The hotkeys that one button in the settings gives to those without one: by id, and as in
/// the settings. On Linux the desktops have the arrows with two keys for themselves, so there
/// all of them are pressed in two steps.
pub fn ready_hotkeys() -> Vec<(&'static str, String)> {
    let (keys, first) = if cfg!(target_os = "macos") {
        ("Ctrl+Option", "Ctrl+Option+W")
    } else {
        ("Ctrl+Alt", "Ctrl+Alt+W")
    };
    let arrows = [
        ("left", "ArrowLeft"),
        ("right", "ArrowRight"),
        ("top", "ArrowUp"),
        ("bottom", "ArrowDown"),
        ("max", "Enter"),
        ("restore", "Backspace"),
    ];
    // The corners are where they are on the keyboard, and the thirds between them.
    let letters = [
        ("topleft", "Q"),
        ("topright", "E"),
        ("left3", "A"),
        ("center3", "S"),
        ("right3", "D"),
        ("bottomleft", "Z"),
        ("bottomright", "C"),
        ("center", "X"),
        ("almost", "W"),
        ("reasonable", "R"),
        ("fullscreen", "F"),
        ("min", "M"),
        ("next", "N"),
    ];
    let direct = cfg!(any(windows, target_os = "macos"));
    let arrows = arrows.into_iter().map(|(id, key)| (id, key, direct));
    let letters = letters.into_iter().map(|(id, key)| (id, key, false));
    arrows
        .chain(letters)
        .filter_map(|(id, key, direct)| {
            let keys = if direct {
                format!("{keys}+{key}")
            } else {
                format!("{first}{}{key}", crate::shortcuts::THEN)
            };
            Some((find(id)?.command, keys))
        })
        .collect()
}

/// Ids of the user's own places start with this.
pub const OWN: &str = "place:";

/// A place of the user's own, `text` as in the settings.
pub fn own(name: &str, text: &str) -> Option<Item> {
    let placement = Placement::Area(Area::parse(text)?);
    let action = Action::Run(crate::commands::Command::Place(placement));
    let item = Item::new(format!("{OWN}{name}"), name, action);
    Some(
        item.kind("Command")
            .subtitle(subtitle(placement))
            .glyph(icon(placement))
            .highlighted(),
    )
}

/// The user's own places that `query` finds, with how well.
pub fn matching(
    searcher: &mut crate::search::Searcher,
    query: &str,
    places: &std::collections::BTreeMap<String, String>,
    frecency: &crate::frecency::Frecency,
    now: u64,
) -> Vec<(Item, f32)> {
    let found = places.iter().filter_map(|(name, text)| {
        let item = own(name, text)?;
        let score = searcher.score(query, [name.as_str()], &item.id, frecency, now)?;
        Some((item, score))
    });
    found.collect()
}

/// A window as it is before something is done with it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Now {
    pub window: u64,
    /// Where it is on the screen.
    pub seen: Rect,
    /// Where it is once it isn't maximized any more; the same for one that isn't.
    pub frame: Rect,
    pub maximized: bool,
    /// How many of its pixels are one in the settings.
    pub scale: f32,
}

/// What to do with a window, and with what in mind.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Order {
    pub placement: Placement,
    pub gaps: Gaps,
    /// The same one again takes the next size, see [`again`].
    pub cycles: bool,
    /// This window; the one you were in otherwise.
    pub window: Option<u64>,
    /// On the display with this point; the one it is on otherwise.
    pub on: Option<(i32, i32)>,
    /// With [`Placement::Restore`]: to this place, maximized or not, rather than to where
    /// it was before all of the moves.
    pub back: Option<(Rect, bool)>,
}

impl Order {
    pub fn new(placement: Placement) -> Self {
        Self {
            placement,
            gaps: Gaps::default(),
            cycles: false,
            window: None,
            on: None,
            back: None,
        }
    }
}

/// What the system is told to do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// Move it there; `maximized` as by its own button, once it is on that display.
    Put {
        to: Rect,
        maximized: bool,
    },
    Minimize,
    FullScreen,
    /// So many desktops on.
    Desktop(i32),
}

#[derive(Clone)]
struct Moved {
    before: Rect,
    maximized: bool,
    /// Where it was put, and by what.
    after: Rect,
    by: Placement,
    times: usize,
}

/// Remembers the windows that were moved, to put them back.
#[derive(Clone, Default)]
pub struct Memory(Vec<(u64, Moved)>);

/// No more than so many windows are remembered.
const MOST: usize = 200;

impl Memory {
    /// What `order` comes to for a window. The reason, where nothing can be done.
    pub fn decide(
        &mut self,
        order: &Order,
        now: &Now,
        displays: &[Rect],
        works: &[Rect],
    ) -> Result<Step, &'static str> {
        use Placement::*;
        let known = self.0.iter().position(|(window, _)| *window == now.window);
        let gaps = order.gaps.scaled(now.scale);
        let on = order.on.and_then(|(x, y)| {
            let point = Rect::new(x, y, 1, 1);
            display_of(point, displays)
        });
        let here = display_of(now.frame, displays).ok_or("There is no display.")?;
        let on = on.unwrap_or(here);
        let put = |to: Rect| Step::Put {
            to,
            maximized: false,
        };
        let mut times = 0;
        let step = match order.placement {
            Minimize => return Ok(Step::Minimize),
            FullScreen => return Ok(Step::FullScreen),
            NextDesktop => return Ok(Step::Desktop(1)),
            PreviousDesktop => return Ok(Step::Desktop(-1)),
            Restore if let Some((to, maximized)) = order.back => {
                if let Some(at) = known {
                    let moved = &mut self.0[at].1;
                    if near(moved.before, to) {
                        self.0.remove(at);
                    } else {
                        (moved.after, moved.by, moved.times) = (to, Restore, 0);
                    }
                }
                return Ok(Step::Put { to, maximized });
            }
            Restore => {
                let known = known.ok_or("Lamhix hasn't moved this window.")?;
                let (_, moved) = self.0.remove(known);
                return Ok(Step::Put {
                    to: moved.before,
                    maximized: moved.maximized,
                });
            }
            NextDisplay | PreviousDisplay => {
                let count = works.len();
                if count < 2 {
                    return Err("There is only one display.");
                }
                let by = if order.placement == NextDisplay {
                    1
                } else {
                    count - 1
                };
                let to = (here + by) % count;
                let there = carried(now.frame, works[here], works[to]);
                Step::Put {
                    to: place(order.placement, works[to], there, gaps),
                    maximized: now.maximized,
                }
            }
            Maximize if gaps.screen == 0 => Step::Put {
                to: works[on],
                maximized: true,
            },
            placement => {
                let known = known.map(|at| &self.0[at].1);
                if let Some(moved) = known.filter(|_| order.cycles)
                    && moved.by == placement
                    && near(moved.after, now.seen)
                {
                    times = moved.times + 1;
                }
                let current = if on == here {
                    now.frame
                } else {
                    carried(now.frame, works[here], works[on])
                };
                put(place(again(placement, times), works[on], current, gaps))
            }
        };
        let Step::Put { to, .. } = step else {
            return Ok(step);
        };
        // Moved by Lamhix before and not by the user since: it goes back to the start.
        let (before, maximized) = match known.map(|at| self.0.remove(at).1) {
            Some(moved) if near(moved.after, now.seen) => (moved.before, moved.maximized),
            _ => (now.frame, now.maximized),
        };
        let moved = Moved {
            before,
            maximized,
            after: to,
            by: order.placement,
            times,
        };
        self.0.push((now.window, moved));
        if self.0.len() > MOST {
            self.0.remove(0);
        }
        Ok(step)
    }

    /// Where a window really came to be: some keep to steps of their own, as terminals do.
    pub fn came_to(&mut self, window: u64, frame: Rect) {
        if let Some((_, moved)) = self.0.iter_mut().find(|(known, _)| *known == window) {
            moved.after = frame;
        }
    }

    /// Where `order` would put a window, without doing it.
    pub fn preview(
        &self,
        order: &Order,
        now: &Now,
        displays: &[Rect],
        works: &[Rect],
    ) -> Option<Rect> {
        match self.clone().decide(order, now, displays, works) {
            Ok(Step::Put { to, .. }) => Some(to),
            _ => None,
        }
    }

    /// Whether there is something to put back.
    pub fn knows(&self, window: u64) -> bool {
        self.0.iter().any(|(known, _)| *known == window)
    }
}

/// Where a window goes that came out as `is` in `place`, as it can't be that small: to the
/// side of the screen that the place is nearer to, and all of it on the screen.
pub fn kept_on(is: Rect, place: Rect, work: Rect) -> Rect {
    // Along one side: the window's length, then where place and screen begin and how long.
    let along = |long: i32, (from, size): (i32, i32), (start, whole): (i32, i32)| {
        if long <= size {
            return from;
        }
        let (before, after) = (from - start, start + whole - from - size);
        let from = match before - after {
            -2..=2 => from + (size - long) / 2,
            ..-2 => from,
            _ => from + size - long,
        };
        from.min(start + whole - long).max(start)
    };
    let (across, down) = ((work.x, work.width), (work.y, work.height));
    Rect {
        x: along(is.width, (place.x, place.width), across),
        y: along(is.height, (place.y, place.height), down),
        ..is
    }
}

pub fn near(a: Rect, b: Rect) -> bool {
    let near = |a: i32, b: i32| (a - b).abs() <= 2;
    near(a.x, b.x) && near(a.y, b.y) && near(a.width, b.width) && near(a.height, b.height)
}

/// Which of `displays` a window is on: the one with most of it, or the nearest where it is
/// on none.
pub fn display_of(window: Rect, displays: &[Rect]) -> Option<usize> {
    // How far two ranges overlap; below zero, how far apart they are.
    let shared = |a: i32, a_len: i32, b: i32, b_len: i32| -> i64 {
        i64::from((a + a_len).min(b + b_len)) - i64::from(a.max(b))
    };
    let fit = |display: &Rect| {
        let across = shared(window.x, window.width, display.x, display.width);
        let down = shared(window.y, window.height, display.y, display.height);
        if across > 0 && down > 0 {
            across * down
        } else {
            across.min(0) + down.min(0)
        }
    };
    (0..displays.len()).max_by_key(|i| fit(&displays[*i]))
}

/// Where the top edge of the launcher can rest on a screen, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LauncherTop {
    usual: f32,
    lowest: f32,
    highest: f32,
}

impl LauncherTop {
    /// How far one press of an arrow key goes, in percent.
    pub const STEP: u32 = 5;

    /// Usually it is on the screen's middle line, so the search field sits where the eye
    /// already is and the results open downwards. Pulled up only as far as needed to keep
    /// `margin` between the window and the dock or taskbar (the bottom of the visible part,
    /// the screen minus those), and never above its top (the menu bar).
    pub fn new(
        (screen_top, screen_height): (f32, f32),
        (visible_top, visible_height): (f32, f32),
        window_height: f32,
        margin: f32,
    ) -> Self {
        let middle = screen_top + screen_height / 2.;
        let lowest = visible_top + visible_height - window_height - margin;
        Self {
            usual: middle.min(lowest).max(visible_top),
            lowest: lowest.max(visible_top),
            highest: (visible_top + margin).min(lowest).max(visible_top),
        }
    }

    /// `level`: in percent from the lowest place to the highest, or the usual place.
    pub fn at(&self, level: Option<u32>) -> f32 {
        let Some(level) = level else {
            return self.usual;
        };
        let up = level.min(100) as f32 / 100.;
        (self.lowest - (self.lowest - self.highest) * up).round()
    }

    /// The level that is closest to the usual place.
    pub fn usual_level(&self) -> u32 {
        let room = self.lowest - self.highest;
        match room > 0. {
            true => ((self.lowest - self.usual) / room * 100.).round() as u32,
            false => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The place of the command with this id.
    fn at(id: &str) -> Placement {
        all().find(|position| position.id == id).unwrap().placement
    }

    fn put(id: &str, work: Rect) -> Rect {
        place(at(id), work, WINDOW, Gaps::default())
    }

    #[test]
    fn one_that_is_too_large_for_its_place_stays_on_the_screen() {
        let kept = |place: Rect, width: i32, height: i32| {
            let kept = kept_on(Rect::new(place.x, place.y, width, height), place, WORK);
            assert_eq!((kept.width, kept.height), (width, height));
            (kept.x, kept.y)
        };
        // The last square of the first row: at the right edge.
        assert_eq!(kept(Rect::new(1760, 0, 160, 173), 500, 600), (1420, 0));
        assert_eq!(kept(Rect::new(0, 867, 160, 173), 500, 600), (0, 440));
        // With a gap around it, the gap stays.
        assert_eq!(kept(Rect::new(1752, 8, 160, 165), 500, 600), (1412, 8));
        assert_eq!(kept(Rect::new(640, 0, 640, 1040), 800, 1040), (560, 0));
        // A little smaller, as a terminal: it begins where the place does.
        assert_eq!(kept(Rect::new(960, 0, 960, 1040), 951, 1030), (960, 0));
        assert_eq!(kept(Rect::new(1760, 0, 160, 173), 2400, 600), (0, 0));
    }

    const WORK: Rect = Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1040,
    };
    const WINDOW: Rect = Rect {
        x: 100,
        y: 100,
        width: 800,
        height: 600,
    };

    #[test]
    fn halves_and_thirds_tile_the_work_area() {
        assert_eq!(put("left", WORK), Rect::new(0, 0, 960, 1040));
        assert_eq!(put("right", WORK), Rect::new(960, 0, 960, 1040));
        assert_eq!(put("bottom", WORK), Rect::new(0, 520, 1920, 520));
        assert_eq!(put("center3", WORK), Rect::new(640, 0, 640, 1040));
        assert_eq!(put("right23", WORK), Rect::new(640, 0, 1280, 1040));
    }

    #[test]
    fn odd_sizes_leave_no_gap() {
        let work = Rect::new(-1280, 30, 1281, 1001);
        let left = put("left", work);
        let right = put("right", work);
        assert_eq!(left.x + left.width, right.x);
        assert_eq!(right.x + right.width, work.x + work.width);
        let thirds = ["left3", "center3", "right3"].map(|id| put(id, work));
        assert_eq!(thirds[0].x + thirds[0].width, thirds[1].x);
        assert_eq!(thirds[2].x + thirds[2].width, work.x + work.width);
    }

    #[test]
    fn center_keeps_the_size_and_fits_it() {
        assert_eq!(put("center", WORK), Rect::new(560, 220, 800, 600));
        let huge = Rect::new(0, 0, 4000, 3000);
        assert_eq!(place(Placement::Center, WORK, huge, Gaps::default()), WORK);
        assert_eq!(put("almost", WORK), Rect::new(96, 52, 1728, 936));
    }

    #[test]
    fn a_window_is_on_the_display_with_most_of_it() {
        let displays = [
            Rect::new(-1280, 0, 1280, 800),
            Rect::new(0, 0, 1920, 1080),
            Rect::new(1920, 0, 1000, 1000),
        ];
        assert_eq!(display_of(WINDOW, &displays), Some(1));
        let across = Rect::new(-600, 100, 1000, 600);
        assert_eq!(display_of(across, &displays), Some(0));
        let lost = Rect::new(5000, 100, 300, 300);
        assert_eq!(display_of(lost, &displays), Some(2));
        assert_eq!(display_of(WINDOW, &[]), None);
    }

    fn launcher_top(top: f32, height: f32, visible_top: f32, visible_height: f32) -> f32 {
        LauncherTop::new((top, height), (visible_top, visible_height), 468., 8.).at(None)
    }

    #[test]
    fn the_launcher_goes_from_the_bottom_to_the_top() {
        let top = LauncherTop::new((0., 1080.), (25., 985.), 468., 8.);
        let at = [0, 50, 100, 300].map(|level| top.at(Some(level)));
        assert_eq!(at, [534., 284., 33., 33.]);
        assert_eq!(top.usual_level(), 0);
        // On a high screen the usual place isn't the lowest.
        let top = LauncherTop::new((0., 2160.), (0., 2112.), 468., 8.);
        assert_eq!(top.usual_level(), 34);
        assert!((top.at(Some(34)) - top.at(None)).abs() < 10.);
        // No room to move.
        let top = LauncherTop::new((0., 480.), (0., 440.), 468., 8.);
        assert_eq!((top.at(Some(70)), top.usual_level()), (0., 0));
    }

    #[test]
    fn launcher_top_sits_on_the_middle_line() {
        // Windows, 1920 x 1080 with a 48 px taskbar.
        assert_eq!(launcher_top(0., 1080., 0., 1032.), 540.);
        // macOS, 1920 x 1080 with a 25 px menu bar and a 70 px dock: 6 px short of the
        // middle, so the window stays clear of the dock.
        assert_eq!(launcher_top(0., 1080., 25., 985.), 534.);
    }

    #[test]
    fn launcher_top_keeps_clear_of_the_dock() {
        // A 14-inch MacBook: 982 points high, menu bar 38, dock 75. The middle (491) would
        // put the bottom under the dock, so it moves up just enough.
        assert_eq!(launcher_top(0., 982., 38., 869.), 431.);
    }

    #[test]
    fn launcher_top_never_goes_above_the_menu_bar() {
        assert_eq!(launcher_top(0., 600., 25., 520.), 69.);
        assert_eq!(launcher_top(0., 500., 25., 420.), 25.);
    }

    #[test]
    fn launcher_top_follows_a_screen_that_does_not_start_at_zero() {
        // A second screen above the main one.
        assert_eq!(launcher_top(-1080., 1080., -1080., 1080.), -540.);
    }

    #[test]
    fn gaps_are_the_same_between_windows_and_at_the_edges() {
        let gaps = Gaps {
            windows: 10,
            screen: 20,
        };
        let put = |id: &str| place(at(id), WORK, WINDOW, gaps);
        let (left, right) = (put("left"), put("right"));
        assert_eq!((left.x, left.y, left.height), (20, 20, 1000));
        assert_eq!(right.x - (left.x + left.width), 10);
        assert_eq!(right.x + right.width, 1900);
        let (top, bottom) = (put("topleft"), put("bottomleft"));
        assert_eq!(bottom.y - (top.y + top.height), 10);
        assert_eq!(put("max"), Rect::new(20, 20, 1880, 1000));
    }

    #[test]
    fn a_place_of_your_own_is_read_in_percent() {
        let area = Area::parse("20 0 60 100").unwrap();
        let to = place(Placement::Area(area), WORK, WINDOW, Gaps::default());
        assert_eq!(to, Rect::new(384, 0, 1152, 1040));
        assert_eq!(area.to_text(), "20 0 60 100");
        assert_eq!(
            Area::parse("10%, 10%, 80%, 80%").unwrap().to_text(),
            "10 10 80 80"
        );
        for wrong in [
            "",
            "50",
            "0 0 120 100",
            "a b c d",
            "0 0 5 100",
            "-10 0 50 50",
        ] {
            assert_eq!(Area::parse(wrong), None, "{wrong}");
        }
        assert_eq!(Area::of(to, WORK), Some(area));
        let item = own("Reading", "20 0 60 100").unwrap();
        assert_eq!(
            (item.id.as_str(), item.title.as_str()),
            ("place:Reading", "Reading")
        );
    }

    #[test]
    fn every_position_is_on_the_screen_and_has_a_name_and_a_drawing() {
        let mut ids = std::collections::HashSet::new();
        for position in all() {
            assert!(ids.insert(position.id), "{} is there twice", position.id);
            let to = place(position.placement, WORK, WINDOW, Gaps::default());
            assert!(
                to.x >= 0 && to.y >= 0 && to.width > 100 && to.height > 100,
                "{}",
                position.id
            );
            assert!(
                to.x + to.width <= 1920 && to.y + to.height <= 1040,
                "{}",
                position.id
            );
            let Glyph::Svg(svg) = icon(position.placement) else {
                panic!("{} has no drawing", position.id)
            };
            assert!(svg.ends_with("</svg>"));
        }
    }

    const NOW: Now = Now {
        window: 7,
        seen: WINDOW,
        frame: WINDOW,
        maximized: false,
        scale: 1.,
    };

    fn decide(memory: &mut Memory, order: &Order, frame: Rect) -> Result<Rect, &'static str> {
        let now = Now {
            seen: frame,
            frame,
            ..NOW
        };
        let displays = [WORK, Rect::new(1920, 0, 1000, 800)];
        match memory.decide(order, &now, &displays, &displays)? {
            Step::Put { to, .. } => Ok(to),
            step => panic!("{step:?}"),
        }
    }

    #[test]
    fn the_same_hotkey_again_takes_the_next_size() {
        let mut memory = Memory::default();
        let left = Order {
            cycles: true,
            ..Order::new(at("left"))
        };
        let mut frame = WINDOW;
        for width in [960, 1280, 640, 960] {
            frame = decide(&mut memory, &left, frame).unwrap();
            assert_eq!(frame.width, width);
        }
        // Moved by hand in between, it starts over.
        frame.x += 50;
        assert_eq!(decide(&mut memory, &left, frame).unwrap().width, 960);
        let once = Order::new(at("left"));
        let half = Rect::new(0, 0, 960, 1040);
        assert_eq!(decide(&mut memory, &once, half), Ok(half));
    }

    #[test]
    fn a_window_goes_back_to_where_it_was() {
        let mut memory = Memory::default();
        let back = Order::new(Placement::Restore);
        assert!(decide(&mut memory, &back, WINDOW).is_err());
        let left = decide(&mut memory, &Order::new(at("left")), WINDOW).unwrap();
        // It keeps to a size of its own, a little smaller.
        let left = Rect {
            width: left.width - 9,
            ..left
        };
        memory.came_to(7, left);
        let top = decide(&mut memory, &Order::new(at("top")), left).unwrap();
        assert_eq!(decide(&mut memory, &back, top), Ok(WINDOW));
        assert!(!memory.knows(7));
    }

    #[test]
    fn a_window_goes_to_another_display() {
        let mut memory = Memory::default();
        let next = Order::new(Placement::NextDisplay);
        let there = decide(&mut memory, &next, WINDOW).unwrap();
        assert_eq!((there.width, there.height), (800, 600));
        assert!(there.x >= 1920 && there.x + there.width <= 2920);
        // One that fills its screen fills the other.
        assert_eq!(
            decide(&mut memory, &next, WORK),
            Ok(Rect::new(1920, 0, 1000, 800))
        );
        // To a part of the display with the pointer.
        let order = Order {
            on: Some((2000, 100)),
            ..Order::new(at("left"))
        };
        assert_eq!(
            decide(&mut memory, &order, WINDOW),
            Ok(Rect::new(1920, 0, 500, 800))
        );
        let one = memory.decide(&next, &NOW, &[WORK], &[WORK]);
        assert_eq!(one, Err("There is only one display."));
    }
}
