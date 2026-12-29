//! Picking a part of the screen, for the text in it or to ask the AI about it.
//!
//! "Copy Text From Screen" is for error messages, videos, pictures and apps that don't let
//! you select: the text is on the clipboard once you let go.
//!
//! On Windows each display is covered by a still picture of itself to drag on; macOS has
//! its own way to pick a part of the screen, the one its screenshots use. Linux is in
//! [`linux_screen`](crate::linux_screen).

use gpui::App;

use crate::launcher::LeftChat;
use crate::native;

/// What a part of the screen is picked for.
pub enum For {
    Text,
    /// A question, in this conversation or else a new one.
    Ai(Option<LeftChat>),
}

/// The picked part goes with a question, which is typed next.
fn ask(kept: anyhow::Result<std::path::PathBuf>, open: Option<LeftChat>, cx: &mut App) {
    match kept {
        Ok(picture) => {
            log::info!("a part of the screen to ask about");
            match open {
                Some(open) => open.back(vec![picture], cx),
                None => {
                    let chat = crate::chat::with_files(vec![picture], cx);
                    crate::launcher::show_chat(chat, cx);
                }
            }
        }
        Err(err) => {
            log::error!("could not take a picture of the screen: {err:#}");
            native::notify("Could not see the screen".into(), format!("{err:#}"));
            changed_mind(For::Ai(open), cx);
        }
    }
}

/// Nothing was picked: back to the conversation it was for.
fn changed_mind(purpose: For, cx: &mut App) {
    if let For::Ai(Some(open)) = purpose {
        open.back(Vec::new(), cx);
    }
}

#[cfg(not(target_os = "macos"))]
fn keep(picture: image::RgbaImage) -> anyhow::Result<std::path::PathBuf> {
    let mut png = std::io::Cursor::new(Vec::new());
    // Without the transparency: a screen has none, and some capture it as nothing at all.
    image::DynamicImage::from(picture)
        .to_rgb8()
        .write_to(&mut png, image::ImageFormat::Png)?;
    crate::ai::attach::keep(png.get_ref(), "Screen")
}

/// What was read, or why nothing was.
fn finish(read: anyhow::Result<String>, cx: &mut App) {
    match read {
        Ok(text) if text.trim().is_empty() => {
            log::info!("screen text: none");
            native::notify(
                "No text found".into(),
                "Try again with a little more around the text.".into(),
            );
        }
        Ok(text) => {
            log::info!("screen text: {} characters", text.chars().count());
            let mut start: String = text.chars().take(120).collect();
            if start.len() < text.len() {
                start.push('…');
            }
            native::copy_text(text, cx);
            native::notify("Text copied".into(), start);
        }
        Err(err) => {
            log::error!("could not read the screen: {err:#}");
            native::notify("Could not read the text".into(), format!("{err:#}"));
        }
    }
}

/// Let the user pick a part of the screen (Lamhix has just hidden, or was never shown).
#[cfg(target_os = "windows")]
pub use overlay::run;

#[cfg(target_os = "macos")]
pub fn run(purpose: For, cx: &mut App) {
    use gpui::AppContext as _;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
    }
    // Without the permission the picture would show the desktop and no windows.
    // SAFETY: no arguments; the second one has macOS ask the user, once.
    if !unsafe { CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess() } {
        log::warn!("could not read the screen: Screen Recording is not allowed for Lamhix");
        native::notify(
            "Lamhix can't see the screen yet".into(),
            "Allow Lamhix in System Settings > Privacy & Security > Screen Recording, then \
             start it again."
                .into(),
        );
        return;
    }
    let to_read = matches!(purpose, For::Text);
    let read = cx.background_spawn(async move {
        let path = std::env::temp_dir().join(format!("lamhix-text-{}.png", std::process::id()));
        std::process::Command::new("/usr/sbin/screencapture")
            .args(["-i", "-x", "-o"])
            .arg(&path)
            .status()?;
        // Esc leaves no file.
        if !path.exists() {
            return Ok(None);
        }
        let picked = match to_read {
            true => crate::ocr::read_file(&path).map(Picked::Text),
            false => std::fs::read(&path)
                .map_err(Into::into)
                .and_then(|png| crate::ai::attach::keep(&png, "Screen"))
                .map(Picked::Picture),
        };
        let _ = std::fs::remove_file(&path);
        picked.map(Some)
    });
    done(read, purpose, cx);
}

#[cfg(not(target_os = "windows"))]
enum Picked {
    Text(String),
    Picture(std::path::PathBuf),
}

