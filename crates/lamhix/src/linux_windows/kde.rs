//! Windows on KDE's Wayland session. KWin lets no program at them, but runs small scripts
//! for anyone who asks, and a script may send a message with what it sees.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::sync::mpsc;

use anyhow::Context as _;
use futures_lite::future::block_on;
use lamhix_core::placement::Rect;
use lamhix_core::workspaces::Display;
use serde_json::Value;

use super::{Desktop, Found, NO_DESKTOP, PATIENCE};

const KWIN: &str = "org.kde.KWin";
const OURS: &str = "/org/lamhix/Windows";

/// KWin 5 and 6 call things differently.
const COMMON: &str = r#"
const all = workspace.windowList ? workspace.windowList() : workspace.clientList();
const active = workspace.activeWindow !== undefined ? workspace.activeWindow : workspace.activeClient;
const plain = r => ({ x: Math.round(r.x), y: Math.round(r.y), width: Math.round(r.width), height: Math.round(r.height) });
const area = (kind, w) => workspace.clientArea(kind, w);
const here = w => w.onAllDesktops || (w.desktops !== undefined
    ? w.desktops.some(d => d === workspace.currentDesktop || d.id === workspace.currentDesktop.id)
    : w.desktop === workspace.currentDesktop);
// KWin 5 counts desktops from 1.
const desktops = () => typeof workspace.desktops === "number" ? workspace.desktops : workspace.desktops.length;
const desktop = () => typeof workspace.desktops === "number" ? workspace.currentDesktop - 1
    : Array.from(workspace.desktops).findIndex(d => d.id === workspace.currentDesktop.id);
const go = (w, to) => {
    if (typeof workspace.desktops === "number") { w.desktop = to + 1; workspace.currentDesktop = to + 1; }
    else { const d = workspace.desktops[to]; w.desktops = [d]; workspace.currentDesktop = d; }
    use(w);
};
const find = id => all.find(w => String(w.internalId) === id);
const use = w => { if (workspace.activeWindow !== undefined) workspace.activeWindow = w; else workspace.activeClient = w; };
"#;

const LOOK: &str = r#"
const order = workspace.stackingOrder ? Array.from(workspace.stackingOrder) : all;
const windows = order.filter(w => w.normalWindow || w.dialog).filter(w => !w.skipTaskbar).reverse().map(w => ({
    id: String(w.internalId), title: String(w.caption), classes: [String(w.desktopFileName || ""), String(w.resourceName || ""), String(w.resourceClass || "")],
    pid: w.pid, frame: plain(w.frameGeometry), work: plain(area(KWin.MaximizeArea, w)), active: w === active, away: w.minimized || !here(w), full: w.fullScreen }));
const screens = workspace.screens
    ? Array.from(workspace.screens).map(s => ({ whole: plain(s.geometry), work: plain(workspace.clientArea(KWin.MaximizeArea, s, workspace.currentDesktop)) }))
    : Array.from({ length: workspace.numScreens }, (_, i) => ({ whole: plain(workspace.clientArea(KWin.ScreenArea, i, workspace.currentDesktop)), work: plain(workspace.clientArea(KWin.MaximizeArea, i, workspace.currentDesktop)) }));
callDBus(BUS, PATH, "org.lamhix.Windows", "Tell", JSON.stringify({ windows, screens, desktop: desktop(), desktops: desktops() }));
"#;

/// Where the scripts send what they saw.
struct Listener(mpsc::Sender<String>);

#[zbus::interface(name = "org.lamhix.Windows")]
impl Listener {
    fn tell(&self, text: String) {
        let _ = self.0.send(text);
    }
}

pub struct Kde {
    bus: zbus::Connection,
    told: mpsc::Receiver<String>,
    /// KWin's own names for the windows.
    names: HashMap<u64, String>,
}

impl Kde {
    pub fn connect() -> anyhow::Result<Self> {
        let (tell, told) = mpsc::channel();
        let bus = block_on(
            zbus::connection::Builder::session()
                .serve_at(OURS, Listener(tell))
                .build(),
        )?;
        Ok(Self {
            bus,
            told,
            names: HashMap::new(),
        })
    }

    /// Have KWin run `script`. It is gone afterwards.
    fn run(&self, script: &str) -> anyhow::Result<()> {
        let bus = self.bus.unique_name().context("no message bus")?.as_str();
        // In a function, as what scripts declare stays with KWin otherwise.
        let script = format!(
            "(function () {{\nconst BUS = {bus:?}, PATH = {OURS:?};\n{COMMON}\n{script}\n}})();\n"
        );
        let file = tempfile(&script)?;
        let done = block_on(async {
            let name = format!("lamhix-{}", std::process::id());
            let scripting =
                zbus::Proxy::new(&self.bus, KWIN, "/Scripting", "org.kde.kwin.Scripting").await?;
            // One that a crash left behind has its name.
            let _: bool = scripting.call("unloadScript", &(&name,)).await?;
            let path = file.to_string_lossy();
            let id: i32 = scripting.call("loadScript", &(&*path, &name)).await?;
            anyhow::ensure!(id >= 0, "KWin doesn't take the script");
            // Its place has changed with the versions.
            let mut result = Ok(());
            for path in [format!("/Scripting/Script{id}"), format!("/{id}")] {
                let script = zbus::Proxy::new(&self.bus, KWIN, path, "org.kde.kwin.Script").await?;
                result = script.call::<_, _, ()>("run", &()).await;
                if result.is_ok() {
                    break;
                }
            }
            let _: bool = scripting.call("unloadScript", &(&name,)).await?;
            Ok(result?)
        });
        let _ = std::fs::remove_file(&file);
        done
    }

