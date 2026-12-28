//! Windows on sway and i3, from the tree they keep. Both place windows themselves: one that
//! is moved leaves the layout and floats.

use anyhow::Context as _;
use lamhix_core::placement::Rect;
use lamhix_core::workspaces::Display;
use serde_json::Value;

use super::x11::X11;
use super::{Desktop, Found, NO_DESKTOP};
use crate::desktop_ipc::Sway;

pub struct Tiling {
    ipc: Sway,
    /// On i3, whose tree doesn't tell the processes.
    x11: Option<X11>,
}

impl Tiling {
    pub fn new(ipc: Sway, x11: Option<X11>) -> Self {
        Self { ipc, x11 }
    }

    fn run(&self, id: u64, command: &str) -> anyhow::Result<()> {
        self.ipc.run(&format!("[con_id={id}] {command}"))
    }

    fn collect(&self, node: &Value, on: &Place, into: &mut Vec<Found>) {
        let mut on = on.clone();
        match node["type"].as_str() {
            Some("workspace") => {
                let name = node["name"].as_str().unwrap_or_default();
                on.away = !on.visible.iter().any(|it| it == name);
            }
            Some("floating_con") => on.floating = Some(rect(&node["rect"])),
            Some("dockarea") => return,
            _ => {}
        }
        let window = node["window"].as_u64();
        let children = ["nodes", "floating_nodes"].map(|kind| list(&node[kind]));
        let is_window = window.is_some() || !node["app_id"].is_null() || !node["shell"].is_null();
        if is_window && children.iter().all(|it| it.is_empty()) {
            into.push(self.window(node, &on));
        }
        // Those used last come first.
        let mut children: Vec<&Value> = children.concat();
        let order = list(&node["focus"]);
        let turn = |child: &&Value| order.iter().position(|id| **id == child["id"]);
        children.sort_by_key(|child| turn(child).unwrap_or(usize::MAX));
        for child in children {
            self.collect(child, &on, into);
        }
    }

    fn window(&self, node: &Value, on: &Place) -> Found {
        let text = |it: &Value| it.as_str().unwrap_or_default().to_string();
        let properties = &node["window_properties"];
        let x11 = self.x11.as_ref().zip(node["window"].as_u64());
        // Its title bar is told apart.
        let mut frame = rect(&node["rect"]);
        let bar = rect(&node["deco_rect"]).height;
        if node["layout"] != "tabbed" {
            frame.y -= bar;
            frame.height += bar;
        }
        Found {
            id: node["id"].as_u64().unwrap_or_default(),
            title: text(&node["name"]),
            classes: vec![
                text(&node["app_id"]),
                text(&properties["instance"]),
                text(&properties["class"]),
            ],
            pid: (node["pid"].as_u64().map(|pid| pid as u32))
                .or_else(|| x11.and_then(|(x11, window)| x11.pid(window as u32))),
            frame: Some(match &on.floating {
                Some(around) if self.x11.is_some() => *around,
                _ => frame,
            }),
            active: node["focused"] == true,
            maximized: node["fullscreen_mode"].as_u64().unwrap_or_default() > 0,
            away: on.away,
            tiled: on.floating.is_none(),
        }
    }
}

/// Where in the tree a window is.
#[derive(Clone, Default)]
struct Place {
    visible: Vec<String>,
    away: bool,
    floating: Option<Rect>,
}

/// What X calls the window that i3 calls `id`.
fn window_of(node: &Value, id: u64) -> Option<u32> {
    if node["id"].as_u64() == Some(id) {
        return node["window"].as_u64().map(|window| window as u32);
    }
    let children = ["nodes", "floating_nodes"].map(|kind| list(&node[kind]));
    (children.concat().into_iter()).find_map(|child| window_of(child, id))
}

fn list(value: &Value) -> Vec<&Value> {
    value.as_array().into_iter().flatten().collect()
}

fn rect(value: &Value) -> Rect {
    let [x, y, width, height] =
        ["x", "y", "width", "height"].map(|key| value[key].as_i64().unwrap_or_default() as i32);
    Rect::new(x, y, width, height)
}

impl Desktop for Tiling {
    fn windows(&mut self) -> anyhow::Result<Vec<Found>> {
        let workspaces = self.ipc.ask(Sway::WORKSPACES, "")?;
        let visible = list(&workspaces)
            .into_iter()
            .filter(|it| it["visible"] == true)
            .filter_map(|it| Some(it["name"].as_str()?.to_string()))
            .collect();
        let on = Place {
            visible,
            ..Place::default()
        };
        let mut found = Vec::new();
        self.collect(&self.ipc.ask(Sway::TREE, "")?, &on, &mut found);
        Ok(found)
    }

    fn displays(&mut self) -> anyhow::Result<Vec<Display>> {
        let outputs = self.ipc.ask(Sway::OUTPUTS, "")?;
        let workspaces = self.ipc.ask(Sway::WORKSPACES, "")?;
        Ok(list(&outputs)
            .into_iter()
            .filter(|output| output["active"] == true)
            .map(|output| {
                let whole = rect(&output["rect"]);
                let shown = list(&workspaces)
                    .into_iter()
                    .find(|it| it["visible"] == true && it["output"] == output["name"]);
                Display {
                    whole,
                    // Without the bars.
                    work: shown.map_or(whole, |workspace| rect(&workspace["rect"])),
                }
            })
            .collect())
    }

    fn focus(&mut self, id: u64) -> anyhow::Result<()> {
        self.run(id, "focus")?;
        if self.x11.is_some()
            && let Some(window) = window_of(&self.ipc.ask(Sway::TREE, "")?, id)
        {
            crate::x11_keyboard::give_next(window);
        }
        Ok(())
    }

    fn close(&mut self, id: u64) -> anyhow::Result<()> {
        self.run(id, "kill")
    }

    fn bring(&mut self, id: u64) -> anyhow::Result<()> {
        self.run(id, "move container to workspace current")
    }

    fn put(&mut self, id: u64, to: Rect, _maximized: bool) -> anyhow::Result<()> {
        let Rect {
            x,
            y,
            width,
            height,
        } = to;
        self.run(
            id,
            &format!(
                "fullscreen disable, floating enable, resize set width {width} px height {height} px, \
                 move absolute position {x} px {y} px"
            ),
        )
    }

    fn minimize(&mut self, _id: u64) -> anyhow::Result<()> {
        anyhow::bail!("This window manager has no minimized windows.")
    }

    fn full_screen(&mut self, id: u64) -> anyhow::Result<()> {
        self.run(id, "fullscreen toggle")
    }

    fn to_desktop(&mut self, id: u64, by: i32) -> anyhow::Result<()> {
        let workspaces = self.ipc.ask(Sway::WORKSPACES, "")?;
        let now = list(&workspaces)
            .into_iter()
            .find(|it| it["focused"] == true)
            .and_then(|it| it["num"].as_i64())
            .filter(|number| *number > 0);
        // Those with only a name have no next one.
        let to = now.map(|now| now + i64::from(by)).filter(|to| *to > 0);
        let to = to.context(NO_DESKTOP)?;
        self.run(
            id,
            &format!("move container to workspace number {to}, focus"),
        )
    }

    fn tile(&mut self, id: u64) -> anyhow::Result<()> {
        self.run(id, "floating disable")
    }
}
