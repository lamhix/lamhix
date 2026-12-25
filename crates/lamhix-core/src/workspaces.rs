//! Workspaces: which windows are open and where, kept under a name and brought back with it.
//!
//! `ws ` lists them, and `ws name` saves the windows open now. They are kept in
//! settings.toml under `[workspaces]`. A window's place is in percent of its display, so a
//! workspace fits another resolution and another computer. The app sees and moves the
//! windows; this module decides which window belongs where and what has to be started.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::AppEntry;
use crate::frecency::Frecency;
use crate::items::{Action, Glyph, Item};
use crate::placement::{Rect, display_of};
use crate::projects::{Editor, Project};
use crate::search::Searcher;

/// Typing this first lists workspaces.
pub const PREFIX: &str = "ws ";

/// One window of a workspace, as kept in settings.toml.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spot {
    /// The app's name.
    pub app: String,
    /// The folder it shows: a file manager's, or an editor's project. `~/…` in your home.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// What to start, for a program that isn't among the apps.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// Counted from the left, from 1.
    pub display: usize,
    /// x, y, width and height, in percent of the display without its taskbar or dock.
    pub at: [f64; 4],
    pub maximized: bool,
    /// Placed by a tiling window manager, which places it again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tiled: bool,
}

impl Default for Spot {
    fn default() -> Self {
        Self {
            app: String::new(),
            folder: None,
            program: None,
            display: 1,
            at: [0., 0., 100., 100.],
            maximized: false,
            tiled: false,
        }
    }
}

/// A window open now.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    /// Platform handle, passed back to move it.
    pub id: u64,
    pub title: String,
    /// The app's name, or the program's where it isn't among the apps.
    pub app: String,
    /// The program's file, where its app isn't among the apps.
    pub program: Option<String>,
    /// The folder it shows, in full.
    pub folder: Option<String>,
    pub frame: Rect,
    pub maximized: bool,
    /// Not on the screen: minimised, or on another workspace of the desktop.
    pub minimized: bool,
    /// A tiling window manager has it in its layout.
    pub tiled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Display {
    pub whole: Rect,
    /// Without the taskbar, or the menu bar and the dock.
    pub work: Rect,
}

/// Where a window has to go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Goal {
    /// On a maximized window: its display's work area.
    pub frame: Rect,
    pub maximized: bool,
    /// Where there are layouts, it belongs in one instead.
    pub tiled: bool,
}

/// The app a window belongs to: by the id Windows groups it under in the taskbar, or by
/// its program's file.
pub fn owner<'a>(
    app_id: Option<&str>,
    program: Option<&str>,
    apps: &'a [AppEntry],
) -> Option<&'a AppEntry> {
    if let Some(app_id) = app_id {
        let id = format!(r"shell:AppsFolder\{app_id}").to_lowercase();
        if let Some(app) = apps.iter().find(|app| app.id.to_lowercase() == id) {
            return Some(app);
        }
    }
    let program = program?.to_lowercase();
    // Several entries may start the same program; the plain one has the shortest name.
    let shortest = |app: &&AppEntry| app.name.len();
    let own = |app: &&AppEntry| is_program(app, &program);
    if let Some(app) = apps.iter().filter(own).min_by_key(shortest) {
        return Some(app);
    }
    let helper = |app: &&AppEntry| is_helper(app, &program);
    apps.iter().filter(helper).min_by_key(shortest)
}

/// Whether a process is `app`'s, by the id it runs under and its program's file.
pub fn runs(app: &AppEntry, app_id: Option<&str>, program: Option<&str>) -> bool {
    if app_id
        .is_some_and(|id| format!(r"shell:AppsFolder\{id}").to_lowercase() == app.id.to_lowercase())
    {
        return true;
    }
    program
        .map(str::to_lowercase)
        .is_some_and(|program| is_program(app, &program) || is_helper(app, &program))
}

/// Whether `program` (in lower case) is the file the app starts.
fn is_program(app: &AppEntry, program: &str) -> bool {
    app.id.to_lowercase() == program
        || app
            .program
            .as_ref()
            .is_some_and(|own| own.to_lowercase() == program)
}

