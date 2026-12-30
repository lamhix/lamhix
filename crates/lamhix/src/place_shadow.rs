//! The shadow of a window that the mouse is placing: where it will be when the keys are let
//! go of, with the name of the place and how to leave the window alone. One see-through window over the display, which takes
//! neither the keyboard nor the mouse.

use std::time::{Duration, Instant};

use gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, DisplayId, FontWeight, Global, Pixels,
    SharedString, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, div, point, prelude::*, px, rgb, rgba, size,
};
use lamhix_core::placement::Rect;

use crate::{native, theme};

/// How long it takes to glide from one place to the next.
const GLIDE: Duration = Duration::from_millis(110);

/// What is shown, in parts of the display.
#[derive(Clone, Copy, PartialEq)]
struct Part {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

impl Part {
    fn of(place: Rect, display: Rect) -> Self {
        let part = |at: i32, size: i32| at as f32 / size.max(1) as f32;
        Self {
            left: part(place.x - display.x, display.width),
            top: part(place.y - display.y, display.height),
            width: part(place.width, display.width),
            height: part(place.height, display.height),
        }
    }

    fn between(self, to: Self, done: f32) -> Self {
        let at = |from: f32, to: f32| from + (to - from) * done;
        Self {
            left: at(self.left, to.left),
            top: at(self.top, to.top),
            width: at(self.width, to.width),
            height: at(self.height, to.height),
        }
    }
}

#[derive(Default)]
struct Shown {
    display: Option<DisplayId>,
    window: Option<WindowHandle<Shadow>>,
    /// What to show once the window is there.
    next: Option<(Part, &'static str)>,
    /// Counts the windows, so that one that opens too late closes again.
    turn: u64,
}
impl Global for Shown {}

struct Shadow {
    from: Part,
    to: Part,
    since: Instant,
    name: SharedString,
    /// Nothing can be seen through here (X11 without a compositor): only a line around the
    /// place and its name are shown, and the window is cut to those.
    cut: bool,
}

/// How large the name is where the window is cut to it.
#[cfg(all(unix, not(target_os = "macos")))]
const NAME: (f32, f32) = (260., 68.);
const LINE: f32 = 3.;
/// A little inside, so that two places side by side are two.
const EDGE: f32 = 5.;

/// Show that a window goes to `place` on `display`, both in the pixels of the system.
pub fn show(place: Rect, display: Rect, name: &'static str, cx: &mut App) {
    let part = Part::of(place, display);
    let on = native::display_under_pointer().or_else(|| cx.primary_display().map(|it| it.id()));
    let shown = cx.default_global::<Shown>();
    if shown.display.is_some() && shown.display != on {
        hide(cx);
    }
    let shown = cx.default_global::<Shown>();
    shown.next = Some((part, name));
    if let Some(window) = shown.window {
        window
            .update(cx, |shadow, window, cx| {
                shadow.go_to(part, name, window, cx)
            })
            .ok();
        return;
    }
    if shown.display.is_none() {
        shown.display = on;
        open(on, cx);
    }
}

pub fn hide(cx: &mut App) {
    let shown = cx.default_global::<Shown>();
    shown.turn += 1;
    shown.display = None;
    shown.next = None;
    if let Some(window) = shown.window.take() {
        let window: AnyWindowHandle = window.into();
        window
            .update(cx, |_, window, _| window.remove_window())
            .ok();
    }
}

fn open(on: Option<DisplayId>, cx: &mut App) {
    let Some(display) = cx.displays().into_iter().find(|it| Some(it.id()) == on) else {
        return;
    };
    let turn = cx.default_global::<Shown>().turn;
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(display.bounds())),
        titlebar: None,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: on,
        window_background: WindowBackgroundAppearance::Transparent,
        app_id: Some("lamhix".into()),
        focus: false,
        ..Default::default()
    };
    let Some((part, name)) = cx.default_global::<Shown>().next else {
        return;
    };
    let opening = cx.open_window(options, move |window, cx| {
        native::let_mouse_through(window);
        #[cfg(all(unix, not(target_os = "macos")))]
        let cut = !native::on_wayland() && !crate::x11_mouse::see_through();
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let cut = false;
        let shadow = Shadow {
            from: part,
            to: part,
            since: Instant::now(),
            name: name.into(),
            cut,
        };
        shadow.cut_out(window);
        cx.new(|_| shadow)
    });
    cx.spawn(async move |cx| {
        let opened = opening.await;
        #[cfg(target_os = "macos")]
        if let Ok(window) = &opened
            && let Ok(Some(view)) = window.update(cx, |_, window, _| native::mac_view(window))
        {
            // SAFETY: nothing has closed the window since the line before, and windows are
            // opened on the main thread.
            unsafe { crate::mac_mouse::cover_display(view) };
        }
        cx.update(|cx| {
            let shown = cx.default_global::<Shown>();
            match opened {
                Ok(window) if shown.turn == turn => {
                    shown.window = Some(window);
                    if let Some((part, name)) = shown.next {
                        window
                            .update(cx, |shadow, window, cx| {
                                shadow.go_to(part, name, window, cx)
                            })
                            .ok();
                    }
                }
                // The keys were let go of meanwhile.
                Ok(window) => {
                    window
                        .update(cx, |_, window, _| window.remove_window())
                        .ok();
                }
                Err(err) => log::warn!("could not show where the window goes: {err:#}"),
            }
        });
    })
    .detach();
}

