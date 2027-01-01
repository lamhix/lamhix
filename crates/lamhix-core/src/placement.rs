use crate::items::{Action, Glyph, Item};

pub const WHOLE: i32 = 1200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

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
        let fits = |from: i32, to: i32| from >= 0 && to <= WHOLE && to - from >= WHOLE / 10;
        fits(self.left, self.right) && fits(self.top, self.bottom)
    }

    pub fn of(window: Rect, work: Rect) -> Option<Self> {
        if work.width <= 0 || work.height <= 0 {
            return None;
        }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Placement {
    Area(Area),
    Center,
    Reasonable,
    AlmostMaximize,
    Maximize,
    Minimize,
    FullScreen,
    Restore,
    NextDisplay,
    PreviousDisplay,
    NextDesktop,
    PreviousDesktop,
}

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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Gaps {
    pub windows: i32,
    pub screen: i32,
}

impl Gaps {
    pub fn scaled(self, by: f32) -> Self {
        let scale = |gap: i32| (gap as f32 * by).round() as i32;
        Self {
            windows: scale(self.windows),
            screen: scale(self.screen),
        }
    }
}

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
            let height = (h * 4 / 5).min(w * 3 / 5);
            middle((height * 7 / 5).min(w * 4 / 5), height)
        }
        AlmostMaximize => middle(w * 9 / 10, h * 9 / 10),
        Maximize => room,
        NextDisplay | PreviousDisplay => {
            let left = current.x.clamp(x, x + w - wide);
            let top = current.y.clamp(y, y + h - high);
            Rect::new(left, top, wide, high)
        }
        Minimize | FullScreen | Restore | NextDesktop | PreviousDesktop => current,
    }
}

pub fn carried(window: Rect, from: Rect, to: Rect) -> Rect {
    let size = |size: i32, from: i32, to: i32| {
        let filled = i64::from(size) * 10 >= i64::from(from) * 9;
        if filled { to } else { size.min(to) }
    };
    let (width, height) = (
        size(window.width, from.width, to.width),
        size(window.height, from.height, to.height),
    );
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

pub struct Position {
    pub id: &'static str,
    pub command: &'static str,
    pub title: &'static str,
    pub keywords: &'static [&'static str],
    pub placement: Placement,
}

pub struct Group {
    pub title: &'static str,
    pub positions: &'static [Position],
}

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

pub fn find(id: &str) -> Option<&'static Position> {
    all().find(|position| position.id == id)
}

pub fn title(placement: Placement) -> &'static str {
    all()
        .find(|position| position.placement == placement)
        .map_or("", |position| position.title)
}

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

const INK: &str = "#7d8f3f";