    fn look(&self) -> anyhow::Result<Value> {
        // An answer that came too late, the last time.
        while self.told.try_recv().is_ok() {}
        self.run(LOOK)?;
        let told = self.told.recv_timeout(PATIENCE);
        Ok(serde_json::from_str(&told.context("KWin didn't answer")?)?)
    }

    fn act(&self, id: u64, script: &str) -> anyhow::Result<()> {
        let name = self.names.get(&id).context("the window is gone")?;
        self.run(&format!("const w = find({name:?}); if (w) {{ {script} }}"))
    }
}

/// A file only the user can read, in the folder for such.
fn tempfile(text: &str) -> anyhow::Result<std::path::PathBuf> {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").context("no XDG_RUNTIME_DIR")?;
    let file = std::path::Path::new(&folder).join(format!(
        "lamhix-kwin-{}-{:?}.js",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::write(&file, text)?;
    Ok(file)
}

fn number(name: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    hasher.finish()
}

pub fn rect(value: &Value) -> Rect {
    let [x, y, width, height] =
        ["x", "y", "width", "height"].map(|key| value[key].as_i64().unwrap_or_default() as i32);
    Rect::new(x, y, width, height)
}

/// The displays in what a desktop's script tells.
pub fn screens(told: &Value) -> Vec<Display> {
    let screens = told["screens"].as_array().into_iter().flatten();
    screens
        .map(|screen| Display {
            whole: rect(&screen["whole"]),
            work: rect(&screen["work"]),
        })
        .collect()
}

pub fn found(window: &Value, id: u64) -> Found {
    let frame = rect(&window["frame"]);
    let classes = window["classes"].as_array().into_iter().flatten();
    Found {
        id,
        title: window["title"].as_str().unwrap_or_default().into(),
        classes: classes
            .filter_map(|class| Some(class.as_str()?.to_string()))
            .collect(),
        pid: window["pid"].as_u64().map(|pid| pid as u32),
        frame: Some(frame),
        active: window["active"] == true,
        maximized: window["full"] == true || frame == rect(&window["work"]),
        away: window["away"] == true,
        tiled: false,
    }
}

impl Desktop for Kde {
    fn windows(&mut self) -> anyhow::Result<Vec<Found>> {
        let told = self.look()?;
        self.names.clear();
        let windows = told["windows"].as_array().into_iter().flatten();
        let found = windows.map(|window| {
            let name = window["id"].as_str().unwrap_or_default();
            self.names.insert(number(name), name.to_string());
            found(window, number(name))
        });
        Ok(found.collect())
    }

    fn displays(&mut self) -> anyhow::Result<Vec<Display>> {
        Ok(screens(&self.look()?))
    }

    fn focus(&mut self, id: u64) -> anyhow::Result<()> {
        self.act(id, "w.minimized = false; use(w);")
    }

    fn close(&mut self, id: u64) -> anyhow::Result<()> {
        self.act(id, "w.closeWindow();")
    }

    fn bring(&mut self, id: u64) -> anyhow::Result<()> {
        self.act(
            id,
            "if (!here(w)) { if (w.desktops !== undefined) w.desktops = [workspace.currentDesktop]; \
             else w.desktop = workspace.currentDesktop; } w.minimized = false;",
        )
    }

    fn unmaximize(&mut self, id: u64) -> anyhow::Result<()> {
        self.act(id, "w.fullScreen = false; w.setMaximize(false, false);")
    }

    fn minimize(&mut self, id: u64) -> anyhow::Result<()> {
        self.act(id, "w.minimized = true;")
    }

    fn full_screen(&mut self, id: u64) -> anyhow::Result<()> {
        self.act(id, "w.fullScreen = !w.fullScreen;")
    }

    fn to_desktop(&mut self, id: u64, by: i32) -> anyhow::Result<()> {
        let told = self.look()?;
        let number = |key: &str| told[key].as_i64().unwrap_or_default();
        let to = number("desktop") + i64::from(by);
        anyhow::ensure!((0..number("desktops")).contains(&to), NO_DESKTOP);
        self.act(id, &format!("go(w, {to});"))
    }

    fn put(&mut self, id: u64, to: Rect, maximized: bool) -> anyhow::Result<()> {
        let Rect {
            x,
            y,
            width,
            height,
        } = to;
        self.act(
            id,
            &format!(
                "w.setMaximize({maximized}, {maximized}); if (!{maximized}) w.frameGeometry = \
                 {{ x: {x}, y: {y}, width: {width}, height: {height} }};"
            ),
        )
    }
}