impl Shadow {
    /// Leave only what is drawn of the window, where the rest would be black.
    fn cut_out(&self, window: &Window) {
        #[cfg(all(unix, not(target_os = "macos")))]
        if self.cut {
            let (screen, scale) = (window.viewport_size(), window.scale_factor());
            let (width, height) = (f32::from(screen.width), f32::from(screen.height));
            let to = &self.to;
            let (left, top) = (to.left * width + EDGE, to.top * height + EDGE);
            let right = (to.left + to.width) * width - EDGE;
            let bottom = (to.top + to.height) * height - EDGE;
            let (middle, center) = ((left + right) / 2., (top + bottom) / 2.);
            let rect = |x: f32, y: f32, width: f32, height: f32| {
                let [x, y, width, height] =
                    [x, y, width, height].map(|it| (it * scale).round() as i32);
                Rect::new(x, y, width, height)
            };
            let parts = vec![
                rect(left, top, right - left, LINE),
                rect(left, bottom - LINE, right - left, LINE),
                rect(left, top, LINE, bottom - top),
                rect(right - LINE, top, LINE, bottom - top),
                rect(middle - NAME.0 / 2., center - NAME.1 / 2., NAME.0, NAME.1),
            ];
            crate::x11_mouse::shape(window, Some(parts));
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let _ = window;
    }

    fn go_to(&mut self, to: Part, name: &'static str, window: &Window, cx: &mut Context<Self>) {
        if self.to == to && self.name == name {
            return;
        }
        self.from = if self.cut { to } else { self.now().0 };
        self.to = to;
        self.since = Instant::now();
        self.name = name.into();
        self.cut_out(window);
        cx.notify();
    }

    /// Where it is on its way, and whether it is there.
    fn now(&self) -> (Part, bool) {
        let done = self.since.elapsed().as_secs_f32() / GLIDE.as_secs_f32();
        if done >= 1. {
            return (self.to, true);
        }
        // Fast at first, then slower.
        let left = 1. - done;
        (self.from.between(self.to, 1. - left * left * left), false)
    }
}

impl Render for Shadow {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (part, there) = self.now();
        if !there {
            window.request_animation_frame();
        }
        let t = theme::get();
        let screen = window.viewport_size();
        let along = |part: f32, size: Pixels| px((part * f32::from(size)).round());
        let place = Bounds::new(
            point(
                along(part.left, screen.width),
                along(part.top, screen.height),
            ),
            size(
                along(part.width, screen.width),
                along(part.height, screen.height),
            ),
        );
        let name = div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .map(|name| match self.cut {
                #[cfg(all(unix, not(target_os = "macos")))]
                true => name.w(px(NAME.0)).h(px(NAME.1)),
                _ => name.px_4().py_2().rounded(px(10.)),
            })
            .border_1()
            .border_color(rgb(t.accent))
            .bg(rgb(t.panel_solid))
            .text_color(rgb(t.text))
            .text_lg()
            .font_weight(FontWeight::MEDIUM)
            .child(self.name.clone())
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::NORMAL)
                    .text_color(rgb(t.muted))
                    .child("Esc leaves it where it is"),
            );
        let edge = px(EDGE);
        div().size_full().relative().child(
            div()
                .absolute()
                .left(place.left() + edge)
                .top(place.top() + edge)
                .w(place.size.width - edge * 2.)
                .h(place.size.height - edge * 2.)
                .flex()
                .items_center()
                .justify_center()
                .when(!self.cut, |it| it.rounded(px(12.)))
                .border(px(LINE))
                .border_color(rgb(t.accent))
                .bg(rgba(t.accent << 8 | 0x3d))
                .child(name),
        )
    }
}