/// Whether `program` (in lower case) is another one in the app's folder, named after it:
/// Discord\Discord.exe starts Discord\app-1.0\Discord.exe, steam.exe steamwebhelper.exe.
fn is_helper(app: &AppEntry, program: &str) -> bool {
    let Some(own) = app.program.as_ref().map(|own| own.to_lowercase()) else {
        return false;
    };
    let (Some((folder, own_file)), Some((_, file))) = (split_path(&own), split_path(program))
    else {
        return false;
    };
    let stem = own_file.strip_suffix(".exe").unwrap_or(own_file);
    stem.len() > 2
        && file.starts_with(stem)
        && program
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('\\'))
}

fn split_path(path: &str) -> Option<(&str, &str)> {
    path.rsplit_once(['/', '\\'])
}

/// The program a Start menu entry runs, from what its shortcut points at; `None` where the
/// arguments make it something else than the program itself: a web app in a browser, a
/// folder in Explorer.
pub fn started_by(target: &str, arguments: &str) -> Option<String> {
    let (folder, file) = split_path(target)?;
    if !file.to_lowercase().ends_with(".exe") {
        return None;
    }
    let arguments = arguments.trim();
    // Squirrel, which many apps update with: "Update.exe --processStart Discord.exe".
    if let Some(rest) = arguments.strip_prefix("--processStart") {
        let started = rest.trim_start_matches([' ', '=']);
        let started = match started.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next()?,
            None => started.split(' ').next()?,
        };
        return Some(format!(r"{folder}\{started}"));
    }
    let plain = arguments
        .split_whitespace()
        .all(|part| part.starts_with(['-', '/']) && !part.starts_with("--app"));
    plain.then(|| target.to_string())
}

/// A `file:` URL as a path ("file:///C:/My%20Files" is C:\My Files); `None` for others.
pub fn path_of_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    let mut bytes = Vec::with_capacity(rest.len());
    let mut left = rest.as_bytes();
    while let [first, tail @ ..] = left {
        let code = (*first == b'%')
            .then(|| tail.get(..2))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        bytes.push(code.unwrap_or(*first));
        left = if code.is_some() { &tail[2..] } else { tail };
    }
    let path = String::from_utf8(bytes).ok()?;
    let path = match path.strip_prefix('/') {
        // "/C:/…"
        Some(drive) if drive.as_bytes().get(1) == Some(&b':') => drive.replace('/', "\\"),
        Some(_) => path,
        // A computer on the network.
        None => format!(r"\\{}", path.replace('/', "\\")),
    };
    (!path.is_empty()).then_some(path)
}

/// The project an editor's window shows: the one whose folder is named in its title
/// ("main.rs - lamhix - Visual Studio Code").
pub fn project_in<'a>(app: &str, title: &str, projects: &'a [Project]) -> Option<&'a Project> {
    let editor = Editor::of_app(app)?;
    projects
        .iter()
        .find(|project| project.editor == editor && names(title, project.name()))
}

/// Whether an editor's title names this folder.
fn names(title: &str, folder: &str) -> bool {
    let title = title.replace(" — ", " - ").replace(" – ", " - ");
    title
        .split(" - ")
        .any(|part| part.trim().to_lowercase() == folder.to_lowercase())
}

/// The windows open now as a workspace, front-most first. Minimised ones are left out.
pub fn capture(seen: &[Seen], displays: &[Display]) -> Vec<Spot> {
    let whole: Vec<Rect> = displays.iter().map(|display| display.whole).collect();
    seen.iter()
        .filter(|window| !window.minimized)
        .filter_map(|window| {
            let display = display_of(window.frame, &whole)?;
            let work = displays[display].work;
            // Full screen without being maximized: a game, a browser after F11.
            let maximized = window.maximized || window.frame == displays[display].whole;
            Some(Spot {
                app: window.app.clone(),
                folder: window.folder.as_deref().map(crate::settings::shorten_home),
                program: window.program.clone(),
                display: display + 1,
                at: if maximized {
                    Spot::default().at
                } else {
                    percent(window.frame, work)
                },
                maximized,
                tiled: window.tiled,
            })
        })
        .collect()
}

