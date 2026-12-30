use std::ops::Range;

use gpui::{
    ClipboardItem, Context, EntityId, HighlightStyle, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, Point, SharedString, StyledText, TextLayout, Window, combine_highlights, rgba,
};
use lamhix_core::ai::markdown::Kind;
use unicode_segmentation::UnicodeSegmentation as _;

use super::Launcher;
use crate::text_input::{self, word_at};
use crate::theme;

pub(super) type Key = [usize; 3];

struct Piece {
    key: Key,
    mark: String,
    text: SharedString,
    layout: TextLayout,
}

#[derive(Default)]
pub(super) struct Selection {
    chat: Option<EntityId>,
    pieces: Vec<Piece>,
    from: (Key, usize),
    to: (Key, usize),
    dragging: bool,
}

impl Selection {
    pub(super) fn begin(&mut self, chat: EntityId) {
        self.pieces.clear();
        if self.chat != Some(chat) {
            self.chat = Some(chat);
            self.clear();
        }
    }

    pub(super) fn draw(
        &mut self,
        key: Key,
        kind: &Kind,
        text: impl Into<SharedString>,
        styles: impl IntoIterator<Item = (Range<usize>, HighlightStyle)>,
    ) -> StyledText {
        let text = text.into();
        let mark = HighlightStyle {
            background_color: Some(rgba(theme::get().selection).into()),
            ..Default::default()
        };
        let selected = (self.range(key, &text), mark);
        let styles: Vec<_> = combine_highlights(styles, [(selected.0.clone(), mark)])
            .map(|(range, mut style)| {
                let inside = selected.0.contains(&range.start);
                if inside {
                    style.background_color = mark.background_color;
                }
                (range, style)
            })
            .collect();
        let drawn = StyledText::new(text.clone()).with_highlights(styles);
        self.pieces.push(Piece {
            key,
            mark: match kind {
                Kind::Entry(mark, _) => format!("{mark} "),
                _ => String::new(),
            },
            text,
            layout: drawn.layout().clone(),
        });
        drawn
    }

    pub(super) fn is_empty(&self) -> bool {
        self.from == self.to
    }

    fn clear(&mut self) {
        self.to = self.from;
        self.dragging = false;
    }

    fn range(&self, key: Key, text: &str) -> Range<usize> {
        let (first, last) = (self.from.min(self.to), self.from.max(self.to));
        if self.is_empty() || key < first.0 || key > last.0 {
            return 0..0;
        }
        let inside = |at: usize| {
            (0..=at.min(text.len()))
                .rev()
                .find(|at| text.is_char_boundary(*at))
        };
        let start = if key == first.0 { first.1 } else { 0 };
        let end = if key == last.0 { last.1 } else { text.len() };
        inside(start).unwrap_or(0)..inside(end).unwrap_or(0)
    }

    pub(super) fn text(&self) -> String {
        let mut all = String::new();
        let mut before: Option<&Piece> = None;
        for piece in &self.pieces {
            let range = self.range(piece.key, &piece.text);
            if range.is_empty() {
                continue;
            }
            if let Some(before) = before {
                let together = before.key[..2] == piece.key[..2]
                    || !before.mark.is_empty() && !piece.mark.is_empty();
                all.push_str(if together { "\n" } else { "\n\n" });
                all.push_str(&piece.mark);
            }
            all.push_str(&piece.text[range]);
            before = Some(piece);
        }
        all
    }

    fn piece_at(&self, position: Point<Pixels>) -> Option<&Piece> {
        let above = |piece: &&Piece| piece.layout.bounds().top() <= position.y;
        self.pieces.iter().rev().find(above).or(self.pieces.first())
    }

    fn place(&self, position: Point<Pixels>) -> Option<(Key, usize)> {
        let piece = self.piece_at(position)?;
        let (Ok(at) | Err(at)) = piece.layout.index_for_position(position);
        let letter = piece.text.get(at..).and_then(|rest| {
            let letter = rest.graphemes(true).next()?;
            Some(at + letter.len())
        });
        let x = |at| piece.layout.position_for_index(at);
        let next = letter.filter(|next| {
            let (Some(here), Some(there)) = (x(at), x(*next)) else {
                return false;
            };
            here.y == there.y && (there.x - position.x).abs() < (here.x - position.x).abs()
        });
        Some((piece.key, next.unwrap_or(at)))
    }

