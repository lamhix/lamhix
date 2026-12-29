//! A small screen of squares on which a part of the real one is chosen: by dragging over it,
//! or with the arrow keys (with Shift they make it larger).

use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, KeyBinding, MouseButton, Window, actions,
    div, prelude::*, px, rgb, rgba,
};
use lamhix_core::placement::{Area, WHOLE};

use crate::launcher::{back_arrow, keycap};
use crate::theme;

actions!(
    grid,
    [
        Left, Right, Up, Down, WiderLeft, WiderRight, TallerUp, TallerDown, Choose, Back
    ]
);

const CONTEXT: &str = "Grid";
const ACROSS: i32 = 12;
const DOWN: i32 = 6;

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("left", Left, Some(CONTEXT)),
        KeyBinding::new("right", Right, Some(CONTEXT)),
        KeyBinding::new("up", Up, Some(CONTEXT)),
        KeyBinding::new("down", Down, Some(CONTEXT)),
        KeyBinding::new("shift-left", WiderLeft, Some(CONTEXT)),
        KeyBinding::new("shift-right", WiderRight, Some(CONTEXT)),
        KeyBinding::new("shift-up", TallerUp, Some(CONTEXT)),
        KeyBinding::new("shift-down", TallerDown, Some(CONTEXT)),
        KeyBinding::new("enter", Choose, Some(CONTEXT)),
        KeyBinding::new("escape", Back, Some(CONTEXT)),
    ]);
}

pub enum Event {
    /// Another part is marked.
    Changed(Area),
    /// This is the one.
    Chosen(Area),
    Back,
}

type Square = (i32, i32);

pub struct GridView {
    focus: FocusHandle,
    /// Two opposite corners of what is marked.
    from: Square,
    to: Square,
    dragging: bool,
    /// By itself, with a line on how it works; otherwise a part of a form.
    alone: bool,
}

impl EventEmitter<Event> for GridView {}

impl Focusable for GridView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The squares at two corners of `area`, those it covers for the most part.
fn squares(area: Area) -> (Square, Square) {
    let near = |at: i32, count: i32| (at * count + WHOLE / 2) / WHOLE;
    let sides = |from: i32, to: i32, count: i32| {
        let first = near(from, count).min(count - 1);
        (first, (near(to, count) - 1).max(first))
    };
    let (left, right) = sides(area.left, area.right, ACROSS);
    let (top, bottom) = sides(area.top, area.bottom, DOWN);
    ((left, top), (right, bottom))
}

fn between(from: Square, to: Square) -> Area {
    let part = |at: i32, count: i32| at * WHOLE / count;
    Area {
        left: part(from.0.min(to.0), ACROSS),
        top: part(from.1.min(to.1), DOWN),
        right: part(from.0.max(to.0) + 1, ACROSS),
        bottom: part(from.1.max(to.1) + 1, DOWN),
    }
}

impl GridView {
    pub fn new(area: Area, alone: bool, cx: &mut Context<Self>) -> Self {
        let (from, to) = squares(area);
        Self {
            focus: cx.focus_handle(),
            from,
            to,
            dragging: false,
            alone,
        }
    }

    fn area(&self) -> Area {
        between(self.from, self.to)
    }

    /// Mark `area`, for one that was typed.
    pub fn mark(&mut self, area: Area, cx: &mut Context<Self>) {
        (self.from, self.to) = squares(area);
        cx.notify();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(Event::Changed(self.area()));
        cx.notify();
    }

    fn shift(&mut self, across: i32, down: i32, cx: &mut Context<Self>) {
        let fits = |square: Square| {
            (0..ACROSS).contains(&(square.0 + across)) && (0..DOWN).contains(&(square.1 + down))
        };
        if fits(self.from) && fits(self.to) {
            self.from = (self.from.0 + across, self.from.1 + down);
            self.to = (self.to.0 + across, self.to.1 + down);
            self.changed(cx);
        }
    }