fn percent(frame: Rect, work: Rect) -> [f64; 4] {
    // Two decimals: a third of a pixel on a 4K display.
    let part =
        |length: i32, of: i32| (f64::from(length) * 10_000. / f64::from(of.max(1))).round() / 100.;
    [
        part(frame.x - work.x, work.width),
        part(frame.y - work.y, work.height),
        part(frame.width, work.width),
        part(frame.height, work.height),
    ]
}

/// Where a spot is on these displays. On fewer displays than it was saved with, a window of
/// a missing one goes to the main one, which starts at 0, 0.
pub fn goal(spot: &Spot, displays: &[Display]) -> Option<Goal> {
    let main = || displays.iter().find(|d| (d.whole.x, d.whole.y) == (0, 0));
    let display = displays
        .get(spot.display.saturating_sub(1))
        .or_else(main)
        .or(displays.first())?;
    let work = display.work;
    if spot.maximized {
        return Some(Goal {
            frame: work,
            maximized: true,
            tiled: spot.tiled,
        });
    }
    let length = |percent: f64, of: i32| (percent * f64::from(of) / 100.).round() as i32;
    let [x, y, width, height] = spot.at;
    Some(Goal {
        frame: Rect::new(
            work.x + length(x, work.width),
            work.y + length(y, work.height),
            // Written by hand, a size could be anything.
            length(width.clamp(5., 200.), work.width),
            length(height.clamp(5., 200.), work.height),
        ),
        maximized: false,
        tiled: spot.tiled,
    })
}

/// How far apart two windows are: nothing where they are in the same place.
fn distance(a: Rect, b: Rect) -> i64 {
    [
        (a.x, b.x),
        (a.y, b.y),
        (a.width, b.width),
        (a.height, b.height),
    ]
    .iter()
    .map(|(a, b)| (i64::from(*a) - i64::from(*b)).abs())
    .sum()
}

/// Whether a window shows a spot's folder. An editor's window only names it.
fn shows(spot: &Spot, folder: &str, window: &Seen) -> bool {
    let plain = |path: &str| path.trim_end_matches(['/', '\\']).to_lowercase();
    let folder = plain(&crate::settings::expand_home(folder));
    window.folder.as_deref().map(plain).as_ref() == Some(&folder)
        || (Editor::of_app(&spot.app).is_some()
            && split_path(&folder).is_some_and(|(_, name)| names(&window.title, name)))
}

/// A workspace being opened: which window is which spot's, and what was started so far.
pub struct Opening {
    pub spots: Vec<Spot>,
    goals: Vec<Goal>,
    /// The window of each spot, once there is one.
    pub windows: Vec<Option<u64>>,
    /// How often something was started, and when last.
    started: Vec<(Option<String>, String, usize, Duration)>,
}

/// An app that is open and still has fewer windows than asked for is started again after
/// this, which opens another window in most apps.
const NEXT_WINDOW: Duration = Duration::from_secs(3);

impl Opening {
    /// `None` where there is no display, or nothing in the workspace.
    pub fn new(spots: Vec<Spot>, displays: &[Display]) -> Option<Self> {
        let goals: Vec<Goal> = spots
            .iter()
            .filter_map(|spot| goal(spot, displays))
            .collect();
        (!spots.is_empty() && goals.len() == spots.len()).then(|| Self {
            windows: vec![None; spots.len()],
            started: Vec::new(),
            goals,
            spots,
        })
    }

    pub fn goal(&self, spot: usize) -> Goal {
        self.goals[spot]
    }

