use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context, Global, Pixels, Window,
    WindowHandle, canvas, fill, point, prelude::*, px, rgba, size,
};

use crate::{native, place_shadow, theme};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown {
    pub around: Bounds<Pixels>,
    pub holds_across: bool,
    pub holds_up: bool,
}

#[derive(Default)]
struct Open {
    window: Option<WindowHandle<CenterLines>>,
    shown: Option<Shown>,
    turn: u64,
}
impl Global for Open {}

struct CenterLines {
    shown: Shown,
    cut: bool,
}

pub struct Showing(AsyncApp);

impl Drop for Showing {
    fn drop(&mut self) {
        self.0.spawn(async move |cx| cx.update(close)).detach();
    }
}

pub fn open(shown: Shown, window: &Window, cx: &mut App) -> Option<Showing> {
    let display = window.display(cx).or_else(|| cx.primary_display())?;
    close(cx);
    let open = cx.default_global::<Open>();
    open.shown = Some(shown);
    let turn = open.turn;
    let options = place_shadow::over_display(&*display);
    let opening = cx.open_window(options, move |window, cx| {
        native::let_mouse_through(window);
        let lines = CenterLines {
            shown,
            cut: place_shadow::must_be_cut(),
        };
        lines.cut_out(window);
        cx.new(|_| lines)
    });
    cx.spawn(async move |cx| {
        let opened = opening.await;
        cx.update(|cx| match opened {
            Ok(window) => {
                window
                    .update(cx, |_, window, _| place_shadow::cover_display(window))
                    .ok();
                let open = cx.default_global::<Open>();
                if open.turn != turn {
                    remove(window, cx);
                    return;
                }
                open.window = Some(window);
                if let Some(shown) = open.shown {
                    show(shown, cx);
                }
            }
            Err(err) => log::warn!("could not show the middle of the screen: {err:#}"),
        });
    })
    .detach();
    Some(Showing(cx.to_async()))
}

pub fn show(shown: Shown, cx: &mut App) {
    let open = cx.default_global::<Open>();
    open.shown = Some(shown);
    if let Some(window) = open.window {
        window
            .update(cx, |lines, window, cx| {
                if lines.shown != shown {
                    lines.shown = shown;
                    lines.cut_out(window);
                    cx.notify();
                }
            })
            .ok();
    }
}

fn close(cx: &mut App) {
    let open = cx.default_global::<Open>();
    open.turn += 1;
    open.shown = None;
    if let Some(window) = open.window.take() {
        remove(window, cx);
    }
}

fn remove(window: WindowHandle<CenterLines>, cx: &mut App) {
    AnyWindowHandle::from(window)
        .update(cx, |_, window, _| window.remove_window())
        .ok();
}

fn lines(shown: Shown, screen: gpui::Size<Pixels>) -> [(Bounds<Pixels>, bool); 4] {
    let thick = |holds: bool| if holds { px(2.) } else { px(1.) };
    let (across, up) = (thick(shown.holds_across), thick(shown.holds_up));
    let (left, top) = ((screen.width - across) / 2., (screen.height - up) / 2.);
    let (left, top) = (left.floor(), top.floor());
    let around = shown.around;
    let down = |from: Pixels, to: Pixels| {
        let line = Bounds::new(point(left, from), size(across, (to - from).max(px(0.))));
        (line, shown.holds_across)
    };
    let along = |from: Pixels, to: Pixels| {
        let line = Bounds::new(point(from, top), size((to - from).max(px(0.)), up));
        (line, shown.holds_up)
    };
    let crosses_down = around.left() <= left && left < around.right();
    let crosses_along = around.top() <= top && top < around.bottom();
    let (above, below) = match crosses_down {
        true => (around.top(), around.bottom()),
        false => (screen.height, screen.height),
    };
    let (before, after) = match crosses_along {
        true => (around.left(), around.right()),
        false => (screen.width, screen.width),
    };
    [
        down(px(0.), above),
        down(below, screen.height),
        along(px(0.), before),
        along(after, screen.width),
    ]
}

impl CenterLines {
    fn cut_out(&self, window: &Window) {
        #[cfg(all(unix, not(target_os = "macos")))]
        if self.cut {
            use lamhix_core::placement::Rect;
            let scale = window.scale_factor();
            let whole = |at: Pixels| (f32::from(at) * scale).round() as i32;
            let parts = lines(self.shown, window.viewport_size()).map(|(line, _)| {
                Rect::new(
                    whole(line.left()),
                    whole(line.top()),
                    whole(line.size.width),
                    whole(line.size.height),
                )
            });
            crate::x11_mouse::shape(window, Some(parts.to_vec()));
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let _ = (window, self.cut);
    }
}

impl Render for CenterLines {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let shown = self.shown;
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let accent = theme::get().accent << 8;
                for (line, holds) in lines(shown, window.viewport_size()) {
                    let strength = if holds { 0xff } else { 0x80 };
                    window.paint_quad(fill(line, rgba(accent | strength)));
                }
            },
        )
        .size_full()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_stop_at_lamhix() {
        let screen = size(px(1920.), px(1080.));
        let at = |left, top| Shown {
            around: Bounds::new(point(px(left), px(top)), size(px(720.), px(468.))),
            holds_across: false,
            holds_up: false,
        };
        let lengths = |shown| {
            lines(shown, screen).map(|(line, _)| f32::from(line.size.width.max(line.size.height)))
        };
        assert_eq!(lengths(at(600., 306.)), [306., 306., 600., 600.]);
        assert_eq!(lengths(at(8., 8.)), [1080., 1., 1920., 1.]);
        assert_eq!(lengths(at(600., 8.)), [8., 604., 1920., 1.]);
    }
}