    fn stretch(&mut self, across: i32, down: i32, cx: &mut Context<Self>) {
        self.to = (
            (self.to.0 + across).clamp(0, ACROSS - 1),
            (self.to.1 + down).clamp(0, DOWN - 1),
        );
        self.changed(cx);
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.dragging) && self.alone {
            cx.emit(Event::Chosen(self.area()));
        }
    }

    fn square(&self, square: Square, size: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::get();
        let inside = |at: i32, from: i32, to: i32| (from.min(to)..=from.max(to)).contains(&at);
        let marked =
            inside(square.0, self.from.0, self.to.0) && inside(square.1, self.from.1, self.to.1);
        div()
            .w(px(size))
            .h(px(size * 0.92))
            .rounded(px(size / 8.))
            .border_1()
            .map(|cell| match marked {
                true => cell
                    .bg(rgba(t.accent << 8 | 0x66))
                    .border_color(rgb(t.accent)),
                false => cell
                    .bg(rgba(t.keycap))
                    .border_color(rgba(t.border))
                    .hover(|cell| cell.bg(rgba(t.hover))),
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.from = square;
                    this.to = square;
                    this.dragging = true;
                    window.focus(&this.focus, cx);
                    this.changed(cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.dragging && this.to != square {
                    this.to = square;
                    this.changed(cx);
                }
            }))
    }
}

impl Render for GridView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::get();
        let (size, gap) = if self.alone { (46., 4.) } else { (15., 2.) };
        let rows: Vec<_> = (0..DOWN)
            .map(|down| {
                let squares: Vec<_> = (0..ACROSS)
                    .map(|across| self.square((across, down), size, cx).into_any_element())
                    .collect();
                div().flex().gap(px(gap)).children(squares)
            })
            .collect();
        let screen = div()
            .flex()
            .flex_col()
            .gap(px(gap))
            .p_2()
            .rounded(px(12.))
            .border_1()
            .border_color(rgba(t.border))
            .bg(rgba(t.footer))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.released(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.released(cx)),
            )
            .children(rows);
        let hint = |label: &'static str, keys: &[&'static str]| {
            let keys = keys.iter().map(|key| keycap(*key).into_any_element());
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .child(label)
                .children(keys.collect::<Vec<_>>())
        };
        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Left, _, cx| this.shift(-1, 0, cx)))
            .on_action(cx.listener(|this, _: &Right, _, cx| this.shift(1, 0, cx)))
            .on_action(cx.listener(|this, _: &Up, _, cx| this.shift(0, -1, cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.shift(0, 1, cx)))
            .on_action(cx.listener(|this, _: &WiderLeft, _, cx| this.stretch(-1, 0, cx)))
            .on_action(cx.listener(|this, _: &WiderRight, _, cx| this.stretch(1, 0, cx)))
            .on_action(cx.listener(|this, _: &TallerUp, _, cx| this.stretch(0, -1, cx)))
            .on_action(cx.listener(|this, _: &TallerDown, _, cx| this.stretch(0, 1, cx)))
            .on_action(cx.listener(|this, _: &Choose, _, cx| cx.emit(Event::Chosen(this.area()))))
            .on_action(cx.listener(|_, _: &Back, _, cx| cx.emit(Event::Back)))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .map(|view| {
                if !self.alone {
                    return view.child(screen);
                }
                view.size_full()
                    .relative()
                    .gap_4()
                    // Where it is on every other page.
                    .child(
                        back_arrow("grid-back")
                            .absolute()
                            .top(px(14.))
                            .left(px(10.))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Back))),
                    )
                    .child(
                        div()
                            .text_size(px(17.))
                            .child("Drag over the part of the screen for your window"),
                    )
                    .child(screen)
                    .child(
                        div()
                            .flex()
                            .gap_4()
                            .text_xs()
                            .text_color(rgb(t.muted))
                            .child(hint("Move it", &["←", "→"]))
                            .child(hint("Make it larger", &["Shift", "→"]))
                            .child(hint("Put the window there", &["enter"]))
                            .child(hint("Back", &["Esc"])),
                    )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squares_and_areas_are_the_same() {
        for text in ["0 0 50 100", "0 0 100 100", "25 50 75 50"] {
            let area = Area::parse(text).unwrap();
            let (from, to) = squares(area);
            assert_eq!(between(from, to), area, "{text}");
            assert_eq!(between(to, from), area, "{text}");
        }
        // One between the squares gets the nearest.
        let (from, to) = squares(Area::parse("20 0 60 100").unwrap());
        assert_eq!((from, to), ((2, 0), (9, 5)));
    }
}