pub fn icon(placement: Placement) -> Glyph {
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

pub fn is_possible(placement: Placement) -> bool {
    !matches!(
        placement,
        Placement::NextDesktop | Placement::PreviousDesktop
    ) || cfg!(all(unix, not(target_os = "macos")))
}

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

pub const OWN: &str = "place:";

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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Now {
    pub window: u64,
    pub seen: Rect,
    pub frame: Rect,
    pub maximized: bool,
    pub scale: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Order {
    pub placement: Placement,
    pub gaps: Gaps,
    pub cycles: bool,
    pub window: Option<u64>,
    pub on: Option<(i32, i32)>,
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Put { to: Rect, maximized: bool },
    Minimize,
    FullScreen,
    Desktop(i32),
}

#[derive(Clone)]
struct Moved {
    before: Rect,
    maximized: bool,
    after: Rect,
    by: Placement,
    times: usize,
}

#[derive(Clone, Default)]
pub struct Memory(Vec<(u64, Moved)>);

const MOST: usize = 200;

impl Memory {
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

    pub fn came_to(&mut self, window: u64, frame: Rect) {
        if let Some((_, moved)) = self.0.iter_mut().find(|(known, _)| *known == window) {
            moved.after = frame;
        }
    }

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

    pub fn knows(&self, window: u64) -> bool {
        self.0.iter().any(|(known, _)| *known == window)
    }
}

pub fn kept_on(is: Rect, place: Rect, work: Rect) -> Rect {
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

pub fn display_of(window: Rect, displays: &[Rect]) -> Option<usize> {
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

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Home {
    pub up: Option<f32>,
    pub across: Option<f32>,
    pub size: Option<(f32, f32)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub start: f32,
    pub length: f32,
}

impl Span {
    pub fn end(self) -> f32 {
        self.start + self.length
    }

    fn stretched(self, side: Side, by: f32, room: Span, least: f32, both: bool) -> Self {
        let (before, after) = (self.start - room.start, room.end() - self.end());
        let (wanted, free) = match side {
            Side::Neither => return self,
            Side::Start => (-by, before),
            Side::End => (by, after),
        };
        let free = if both { before.min(after) } else { free };
        let sides = if both { 2. } else { 1. };
        let grown = wanted
            .min(free.max(0.))
            .max((least - self.length).min(0.) / sides)
            .round();
        let start = match both || side == Side::Start {
            true => self.start - grown,
            false => self.start,
        };
        Self {
            start,
            length: self.length + grown * sides,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Side {
    Start,
    #[default]
    Neither,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub across: Side,
    pub down: Side,
}

impl Edge {
    pub const ALL: [Self; 8] = {
        use Side::{End, Neither, Start};
        const fn edge(across: Side, down: Side) -> Edge {
            Edge { across, down }
        }
        [
            edge(Start, Neither),
            edge(End, Neither),
            edge(Neither, Start),
            edge(Neither, End),
            edge(Start, Start),
            edge(End, End),
            edge(End, Start),
            edge(Start, End),
        ]
    };

    pub fn near(at: (f32, f32), size: (f32, f32), reach: f32) -> Option<Self> {
        let side = |at: f32, length: f32| match at {
            at if at < reach => Side::Start,
            at if at >= length - reach => Side::End,
            _ => Side::Neither,
        };
        let edge = Self {
            across: side(at.0, size.0),
            down: side(at.1, size.1),
        };
        (edge.across != Side::Neither || edge.down != Side::Neither).then_some(edge)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub across: Span,
    pub down: Span,
}

impl Frame {
    pub fn stretched(
        self,
        edge: Edge,
        by: (f32, f32),
        room: Frame,
        least: (f32, f32),
        from_the_middle: (bool, bool),
    ) -> Self {
        let (across, down) = (edge.across, edge.down);
        let middle = from_the_middle;
        Self {
            across: (self.across).stretched(across, by.0, room.across, least.0, middle.0),
            down: (self.down).stretched(down, by.1, room.down, least.1, middle.1),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slide {
    usual: f32,
    middle: f32,
    none: f32,
    full: f32,
}

impl Slide {
    pub const STEP: f32 = 5.;

    pub fn up(screen: (f32, f32), visible: (f32, f32), height: f32, margin: f32) -> Self {
        let lowest = (visible.0 + visible.1 - height - margin).max(visible.0);
        let highest = (visible.0 + margin).min(lowest);
        Self {
            usual: (screen.0 + screen.1 / 2.).min(lowest).max(visible.0),
            middle: middle_of(screen, height).clamp(highest, lowest),
            none: lowest,
            full: highest,
        }
    }

    pub fn across(screen: (f32, f32), visible: (f32, f32), width: f32, margin: f32) -> Self {
        let rightmost = (visible.0 + visible.1 - width - margin).max(visible.0);
        let leftmost = (visible.0 + margin).min(rightmost);
        let middle = middle_of(screen, width).clamp(leftmost, rightmost);
        Self {
            usual: middle,
            middle,
            none: leftmost,
            full: rightmost,
        }
    }

    pub fn at(&self, percent: Option<f32>) -> f32 {
        let Some(percent) = percent else {
            return self.usual;
        };
        if self.is_middle(percent) {
            return self.middle.round();
        }
        self.exactly_at(percent).round()
    }

    pub fn exactly_at(&self, percent: f32) -> f32 {
        let part = percent.clamp(0., 100.) / 100.;
        self.none + (self.full - self.none) * part
    }

    pub fn percent(&self, at: f32) -> f32 {
        let room = self.full - self.none;
        match room.abs() >= 1. {
            true => ((at - self.none) / room * 100.).clamp(0., 100.),
            false => 0.,
        }
    }

    pub fn usual(&self) -> f32 {
        self.percent(self.usual)
    }

    pub fn middle(&self) -> f32 {
        self.percent(self.middle)
    }

    pub fn is_middle(&self, percent: f32) -> bool {
        (percent - self.middle()).abs() <= 0.051
    }
}

fn middle_of((start, length): (f32, f32), own: f32) -> f32 {
    start + (length - own) / 2.
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Magnet {
    holds: bool,
}

impl Magnet {
    const CATCHES_WITHIN: f32 = 12.;
    const HOLDS_WITHIN: f32 = 32.;

    pub fn pull(&mut self, slide: &Slide, at: f32, reach: f32) -> f32 {
        let within = match self.holds {
            true => Self::HOLDS_WITHIN,
            false => Self::CATCHES_WITHIN,
        };
        self.holds = (at - slide.middle).abs() <= within * reach;
        match self.holds {
            true => slide.middle(),
            false => slide.percent(at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(kept(Rect::new(1760, 0, 160, 173), 500, 600), (1420, 0));
        assert_eq!(kept(Rect::new(0, 867, 160, 173), 500, 600), (0, 440));
        assert_eq!(kept(Rect::new(1752, 8, 160, 165), 500, 600), (1412, 8));
        assert_eq!(kept(Rect::new(640, 0, 640, 1040), 800, 1040), (560, 0));
        assert_eq!(kept(Rect::new(960, 0, 960, 1040), 951, 1030), (960, 0));
        assert_eq!(kept(Rect::new(1760, 0, 160, 173), 2400, 600), (0, 0));
    }

    #[test]
    fn a_magnet_holds_longer_than_it_catches() {
        let across = Slide::across((0., 1920.), (0., 1920.), 720., 8.);
        let mut magnet = Magnet::default();
        assert!(!across.is_middle(magnet.pull(&across, 620., 1.)));
        assert!(across.is_middle(magnet.pull(&across, 611., 1.)));
        assert!(across.is_middle(magnet.pull(&across, 570., 1.)));
        assert!(!across.is_middle(magnet.pull(&across, 560., 1.)));
        assert!(!across.is_middle(magnet.pull(&across, 580., 1.)));
        assert!(across.is_middle(magnet.pull(&across, 590., 1.)));
    }

    #[test]
    fn an_edge_moves_and_the_other_one_stays() {
        let span = |start, length| Span { start, length };
        let frame = |x, width, y, height| Frame {
            across: span(x, width),
            down: span(y, height),
        };
        let room = frame(8., 1904., 8., 1024.);
        let here = frame(100., 720., 200., 468.);
        let pull = |edge, by, middle| here.stretched(edge, by, room, (720., 468.), middle);
        let [left, right, top, bottom, top_left, ..] = Edge::ALL;
        let alone = (false, false);
        assert_eq!(
            pull(right, (150., 9.), alone),
            frame(100., 870., 200., 468.)
        );
        assert_eq!(pull(left, (-50., 9.), alone), frame(50., 770., 200., 468.));
        assert_eq!(pull(left, (-500., 0.), alone), frame(8., 812., 200., 468.));
        assert_eq!(pull(right, (-90., 0.), alone), here);
        assert_eq!(pull(top, (9., -92.), alone), frame(100., 720., 108., 560.));
        assert_eq!(
            pull(bottom, (0., 5000.), alone),
            frame(100., 720., 200., 832.)
        );
        assert_eq!(
            pull(top_left, (-10., -20.), alone),
            frame(90., 730., 180., 488.)
        );
        assert_eq!(
            pull(right, (40., 0.), (true, true)),
            frame(60., 800., 200., 468.)
        );
        assert_eq!(
            pull(left, (-400., 0.), (true, false)),
            frame(8., 904., 200., 468.)
        );
    }

    #[test]
    fn the_last_pixel_is_an_edge_too() {
        let near = |x, y| Edge::near((x, y), (720., 468.), 10.);
        let edge = |across, down| Some(Edge { across, down });
        assert_eq!(near(719., 200.), edge(Side::End, Side::Neither));
        assert_eq!(near(0., 200.), edge(Side::Start, Side::Neither));
        assert_eq!(near(3., 466.), edge(Side::Start, Side::End));
        assert_eq!(near(300., 200.), None);
    }

    #[test]
    fn the_middle_is_exact_after_it_is_saved() {
        for (screen, bar) in [(1080., 40.), (1440., 48.), (900., 25.), (2160., 0.)] {
            let up = Slide::up((0., screen), (0., screen - bar), 468., 8.);
            let saved = (up.middle() * 10.).round() / 10.;
            assert_eq!(up.at(Some(saved)), ((screen - 468.) / 2_f32).round());
        }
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
        Slide::up((top, height), (visible_top, visible_height), 468., 8.).at(None)
    }

    #[test]
    fn the_launcher_goes_from_the_bottom_to_the_top() {
        let top = Slide::up((0., 1080.), (25., 985.), 468., 8.);
        let at = [0., 50., 100., 300.].map(|percent| top.at(Some(percent)));
        assert_eq!(at, [534., 284., 33., 33.]);
        assert_eq!(top.usual(), 0.);
        let top = Slide::up((0., 2160.), (0., 2112.), 468., 8.);
        assert_eq!(top.usual().round(), 34.);
        assert_eq!(top.at(Some(top.usual())), top.at(None));
        let top = Slide::up((0., 480.), (0., 440.), 468., 8.);
        assert_eq!((top.at(Some(70.)), top.usual()), (0., 0.));
    }

    #[test]
    fn the_launcher_goes_from_side_to_side() {
        let left = Slide::across((1920., 1920.), (1920., 1920.), 720., 8.);
        let at = [None, Some(0.), Some(50.), Some(100.)].map(|percent| left.at(percent));
        assert_eq!(at, [2520., 1928., 2520., 3112.]);
        assert_eq!(left.usual(), 50.);
        for wanted in [1928., 2101., 2777., 3112.] {
            let kept = (left.percent(wanted) * 10.).round() / 10.;
            assert!((left.at(Some(kept)) - wanted).abs() <= 1., "{wanted}");
        }
        assert_eq!(left.percent(9000.), 100.);
        let narrow = Slide::across((0., 640.), (0., 640.), 720., 8.);
        assert_eq!((narrow.at(None), narrow.at(Some(100.))), (0., 0.));
    }

    #[test]
    fn launcher_top_sits_on_the_middle_line() {
        assert_eq!(launcher_top(0., 1080., 0., 1032.), 540.);
        assert_eq!(launcher_top(0., 1080., 25., 985.), 534.);
    }

    #[test]
    fn launcher_top_keeps_clear_of_the_dock() {
        assert_eq!(launcher_top(0., 982., 38., 869.), 431.);
    }

    #[test]
    fn launcher_top_never_goes_above_the_menu_bar() {
        assert_eq!(launcher_top(0., 600., 25., 520.), 69.);
        assert_eq!(launcher_top(0., 500., 25., 420.), 25.);
    }

    #[test]
    fn launcher_top_follows_a_screen_that_does_not_start_at_zero() {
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
        assert_eq!(
            decide(&mut memory, &next, WORK),
            Ok(Rect::new(1920, 0, 1000, 800))
        );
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