    fn press(&mut self, position: Point<Pixels>, clicks: usize) {
        let Some(place) = self.place(position) else {
            return;
        };
        (self.from, self.to, self.dragging) = (place, place, true);
        let piece = self.piece_at(position);
        let Some(piece) = piece.filter(|piece| piece.layout.bounds().contains(&position)) else {
            return;
        };
        let range = match clicks {
            0 | 1 => return,
            2 => {
                let (Ok(at) | Err(at)) = piece.layout.index_for_position(position);
                word_at(&piece.text, at)
            }
            _ => 0..piece.text.len(),
        };
        let key = piece.key;
        (self.from, self.to, self.dragging) = ((key, range.start), (key, range.end), false);
    }
}

impl Launcher {
    pub(super) fn press_in_chat(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut selection = self.selection.borrow_mut();
        selection.press(event.position, event.click_count);
        drop(selection);
        let focus = self.input.update(cx, |input, cx| {
            input.unselect(cx);
            gpui::Focusable::focus_handle(input, cx)
        });
        window.focus(&focus, cx);
        window.prevent_default();
        cx.notify();
    }

    pub(super) fn drag_in_chat(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let mut selection = self.selection.borrow_mut();
        if !selection.dragging {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            selection.dragging = false;
            return;
        }
        if let Some(place) = selection.place(event.position)
            && selection.to != place
        {
            selection.to = place;
            cx.notify();
        }
    }

    pub(super) fn release_in_chat(&mut self) {
        self.selection.borrow_mut().dragging = false;
    }

    pub(super) fn unselect_chat(&mut self, cx: &mut Context<Self>) {
        let mut selection = self.selection.borrow_mut();
        if !selection.is_empty() {
            selection.clear();
            cx.notify();
        }
    }

    pub(super) fn selected_in_chat(&self) -> Option<String> {
        self.chat.as_ref()?;
        let selection = self.selection.borrow();
        (!selection.is_empty())
            .then(|| selection.text())
            .filter(|text| !text.trim().is_empty())
    }

    pub(super) fn copy_selected(
        &mut self,
        _: &text_input::Copy,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.input.read(cx).has_selection() {
            return;
        }
        if let Some(text) = self.selected_in_chat() {
            log::info!(
                "copied {} characters of the conversation",
                text.chars().count()
            );
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            cx.stop_propagation();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selection(pieces: &[(Key, &str, &str)]) -> Selection {
        let pieces = pieces.iter().map(|(key, mark, text)| Piece {
            key: *key,
            mark: mark.to_string(),
            text: text.to_string().into(),
            layout: TextLayout::default(),
        });
        Selection {
            pieces: pieces.collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_part_of_an_answer_is_copied() {
        let mut all = selection(&[
            ([0, 0, 0], "", "why?"),
            ([1, 0, 0], "", "It is blue."),
            ([1, 1, 0], "• ", "red"),
            ([1, 2, 0], "• ", "أزرق"),
            ([1, 3, 0], "", "let a;"),
            ([1, 3, 1], "", "let b;"),
        ]);
        assert!(all.is_empty() && all.text().is_empty());
        (all.from, all.to) = (([1, 0, 0], 6), ([1, 0, 0], 10));
        assert_eq!(all.text(), "blue");
        (all.from, all.to) = (([1, 0, 0], 10), ([1, 0, 0], 6));
        assert_eq!(all.text(), "blue");
        (all.from, all.to) = (([1, 3, 1], 3), ([1, 0, 0], 6));
        assert_eq!(all.text(), "blue.\n\n• red\n• أزرق\n\nlet a;\nlet");
        (all.from, all.to) = (([1, 2, 0], 3), ([1, 2, 0], 90));
        assert_eq!(all.text(), "زرق");
        all.clear();
        assert!(all.is_empty());
    }
}