/// Go on with what was picked, unless the user changed their mind.
#[cfg(not(target_os = "windows"))]
fn done(picked: gpui::Task<anyhow::Result<Option<Picked>>>, purpose: For, cx: &mut App) {
    cx.spawn(async move |cx| {
        let picked = picked.await;
        cx.update(|cx| match (picked, purpose) {
            (Ok(None), purpose) => changed_mind(purpose, cx),
            (Ok(Some(Picked::Text(text))), _) => finish(Ok(text), cx),
            (Ok(Some(Picked::Picture(path))), For::Ai(open)) => ask(Ok(path), open, cx),
            (Ok(Some(Picked::Picture(_))), For::Text) => {}
            (Err(err), For::Ai(open)) => ask(Err(err), open, cx),
            (Err(err), For::Text) => finish(Err(err), cx),
        });
    })
    .detach();
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn run(purpose: For, cx: &mut App) {
    use gpui::AppContext as _;
    let to_read = matches!(purpose, For::Text);
    let read = cx.background_spawn(async move {
        Ok(match to_read {
            true => crate::linux_screen::read()?.map(Picked::Text),
            false => match crate::linux_screen::pick()? {
                Some(picture) => Some(Picked::Picture(keep(picture)?)),
                None => None,
            },
        })
    });
    done(read, purpose, cx);
}

#[cfg(target_os = "windows")]
mod overlay {
    use std::sync::Arc;
    use std::time::Duration;

    use gpui::{
        AnyWindowHandle, App, AppContext as _, Bounds, Context, FocusHandle, Global, ImageFrame,
        KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
        RenderImage, Subscription, Window, WindowBounds, WindowKind, WindowOptions, div, img,
        point, prelude::*, px, rgb, rgba,
    };

    use super::For;
    use crate::{launcher, native, theme};

    /// Smaller than this is a click, not a drag.
    const SMALLEST: f32 = 6.;
    const SHADE: u32 = 0x00000059;

    /// The covers now on the displays.
    #[derive(Default)]
    struct Covers {
        windows: Vec<AnyWindowHandle>,
        /// What a part is picked for, until one is.
        purpose: Option<For>,
    }
    impl Global for Covers {}

    pub fn run(purpose: For, cx: &mut App) {
        if !cx.default_global::<Covers>().windows.is_empty() {
            close(cx);
            return;
        }
        let to_read = matches!(purpose, For::Text);
        cx.default_global::<Covers>().purpose = Some(purpose);
        let under_pointer = native::display_under_pointer();
        for display in cx.displays() {
            let id = display.id();
            let picture = match native::capture_display(id) {
                Ok(picture) => picture,
                Err(err) => {
                    log::error!("could not capture a display: {err:#}");
                    continue;
                }
            };
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Fullscreen(display.bounds())),
                titlebar: None,
                kind: WindowKind::PopUp,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                display_id: Some(id),
                app_id: Some("lamhix".into()),
                focus: under_pointer == Some(id),
                ..Default::default()
            };
            let main = under_pointer == Some(id);
            let opening = cx.open_window(options, move |window, cx| {
                cx.new(|cx| Cover::new(picture, to_read, main, window, cx))
            });
            cx.spawn(async move |cx| match opening.await {
                Ok(handle) => {
                    cx.update(|cx| cx.default_global::<Covers>().windows.push(handle.into()))
                }
                Err(err) => log::error!("could not cover a display: {err:#}"),
            })
            .detach();
        }
    }

    fn close(cx: &mut App) {
        for cover in std::mem::take(&mut cx.default_global::<Covers>().windows) {
            cover.update(cx, |_, window, _| window.remove_window()).ok();
        }
        // A picture of each display and the recognition itself take tens of megabytes.
        cx.spawn(async move |cx| {
            cx.background_executor().timer(launcher::TRIM_AFTER).await;
            cx.update(|cx| {
                if !launcher::is_visible(cx) {
                    native::trim_memory();
                }
            });
        })
        .detach();
    }

    /// Esc or a right-click: nothing is picked.
    fn cancel(cx: &mut App) {
        close(cx);
        if let Some(purpose) = cx.default_global::<Covers>().purpose.take() {
            super::changed_mind(purpose, cx);
        }
    }

    /// A display's picture, darker except for the part being picked.
    struct Cover {
        picture: native::Picture,
        /// For the text in the part, not to ask about it.
        to_read: bool,
        shown: Arc<RenderImage>,
        /// Where the drag started and is now.
        drag: Option<(Point<Pixels>, Point<Pixels>)>,
        /// Says what to do, on the display with the pointer.
        main: bool,
        focus: FocusHandle,
        _activation: Subscription,
    }

    impl Cover {
        fn new(
            picture: native::Picture,
            to_read: bool,
            main: bool,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> Self {
            let (width, height) = (picture.width, picture.height);
            let frame =
                ImageFrame::from_bgra(width, height, picture.pixels.clone(), Duration::ZERO);
            let focus = cx.focus_handle();
            if main {
                window.activate_window();
                window.focus(&focus, cx);
            }
            // Switched to another app: nothing to pick any more.
            let activation = cx.observe_window_activation(window, |_, window, cx| {
                if window.is_window_active() {
                    return;
                }
                cx.spawn(async move |_, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(150))
                        .await;
                    cx.update(|cx| {
                        let active = cx.active_window();
                        let covers = &cx.default_global::<Covers>().windows;
                        if !covers.iter().any(|cover| Some(*cover) == active) {
                            close(cx);
                        }
                    });
                })
                .detach();
            });
            Self {
                shown: Arc::new(RenderImage::from_frames(frame.ok())),
                picture,
                to_read,
                drag: None,
                main,
                focus,
                _activation: activation,
            }
        }

        fn picked(&self) -> Option<Bounds<Pixels>> {
            let (from, to) = self.drag?;
            Some(Bounds::from_corners(
                point(from.x.min(to.x), from.y.min(to.y)),
                point(from.x.max(to.x), from.y.max(to.y)),
            ))
        }

        fn released(&mut self, window: &mut Window, cx: &mut Context<Self>) {
            let Some(picked) = self.picked() else { return };
            self.drag = None;
            cx.notify();
            if f32::from(picked.size.width) < SMALLEST || f32::from(picked.size.height) < SMALLEST {
                return;
            }
            let scale = window.scale_factor();
            let at = |side: Pixels| (f32::from(side) * scale).round().max(0.) as u32;
            let part = self.picture.part(
                at(picked.left()),
                at(picked.top()),
                at(picked.size.width),
                at(picked.size.height),
            );
            if !self.to_read {
                let purpose = cx.default_global::<Covers>().purpose.take();
                let open = match purpose {
                    Some(For::Ai(open)) => open,
                    _ => None,
                };
                let kept = cx.background_spawn(async move { super::keep(part.into_image()?) });
                cx.spawn(async move |_, cx| {
                    cx.update(close);
                    let kept = kept.await;
                    cx.update(|cx| super::ask(kept, open, cx));
                })
                .detach();
                return;
            }
            let read = cx.background_spawn(async move {
                crate::ocr::read(&part.pixels, part.width, part.height, scale)
            });
            cx.spawn(async move |_, cx| {
                cx.update(close);
                let read = read.await;
                cx.update(|cx| super::finish(read, cx));
            })
            .detach();
        }
    }

    impl Render for Cover {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let t = theme::get();
            let shade = || div().absolute().bg(rgba(SHADE));
            let shades = match self.picked() {
                None => vec![shade().size_full()],
                Some(part) => vec![
                    shade().top_0().left_0().w_full().h(part.top()),
                    shade().top(part.bottom()).left_0().w_full().bottom_0(),
                    shade()
                        .top(part.top())
                        .left_0()
                        .w(part.left())
                        .h(part.size.height),
                    shade()
                        .top(part.top())
                        .left(part.right())
                        .right_0()
                        .h(part.size.height),
                    div()
                        .absolute()
                        .top(part.top())
                        .left(part.left())
                        .w(part.size.width)
                        .h(part.size.height)
                        .border_1()
                        .border_color(rgb(t.accent)),
                ],
            };
            div()
                .size_full()
                .relative()
                .overflow_hidden()
                .cursor_crosshair()
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        cx.defer(cancel);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        this.drag = Some((event.position, event.position));
                        cx.notify();
                    }),
                )
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.defer(cancel))
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                    if let Some((_, to)) = &mut this.drag {
                        *to = event.position;
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, window, cx| this.released(window, cx)),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, window, cx| this.released(window, cx)),
                )
                .child(img(self.shown.clone()).absolute().size_full())
                .children(shades)
                .when(self.main && self.drag.is_none(), |cover| {
                    cover.child(
                        div()
                            .absolute()
                            .top(px(40.))
                            .w_full()
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .px_4()
                                    .py_2()
                                    .rounded(px(10.))
                                    .border_1()
                                    .border_color(rgba(t.border))
                                    .bg(rgb(t.panel_solid))
                                    .text_color(rgb(t.text))
                                    .text_sm()
                                    .child(match self.to_read {
                                        true => "Drag over the text to copy it. Esc cancels.",
                                        false => {
                                            "Drag over what you want to ask about. Esc cancels."
                                        }
                                    }),
                            ),
                    )
                })
        }
    }
}
