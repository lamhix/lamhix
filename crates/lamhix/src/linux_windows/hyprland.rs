//! Windows on Hyprland. It places windows itself: one that is moved leaves the layout and
//! floats.

use std::time::Duration;

use lamhix_core::placement::Rect;
use lamhix_core::workspaces::Display;
use serde_json::Value;

use super::{Desktop, Found, NO_DESKTOP};
use crate::desktop_ipc::Hyprland;

pub struct Windows(pub Hyprland);

fn number(value: &Value) -> i32 {
    value.as_f64().unwrap_or_default().round() as i32
}

impl Windows {
    /// The dispatcher `old` with `arguments` on a window, which newer versions call `new`.
    fn act(&self, id: u64, old: &str, arguments: &str, new: &str) -> anyhow::Result<()> {
        let window = format!("address:0x{id:x}");
        let comma = if arguments.is_empty() { "" } else { "," };
        self.0.tell(
            &format!("dispatch {old} {arguments}{comma}{window}"),
            &format!(
                "dispatch hl.dsp.{}",
                new.replace("WINDOW", &format!("window = {window:?}"))
            ),
        )
    }

    /// The width of the lines around windows, which their size leaves out.
    fn border(&self) -> i32 {
        let option = self.0.json("getoption general:border_size");
        option.map_or(0, |option| number(&option["int"]))
    }

    /// Whether Lamhix is open, which has the keyboard then.
    fn covered(&self) -> bool {
        let layers = self.0.ask("j/layers").unwrap_or_default();
        layers.contains("\"namespace\": \"lamhix\"")
    }

    fn monitors(&self) -> anyhow::Result<Value> {
        self.0.json("monitors")
    }
}

impl Desktop for Windows {
    fn windows(&mut self) -> anyhow::Result<Vec<Found>> {
        let clients = self.0.json("clients")?;
        let monitors = self.monitors()?;
        let shown: Vec<&Value> = monitors
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|monitor| {
                [
                    &monitor["activeWorkspace"]["id"],
                    &monitor["specialWorkspace"]["id"],
                ]
            })
            .collect();
        let border = self.border();
        let mut windows: Vec<&Value> = clients
            .as_array()
            .into_iter()
            .flatten()
            .filter(|client| client["mapped"] == true)
            .collect();
        windows.sort_by_key(|client| client["focusHistoryID"].as_i64().unwrap_or(i64::MAX));
        let text = |it: &Value| it.as_str().unwrap_or_default().to_string();
        let found = windows.into_iter().filter_map(|client| {
            let address = client["address"].as_str()?.trim_start_matches("0x");
            let full = &client["fullscreen"];
            Some(Found {
                id: u64::from_str_radix(address, 16).ok()?,
                title: text(&client["title"]),
                classes: vec![text(&client["initialClass"]), text(&client["class"])],
                pid: client["pid"].as_u64().map(|pid| pid as u32),
                frame: Some(Rect::new(
                    number(&client["at"][0]) - border,
                    number(&client["at"][1]) - border,
                    number(&client["size"][0]) + 2 * border,
                    number(&client["size"][1]) + 2 * border,
                )),
                active: client["focusHistoryID"] == 0,
                maximized: *full == true || full.as_u64().is_some_and(|mode| mode > 0),
                away: client["hidden"] == true || !shown.contains(&&client["workspace"]["id"]),
                tiled: client["floating"] != true,
            })
        });
        Ok(found.collect())
    }

    fn displays(&mut self) -> anyhow::Result<Vec<Display>> {
        let monitors = self.monitors()?;
        let displays = monitors.as_array().into_iter().flatten().map(|monitor| {
            let scale = monitor["scale"]
                .as_f64()
                .filter(|it| *it > 0.)
                .unwrap_or(1.);
            let size =
                |key: &str| (monitor[key].as_f64().unwrap_or_default() / scale).round() as i32;
            let (mut width, mut height) = (size("width"), size("height"));
            if monitor["transform"].as_u64().unwrap_or_default() % 2 == 1 {
                (width, height) = (height, width);
            }
            let (x, y) = (number(&monitor["x"]), number(&monitor["y"]));
            // Left, top, right and bottom.
            let bars = [0, 1, 2, 3].map(|side| number(&monitor["reserved"][side]));
            Display {
                whole: Rect::new(x, y, width, height),
                work: Rect::new(
                    x + bars[0],
                    y + bars[1],
                    width - bars[0] - bars[2],
                    height - bars[1] - bars[3],
                ),
            }
        });
        Ok(displays.collect())
    }

    fn focus(&mut self, id: u64) -> anyhow::Result<()> {
        if !self.covered() {
            return self.act(id, "focuswindow", "", "focus({ WINDOW })");
        }
        // Once Lamhix has closed, Hyprland picks a window itself: after that.
        let after = Self(self.0.clone());
        std::thread::spawn(move || {
            for _ in 0..50 {
                std::thread::sleep(Duration::from_millis(10));
                if !after.covered() {
                    break;
                }
            }
            if let Err(err) = after.act(id, "focuswindow", "", "focus({ WINDOW })") {
                log::warn!("could not switch to the window: {err:#}");
            }
        });
        Ok(())
    }

    fn close(&mut self, id: u64) -> anyhow::Result<()> {
        self.act(id, "closewindow", "", "window.close({ WINDOW })")
    }

    fn bring(&mut self, id: u64) -> anyhow::Result<()> {
        let workspace = self.0.json("activeworkspace")?["id"].as_i64().unwrap_or(1);
        self.act(
            id,
            "movetoworkspacesilent",
            &workspace.to_string(),
            &format!("window.move({{ WINDOW, workspace = {workspace}, follow = false }})"),
        )
    }

    fn put(&mut self, id: u64, to: Rect, _maximized: bool) -> anyhow::Result<()> {
        let border = self.border();
        let (x, y) = (to.x + border, to.y + border);
        let (width, height) = (to.width - 2 * border, to.height - 2 * border);
        self.act(
            id,
            "setfloating",
            "",
            "window.float({ WINDOW, action = \"set\" })",
        )?;
        self.act(
            id,
            "resizewindowpixel",
            &format!("exact {width} {height}"),
            &format!("window.resize({{ WINDOW, x = {width}, y = {height} }})"),
        )?;
        self.act(
            id,
            "movewindowpixel",
            &format!("exact {x} {y}"),
            &format!("window.move({{ WINDOW, x = {x}, y = {y} }})"),
        )
    }

    fn full_screen(&mut self, id: u64) -> anyhow::Result<()> {
        self.act(id, "focuswindow", "", "focus({ WINDOW })")?;
        self.0.tell(
            "dispatch fullscreen 0",
            "dispatch hl.dsp.window.fullscreen({ mode = \"fullscreen\" })",
        )
    }

    fn to_desktop(&mut self, id: u64, by: i32) -> anyhow::Result<()> {
        let now = self.0.json("activeworkspace")?["id"].as_i64().unwrap_or(1);
        let to = now + i64::from(by);
        anyhow::ensure!(to >= 1, NO_DESKTOP);
        self.act(
            id,
            "movetoworkspace",
            &to.to_string(),
            &format!("window.move({{ WINDOW, workspace = {to}, follow = true }})"),
        )
    }

    fn tile(&mut self, id: u64) -> anyhow::Result<()> {
        self.act(
            id,
            "settiled",
            "",
            "window.float({ WINDOW, action = \"unset\" })",
        )
    }
}