    /// Give each spot without a window one that is open, and return the spots whose app has
    /// to be started now. `now` counts from the beginning.
    pub fn step(&mut self, seen: &[Seen], now: Duration) -> Vec<usize> {
        // A window can go again: a splash screen, an updater.
        for window in &mut self.windows {
            if window.is_some_and(|id| !seen.iter().any(|w| w.id == id)) {
                *window = None;
            }
        }
        self.assign(seen);

        let mut start = Vec::new();
        for (ix, spot) in self.spots.iter().enumerate() {
            if self.windows[ix].is_some() {
                continue;
            }
            let folder = spot.folder.as_deref().map(str::to_lowercase);
            let app = spot.app.to_lowercase();
            let known = self
                .started
                .iter_mut()
                .find(|(f, a, ..)| *f == folder && *a == app);
            let Some((_, _, times, last)) = known else {
                self.started.push((folder, app, 1, now));
                start.push(ix);
                continue;
            };
            let wanted = self
                .spots
                .iter()
                .filter(|other| other.app == spot.app && other.folder == spot.folder)
                .count();
            // Only once it has a window: until then it is still starting.
            let open = seen.iter().any(|w| w.app.to_lowercase() == app);
            if spot.folder.is_none() && open && *times < wanted && now >= *last + NEXT_WINDOW {
                *times += 1;
                *last = now;
                start.push(ix);
            }
        }
        start
    }

    fn assign(&mut self, seen: &[Seen]) {
        // First the ones that show the right folder, then the nearest: a window that is in
        // its place already stays there.
        let mut pairs: Vec<(bool, bool, i64, usize, u64)> = Vec::new();
        for (ix, spot) in self.spots.iter().enumerate() {
            for window in seen {
                if window.app.to_lowercase() != spot.app.to_lowercase() {
                    continue;
                }
                let right = match &spot.folder {
                    Some(folder) if !shows(spot, folder, window) => continue,
                    folder => folder.is_some(),
                };
                let away = if window.minimized {
                    i64::MAX
                } else {
                    distance(window.frame, self.goals[ix].frame)
                };
                pairs.push((!right, window.folder.is_some(), away, ix, window.id));
            }
        }
        pairs.sort();
        for (.., ix, id) in pairs {
            if self.windows[ix].is_none() && !self.windows.contains(&Some(id)) {
                self.windows[ix] = Some(id);
            }
        }
    }

    /// The spots that have no window.
    pub fn missing(&self) -> Vec<&Spot> {
        let mut missing: Vec<&Spot> = Vec::new();
        for (spot, window) in self.spots.iter().zip(&self.windows) {
            if window.is_none() && !missing.iter().any(|m| m.app == spot.app) {
                missing.push(spot);
            }
        }
        missing
    }
}

/// How to start what a spot shows.
#[derive(Debug, PartialEq)]
pub enum Start<'a> {
    App(&'a AppEntry),
    /// An editor on this folder.
    On(&'a AppEntry, String),
    /// A folder or a program's file.
    Target(String),
    /// It isn't on this computer.
    Gone,
}

pub fn start<'a>(spot: &Spot, apps: &'a [AppEntry]) -> Start<'a> {
    let name = spot.app.to_lowercase();
    let app = apps.iter().find(|app| app.name.to_lowercase() == name);
    if let Some(folder) = &spot.folder {
        let path = crate::settings::expand_home(folder);
        if !std::path::Path::new(&path).is_dir() {
            return Start::Gone;
        }
        return match (Editor::of_app(&spot.app), app) {
            (Some(_), Some(app)) => Start::On(app, path),
            (Some(_), None) => Start::Gone,
            (None, _) => Start::Target(path),
        };
    }
    if let Some(app) = app {
        return Start::App(app);
    }
    match &spot.program {
        Some(program) if std::path::Path::new(program).is_file() => Start::Target(program.clone()),
        _ => Start::Gone,
    }
}

/// What is in a workspace, in a line: "Brave, Visual Studio Code (lamhix), Discord".
pub fn summary(spots: &[Spot]) -> String {
    let mut parts: Vec<(String, usize)> = Vec::new();
    for spot in spots {
        let folder = spot
            .folder
            .as_deref()
            .map(|folder| folder.trim_end_matches(['/', '\\']))
            .map(|folder| split_path(folder).map_or(folder, |(_, name)| name));
        let part = match folder {
            Some(folder) => format!("{} ({folder})", spot.app),
            None => spot.app.clone(),
        };
        match parts.iter_mut().find(|(other, _)| *other == part) {
            Some((_, count)) => *count += 1,
            None => parts.push((part, 1)),
        }
    }
    parts
        .into_iter()
        .map(|(part, count)| match count {
            1 => part,
            _ => format!("{part} ×{count}"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn item(name: &str, spots: &[Spot]) -> Item {
    Item::new(
        format!("workspace:{name}"),
        name,
        Action::OpenWorkspace(name.to_string()),
    )
    .subtitle(summary(spots))
    .kind("Workspace")
    .glyph(Glyph::Text("▦".into()))
    .highlighted()
}

pub fn find(name: &str, all: &BTreeMap<String, Vec<Spot>>) -> Option<Item> {
    all.get(name).map(|spots| item(name, spots))
}

/// The name of the workspace called this, however it is written.
pub fn called<'a>(name: &str, all: &'a BTreeMap<String, Vec<Spot>>) -> Option<&'a str> {
    let name = crate::lang::fold(name);
    all.keys()
        .find(|other| crate::lang::fold(other) == name)
        .map(String::as_str)
}

/// Workspaces that match `query`, with their match score.
pub fn matching(
    searcher: &mut Searcher,
    query: &str,
    all: &BTreeMap<String, Vec<Spot>>,
    frecency: &Frecency,
    now: u64,
) -> Vec<(Item, f32)> {
    all.iter()
        .filter_map(|(name, spots)| {
            let id = format!("workspace:{name}");
            let score = searcher.score(query, [name.as_str()], &id, frecency, now)?;
            Some((item(name, spots), score))
        })
        .collect()
}

/// What follows [`PREFIX`], or its word in another language ("جلسة ").
fn rest(query: &str) -> Option<&str> {
    let words = &crate::lang::get().words.workspace;
    crate::lang::after_word(query, &[PREFIX.trim()], words).map(str::trim)
}

/// Whether `query` is asking for workspaces (so the app should look at the windows).
pub fn is_mode(query: &str) -> bool {
    rest(query).is_some()
}

/// Workspace rows for a query that starts with [`PREFIX`], and one that saves `open`, the
/// windows open now, under the name typed; `None` for other queries.
pub fn search(
    searcher: &mut Searcher,
    query: &str,
    all: &BTreeMap<String, Vec<Spot>>,
    open: &[Spot],
    frecency: &Frecency,
    now: u64,
) -> Option<Vec<Item>> {
    let name = rest(query)?;
    let mut found = matching(searcher, name, all, frecency, now);
    found.sort_by(|(_, a), (_, b)| b.total_cmp(a));
    let mut items: Vec<Item> = found.into_iter().map(|(item, _)| item).collect();

    let row = |title: String, subtitle: String, action: Action| {
        Item::new("save:workspace", title, action)
            .subtitle(subtitle)
            .kind("Workspace")
            .glyph(Glyph::Text("+".into()))
    };
    let there = summary(open);
    if open.is_empty() {
        items.push(row(
            "No windows to save".into(),
            "Open the windows you want together, then come back".into(),
            Action::SetQuery(query.to_string()),
        ));
    } else if name.is_empty() {
        items.push(row(
            "Save the windows open now".into(),
            "Type a name for them first, for example: work".into(),
            Action::SetQuery(query.to_string()),
        ));
    } else if let Some(same) = called(name, all) {
        // What it is called now goes first, saving over it after it.
        let id = format!("workspace:{same}");
        items.sort_by_key(|item| item.id != id);
        items.insert(
            1.min(items.len()),
            row(
                format!("Replace “{same}” with the windows open now"),
                there,
                Action::SaveWorkspace(same.to_string()),
            ),
        );
    } else {
        items.insert(
            0,
            row(
                format!("Save these windows as “{name}”"),
                there,
                Action::SaveWorkspace(name.to_string()),
            ),
        );
    }
    Some(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::Launch;

    const WORK: Rect = Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1032,
    };
    const DISPLAYS: [Display; 2] = [
        Display {
            whole: Rect {
                x: -1280,
                y: 0,
                width: 1280,
                height: 720,
            },
            work: Rect {
                x: -1280,
                y: 0,
                width: 1280,
                height: 720,
            },
        },
        Display {
            whole: Rect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            work: WORK,
        },
    ];

    fn window(id: u64, app: &str, frame: Rect) -> Seen {
        Seen {
            id,
            title: app.into(),
            app: app.into(),
            program: None,
            folder: None,
            frame,
            maximized: false,
            minimized: false,
            tiled: false,
        }
    }

    fn app(id: &str, name: &str, program: Option<&str>) -> AppEntry {
        AppEntry {
            id: format!(r"shell:AppsFolder\{id}"),
            name: name.into(),
            launch: Launch::Open(id.into()),
            icon: None,
            packaged: false,
            program: program.map(str::to_string),
            window_class: None,
        }
    }

    const LEFT: Rect = Rect {
        x: 0,
        y: 0,
        width: 960,
        height: 1032,
    };
    const RIGHT: Rect = Rect {
        x: 960,
        y: 0,
        width: 960,
        height: 1032,
    };

    #[test]
    fn windows_come_back_where_they_were() {
        let seen = [
            window(1, "Brave", LEFT),
            window(2, "Notes", Rect::new(-1000, 33, 641, 477)),
            window(3, "Game", DISPLAYS[1].whole),
            Seen {
                minimized: true,
                ..window(4, "Mail", RIGHT)
            },
        ];
        let spots = capture(&seen, &DISPLAYS);
        assert_eq!(spots.len(), 3);
        assert_eq!((spots[0].display, spots[0].at), (2, [0., 0., 50., 100.]));
        assert_eq!(spots[1].display, 1);
        assert!(spots[2].maximized);
        for (spot, window) in spots.iter().zip(&seen).take(2) {
            assert_eq!(goal(spot, &DISPLAYS).unwrap().frame, window.frame);
        }
        assert_eq!(goal(&spots[2], &DISPLAYS).unwrap().frame, WORK);
    }

    #[test]
    fn another_computer_gets_the_same_shares() {
        let spot = &capture(&[window(1, "Brave", RIGHT)], &DISPLAYS)[0];
        // One display instead of two, and a bigger one.
        let work = Rect::new(0, 40, 3840, 2000);
        let big = Display {
            whole: Rect::new(0, 0, 3840, 2160),
            work,
        };
        assert_eq!(
            goal(spot, &[big]).unwrap().frame,
            Rect::new(1920, 40, 1920, 2000)
        );
        assert_eq!(goal(spot, &[]), None);
    }

    #[test]
    fn finds_the_app_of_a_window() {
        let apps = [
            app("Brave._crx_abc", "Mail in Brave", None),
            app("Brave", "Brave", Some(r"C:\Brave\brave.exe")),
            app(
                "com.squirrel.Discord",
                "Discord",
                Some(r"C:\Discord\Discord.exe"),
            ),
            app("{7C5A}\\Steam.exe", "Steam", Some(r"C:\Steam\steam.exe")),
            app("Terminal_8w!App", "Terminal", None),
        ];
        let name = |id: Option<&str>, program: &str| {
            owner(id, Some(program), &apps).map(|app| app.name.as_str())
        };
        let brave = r"C:\Brave\Brave.exe";
        assert_eq!(name(None, brave), Some("Brave"));
        assert_eq!(name(Some("Brave._crx_abc"), brave), Some("Mail in Brave"));
        assert_eq!(name(Some("Brave.Profile2"), brave), Some("Brave"));
        assert_eq!(
            name(Some("terminal_8w!App"), r"C:\x\wt.exe"),
            Some("Terminal")
        );
        assert_eq!(
            name(None, r"C:\Discord\app-1.0\Discord.exe"),
            Some("Discord")
        );
        assert_eq!(
            name(None, r"C:\Steam\bin\steamwebhelper.exe"),
            Some("Steam")
        );
        assert_eq!(name(None, r"C:\Steam\steamapps\Game\game.exe"), None);
        assert_eq!(name(None, r"C:\SteamOther\steam.exe"), None);
    }

    #[test]
    fn knows_what_a_shortcut_starts() {
        let is = |target: &str, arguments: &str, want: Option<&str>| {
            assert_eq!(
                started_by(target, arguments).as_deref(),
                want,
                "{arguments}"
            );
        };
        let brave = r"C:\B\brave.exe";
        is(brave, "", Some(brave));
        is(brave, "--source-shortcut-location=start-menu", Some(brave));
        is(brave, "--app-id=abc --profile-directory=Default", None);
        is(r"C:\Windows\explorer.exe", "\"C:\\Kits\\\"", None);
        is(
            r"C:\D\Update.exe",
            "--processStart Discord.exe",
            Some(r"C:\D\Discord.exe"),
        );
        is(
            r"C:\D\Update.exe",
            "--processStart \"My App.exe\"",
            Some(r"C:\D\My App.exe"),
        );
        is("http://support.steampowered.com/", "", None);
    }

    #[test]
    fn reads_folder_addresses() {
        let is = |url: &str, want: Option<&str>| assert_eq!(path_of_url(url).as_deref(), want);
        is("file:///C:/My%20Files", Some(r"C:\My Files"));
        is(
            "file:///C:/%D8%B4%D8%BA%D9%84",
            Some("C:\\\u{634}\u{63a}\u{644}"),
        );
        is("file:///C:/100%", Some(r"C:\100%"));
        is("file://server/share", Some(r"\\server\share"));
        is("file:///Users/sam/Work%20it", Some("/Users/sam/Work it"));
        is("", None);
        is("::{20D04FE0}", None);
    }

    #[test]
    fn knows_the_project_an_editor_shows() {
        let project = |path: &str, editor| Project {
            path: path.into(),
            editor,
        };
        let projects = [
            project(r"C:\code\lamhix", Editor::VsCode),
            project(r"C:\code\zed", Editor::Zed),
        ];
        let found = |app: &str, title: &str| {
            project_in(app, title, &projects).map(|project| project.path.as_str())
        };
        assert_eq!(
            found(
                "Visual Studio Code",
                "main.rs - lamhix - Visual Studio Code"
            ),
            Some(r"C:\code\lamhix")
        );
        assert_eq!(found("Zed", "zed — main.rs"), Some(r"C:\code\zed"));
        assert_eq!(found("Zed", "lamhix — main.rs"), None);
        assert_eq!(found("Brave", "lamhix - Brave"), None);
    }

    fn spot(app: &str, frame: Rect) -> Spot {
        capture(&[window(0, app, frame)], &DISPLAYS).remove(0)
    }

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn a_window_in_its_place_stays_there() {
        let spots = vec![spot("Brave", LEFT), spot("Brave", RIGHT)];
        let mut opening = Opening::new(spots, &DISPLAYS).unwrap();
        let start = opening.step(
            &[window(1, "Brave", RIGHT), window(2, "brave", WORK)],
            secs(0),
        );
        assert_eq!(opening.windows, [Some(2), Some(1)]);
        assert!(start.is_empty());
        assert!(opening.missing().is_empty());
    }

    #[test]
    fn starts_what_is_not_open_once() {
        let spots = vec![spot("Brave", LEFT), spot("Discord", RIGHT)];
        let mut opening = Opening::new(spots, &DISPLAYS).unwrap();
        let brave = window(1, "Brave", WORK);
        assert_eq!(opening.step(std::slice::from_ref(&brave), secs(0)), [1]);
        // Slow to start: not started again.
        assert!(
            opening
                .step(std::slice::from_ref(&brave), secs(20))
                .is_empty()
        );
        assert_eq!(opening.missing()[0].app, "Discord");
        // Its updater's window goes, and the real one comes.
        opening.step(&[brave.clone(), window(7, "Discord", WORK)], secs(21));
        assert_eq!(opening.windows[1], Some(7));
        opening.step(std::slice::from_ref(&brave), secs(22));
        assert_eq!(opening.windows[1], None);
        opening.step(&[brave, window(8, "Discord", WORK)], secs(23));
        assert_eq!(opening.windows, [Some(1), Some(8)]);
    }

    #[test]
    fn opens_a_second_window_only_after_the_first() {
        let spots = vec![spot("Brave", LEFT), spot("Brave", RIGHT)];
        let mut opening = Opening::new(spots, &DISPLAYS).unwrap();
        assert_eq!(opening.step(&[], secs(0)), [0]);
        assert!(opening.step(&[], secs(9)).is_empty());
        let one = [window(1, "Brave", RIGHT)];
        assert_eq!(opening.step(&one, secs(10)), [0]);
        assert!(opening.step(&one, secs(20)).is_empty());
        opening.step(&[one[0].clone(), window(2, "Brave", WORK)], secs(21));
        assert_eq!(opening.windows, [Some(2), Some(1)]);
    }

    #[test]
    fn a_folder_wants_its_own_window() {
        let folder = |id, path: &str| Seen {
            folder: Some(path.into()),
            ..window(id, "File Explorer", WORK)
        };
        let spots = vec![
            Spot {
                folder: Some("/data/Work".into()),
                ..spot("File Explorer", LEFT)
            },
            spot("File Explorer", RIGHT),
        ];
        let mut opening = Opening::new(spots.clone(), &DISPLAYS).unwrap();
        assert_eq!(opening.step(&[folder(1, "/data/Other")], secs(0)), [0]);
        assert_eq!(opening.windows, [None, Some(1)]);
        let mut opening = Opening::new(spots, &DISPLAYS).unwrap();
        opening.step(
            &[folder(1, "/data/other"), folder(2, "/data/work/")],
            secs(0),
        );
        assert_eq!(opening.windows, [Some(2), Some(1)]);
    }

    #[test]
    fn an_editor_shows_a_folder_its_title_names() {
        let mut editor = window(1, "Zed", WORK);
        editor.title = "Lamhix — main.rs".into();
        let zed = |folder: &str| Spot {
            folder: Some(folder.into()),
            ..spot("Zed", LEFT)
        };
        for (folder, window) in [("/code/lamhix", Some(1)), ("/code/main", None)] {
            let mut opening = Opening::new(vec![zed(folder)], &DISPLAYS).unwrap();
            opening.step(std::slice::from_ref(&editor), secs(0));
            assert_eq!(opening.windows, [window], "{folder}");
        }
    }

    #[test]
    fn starts_apps_folders_and_programs() {
        let apps = [app("Brave", "Brave", None), app("zed", "Zed", None)];
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().into_owned();
        let named = |app: &str| Spot {
            app: app.into(),
            ..Spot::default()
        };
        assert_eq!(start(&named("brave"), &apps), Start::App(&apps[0]));
        assert_eq!(start(&named("Gone"), &apps), Start::Gone);
        let folder = |app: &str, folder: &str| {
            start(
                &Spot {
                    folder: Some(folder.into()),
                    ..named(app)
                },
                &apps,
            )
        };
        assert_eq!(folder("Finder", &path), Start::Target(path.clone()));
        assert_eq!(folder("Finder", "/no/such/folder"), Start::Gone);
        assert_eq!(folder("Zed", &path), Start::On(&apps[1], path.clone()));
        assert_eq!(folder("Cursor", &path), Start::Gone);
    }

    #[test]
    fn lists_and_offers_to_save() {
        let mut brave = spot("Brave", LEFT);
        let all = BTreeMap::from([
            ("Work".to_string(), vec![brave.clone()]),
            ("شغل".to_string(), vec![brave.clone()]),
        ]);
        brave.folder = Some("~/code/lamhix".into());
        let open = [brave, spot("Discord", RIGHT), spot("Discord", LEFT)];
        assert_eq!(summary(&open), "Brave (lamhix), Discord ×2");
        let rows = |query: &str, open: &[Spot]| -> Option<Vec<(String, Action)>> {
            let items = search(
                &mut Searcher::default(),
                query,
                &all,
                open,
                &Frecency::default(),
                0,
            )?;
            Some(items.into_iter().map(|i| (i.title, i.action)).collect())
        };
        assert_eq!(rows("ws ", &open).unwrap().len(), 3);
        let play = rows("ws play", &open).unwrap();
        assert_eq!(play[0].1, Action::SaveWorkspace("play".into()));
        let work = rows("ws work", &open).unwrap();
        assert_eq!(work[0].1, Action::OpenWorkspace("Work".into()));
        assert_eq!(work[1].1, Action::SaveWorkspace("Work".into()));
        assert_eq!(rows("جلسة شغل", &open).unwrap()[0].0, "شغل");
        assert!(
            rows("ws play", &[])
                .unwrap()
                .iter()
                .all(|(_, action)| !matches!(action, Action::SaveWorkspace(_)))
        );
        assert!(rows("workshop", &open).is_none());
    }
}
