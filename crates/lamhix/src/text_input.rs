use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, AvailableSpace, Bounds, ClipboardItem, Context, CursorStyle, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, Font,
    GlobalElementId, Hsla, IndentAdjustment, KeyBinding, LayoutId, LineFragment, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, ScrollEvent,
    ShapedLine, SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div,
    fill, point, prelude::*, px, relative, size,
};
use lamhix_core::ai::markdown::right_to_left;
use unicode_segmentation::UnicodeSegmentation as _;

use crate::text_row::Row;

actions!(
    text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Paste,
        Cut,
        Copy
    ]
);

const CONTEXT: &str = "TextInput";
const CURSOR_WIDTH: Pixels = px(2.);

macro_rules! primary {
    ($key:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    };
}
pub(crate) use primary;

pub const UNDO_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-z"
} else {
    "ctrl-z"
};

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some(CONTEXT)),
        KeyBinding::new("delete", Delete, Some(CONTEXT)),
        KeyBinding::new("left", Left, Some(CONTEXT)),
        KeyBinding::new("right", Right, Some(CONTEXT)),
        KeyBinding::new("shift-left", SelectLeft, Some(CONTEXT)),
        KeyBinding::new("shift-right", SelectRight, Some(CONTEXT)),
        KeyBinding::new(primary!("a"), SelectAll, Some(CONTEXT)),
        KeyBinding::new(primary!("v"), Paste, Some(CONTEXT)),
        KeyBinding::new(primary!("c"), Copy, Some(CONTEXT)),
        KeyBinding::new(primary!("x"), Cut, Some(CONTEXT)),
        KeyBinding::new("home", Home, Some(CONTEXT)),
        KeyBinding::new("end", End, Some(CONTEXT)),
    ]);
}

pub struct InputEdited;

pub type Colors = fn() -> [Hsla; 3];

pub struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    colors: Colors,
    line_break: &'static str,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    completion: SharedString,
    most_rows: usize,
    wrapped: Option<Wrapped>,
    drawn: Option<Drawn>,
    scroll: Point<Pixels>,
    follows_cursor: bool,
    is_selecting: bool,
    typed: bool,
}

impl EventEmitter<InputEdited> for TextInput {}

impl TextInput {
    pub fn new(
        placeholder: impl Into<SharedString>,
        colors: Colors,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: SharedString::default(),
            placeholder: placeholder.into(),
            colors,
            line_break: " ",
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            completion: SharedString::default(),
            most_rows: 1,
            wrapped: None,
            drawn: None,
            scroll: Point::default(),
            follows_cursor: true,
            is_selecting: false,
            typed: false,
        }
    }

    pub fn set_line_break(&mut self, with: &'static str) {
        self.line_break = with;
    }

    pub fn grow_to_rows(&mut self, most: usize) {
        self.most_rows = most.max(1);
    }

    pub fn set_placeholder(&mut self, text: &'static str) {
        self.placeholder = text.into();
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.content = text.to_string().into();
        self.typed = false;
        self.selected_range = self.content.len()..self.content.len();
        self.selection_reversed = false;
        self.follows_cursor = true;
        self.marked_range = None;
        self.completion = SharedString::default();
        cx.emit(InputEdited);
        cx.notify();
    }

    pub fn set_completion(&mut self, rest: Option<String>) {
        self.completion = rest.unwrap_or_default().into();
    }

    pub fn at_end(&self) -> bool {
        self.marked_range.is_none()
            && self.selected_range == (self.content.len()..self.content.len())
    }

    pub fn typed_at_end(&self) -> bool {
        self.typed && self.at_end()
    }

    pub fn has_selection(&self) -> bool {
        !self.selected_range.is_empty()
    }

    pub fn unselect(&mut self, cx: &mut Context<Self>) {
        let at = self.cursor_offset();
        self.selected_range = at..at;
        self.selection_reversed = false;
        self.follows_cursor = true;
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if self.content.is_empty() {
            return;
        }
        self.content = SharedString::default();
        self.typed = false;
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.follows_cursor = true;
        self.marked_range = None;
        self.completion = SharedString::default();
        cx.emit(InputEdited);
        cx.notify();
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx)
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.at_end() && !self.completion.is_empty() {
            self.set_text(&format!("{}{}", self.content, self.completion), cx);
        } else if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx)
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx)
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if self.cursor_offset() == prev {
                return;
            }
            self.select_to(prev, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if self.cursor_offset() == next {
                return;
            }
            self.select_to(next, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.click_count > 1 {
            let range = match event.click_count {
                2 => word_at(&self.content, self.index_for_mouse_position(event.position)),
                _ => 0..self.content.len(),
            };
            self.is_selecting = false;
            self.move_to(range.start, window, cx);
            return self.select_to(range.end, window, cx);
        }
        self.is_selecting = true;
        if event.modifiers.shift {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        } else {
            self.move_to(self.index_for_mouse_position(event.position), window, cx)
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &pasted(&text, self.line_break), window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        self.follows_cursor = true;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        match &self.drawn {
            Some(drawn) if !self.content.is_empty() => {
                drawn.index_for_point(position).min(self.content.len())
            }
            _ => 0,
        }
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drawn) = &self.drawn else { return };
        let hidden = drawn.hidden_height();
        if hidden <= px(0.) {
            return;
        }
        let by = event.delta.pixel_delta(drawn.row_height).y;
        self.scroll.y = (self.scroll.y - by).clamp(px(0.), hidden);
        self.follows_cursor = false;
        cx.stop_propagation();
        cx.notify();
    }

    fn rows(
        &mut self,
        width: Pixels,
        font: &Font,
        font_size: Pixels,
        window: &Window,
    ) -> Rc<[Range<usize>]> {
        if self.most_rows == 1 {
            return std::iter::once(0..self.content.len()).collect();
        }
        let width = width.floor();
        let before = self.wrapped.take();
        let before = before.filter(|one| one.width == width && one.font_size == font_size);
        let before = before.unwrap_or_default();
        if before.text == self.content && !before.rows.is_empty() {
            return self.wrapped.insert(before).rows.clone();
        }
        let mut wrapper = window.text_system().line_wrapper(font.clone(), font_size);
        let rows: Rc<[_]> = wrap_again(&before.text, &before.rows, &self.content, |line| {
            wrapper
                .wrap_line(
                    &[LineFragment::text(line)],
                    (width - CURSOR_WIDTH).max(font_size),
                    IndentAdjustment::NoIndent,
                )
                .map(|boundary| boundary.ix)
                .collect()
        })
        .into();
        self.wrapped = Some(Wrapped {
            text: self.content.clone(),
            width,
            font_size,
            rows: rows.clone(),
        });
        rows
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.follows_cursor = true;
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        self.follows_cursor = true;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        self.typed = true;
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.follows_cursor = true;
        self.marked_range.take();
        window.notify_text_input_changed(&self.focus_handle);
        self.completion = SharedString::default();
        cx.emit(InputEdited);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        self.typed = true;
        self.marked_range =
            (!new_text.is_empty()).then(|| range.start..range.start + new_text.len());
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        self.follows_cursor = true;
        window.notify_text_input_changed(&self.focus_handle);
        self.completion = SharedString::default();
        cx.emit(InputEdited);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let drawn = self.drawn.as_ref()?;
        if drawn.text != self.content {
            return None;
        }
        let range = self.range_from_utf16(&range_utf16);
        let start = drawn.place_of(range.start);
        let end = drawn.place_of(range.end);
        let end = if end.y == start.y { end.x } else { start.x };
        let at = bounds.origin + point(start.x.min(end), start.y);
        let width = start.x.max(end) - start.x.min(end);
        Some(Bounds::new(at, size(width, drawn.row_height)))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let drawn = self.drawn.as_ref()?;
        if drawn.text != self.content || !drawn.bounds.contains(&point) {
            return None;
        }
        Some(self.offset_to_utf16(drawn.index_for_point(point)))
    }
}

fn pasted(text: &str, line_break: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim_matches('\n')
        .replace('\n', line_break)
}

fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

fn wrap(text: &str, mut breaks: impl FnMut(&str) -> Vec<usize>) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let mut line_start = 0;
    for line in text.split('\n') {
        let mut start = line_start;
        for at in breaks(line) {
            rows.push(start..line_start + at);
            start = line_start + at;
        }
        rows.push(start..line_start + line.len());
        line_start += line.len() + 1;
    }
    rows
}

fn wrap_again(
    before: &str,
    rows: &[Range<usize>],
    text: &str,
    breaks: impl FnMut(&str) -> Vec<usize>,
) -> Vec<Range<usize>> {
    if rows.is_empty() {
        return wrap(text, breaks);
    }
    let (old, new) = (before.as_bytes(), text.as_bytes());
    let same = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let start = new[..same]
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |at| at + 1);
    let ends = old[start..].iter().rev().zip(new[start..].iter().rev());
    let same = ends.take_while(|(a, b)| a == b).count();
    let tail = &new[new.len() - same..];
    let line_break = tail.iter().position(|byte| *byte == b'\n');
    let kept = line_break.map_or(0, |at| same - at);
    let (old_end, end) = (old.len() - kept, new.len() - kept);

    let first = rows.partition_point(|row| row.start < start);
    let mut again = rows[..first].to_vec();
    let changed = wrap(&text[start..end], breaks).into_iter();
    again.extend(changed.map(|row| row.start + start..row.end + start));
    if kept > 0 {
        let after = rows.partition_point(|row| row.start <= old_end);
        let moved = |at: usize| at - old_end + end;
        again.extend(
            rows[after..]
                .iter()
                .map(|row| moved(row.start)..moved(row.end)),
        );
    }
    again
}

fn row_of(rows: &[Range<usize>], index: usize) -> usize {
    rows.partition_point(|row| row.start <= index)
        .saturating_sub(1)
}

fn scrolled_to(start: Pixels, end: Pixels, room: Pixels, scroll: Pixels) -> Pixels {
    scroll.min(start).max(end - room)
}

fn reads_from_the_right(text: &str, row: &Range<usize>) -> bool {
    let start = text[..row.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[row.end..]
        .find('\n')
        .map_or(text.len(), |at| row.end + at);
    right_to_left(&text[start..end])
}

#[derive(Default)]
struct Wrapped {
    text: SharedString,
    width: Pixels,
    font_size: Pixels,
    rows: Rc<[Range<usize>]>,
}

struct Drawn {
    text: SharedString,
    bounds: Bounds<Pixels>,
    scroll: Point<Pixels>,
    row_height: Pixels,
    rows: Rc<[Range<usize>]>,
    first: usize,
    lines: Vec<Row>,
}

impl Drawn {
    fn hidden_height(&self) -> Pixels {
        self.row_height * self.rows.len() as f32 - self.bounds.size.height
    }

    fn line(&self, row: usize) -> Option<&Row> {
        self.lines.get(row.checked_sub(self.first)?)
    }

    fn place_of(&self, index: usize) -> Point<Pixels> {
        let row = row_of(&self.rows, index);
        let x = self
            .line(row)
            .map_or(px(0.), |line| line.place_of(index - self.rows[row].start));
        point(x, self.row_height * row as f32) - self.scroll
    }

    fn index_for_point(&self, at: Point<Pixels>) -> usize {
        let inside = at - self.bounds.origin + self.scroll;
        if inside.y < px(0.) {
            return 0;
        }
        let row = (inside.y / self.row_height) as usize;
        let Some(range) = self.rows.get(row) else {
            return self.text.len();
        };
        let Some(line) = self.line(row) else {
            return range.start;
        };
        let index = range.start + line.index_at(inside.x);
        let goes_on = self
            .rows
            .get(row + 1)
            .is_some_and(|next| next.start == range.end);
        if goes_on && index == range.end {
            let last = self.text[range.clone()].grapheme_indices(true).next_back();
            return range.start + last.map_or(0, |(at, _)| at);
        }
        index
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    drawn: Drawn,
    completion: Option<(Point<Pixels>, ShapedLine)>,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let row_height = window.line_height();
        let most_rows = self.input.read(cx).most_rows;
        if most_rows == 1 {
            style.size.height = row_height.into();
            return (window.request_layout(style, [], cx), ());
        }
        let text_style = window.text_style();
        let font = text_style.font();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let input = self.input.clone();
        let layout = window.request_measured_layout(style, move |known, room, window, cx| {
            let room = match room.width {
                AvailableSpace::Definite(width) => Some(width),
                _ => None,
            };
            let Some(width) = known.width.or(room) else {
                return size(px(0.), row_height);
            };
            let rows = input.update(cx, |input, _| {
                input.rows(width, &font, font_size, window).len()
            });
            size(width, row_height * rows.min(most_rows) as f32)
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let row_height = window.line_height();
        let rows = self.input.update(cx, |input, _| {
            input.rows(bounds.size.width, &style.font(), font_size, window)
        });
        let input = self.input.read(cx);
        let content = input.content.clone();
        let selected = input.selected_range.clone();
        let cursor = input.cursor_offset();
        let marked = input.marked_range.clone().unwrap_or_default();
        let [placeholder_color, cursor_color, selection_color] = (input.colors)();

        let cursor_row = row_of(&rows, cursor);
        let height = row_height * rows.len() as f32;
        let mut scroll = input.scroll;
        if input.follows_cursor {
            let top = row_height * cursor_row as f32;
            scroll.y = scrolled_to(top, top + row_height, bounds.size.height, scroll.y);
        }
        scroll.y = scroll.y.min(height - bounds.size.height).max(px(0.));
        let first = (scroll.y / row_height) as usize;
        let last = ((scroll.y + bounds.size.height) / row_height).ceil() as usize;

        let run = |len: usize, color: Hsla| TextRun {
            len,
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shape = |text: SharedString, runs: &[TextRun]| {
            window.text_system().shape_line(text, font_size, runs, None)
        };
        let lines: Vec<_> = if content.is_empty() {
            let text = input.placeholder.clone();
            let run = run(text.len(), placeholder_color);
            vec![Row::new(shape(text, &[run]), px(0.))]
        } else {
            let shown = &rows[first.min(rows.len())..last.min(rows.len())];
            let line = |row: &Range<usize>| {
                let start = marked.start.clamp(row.start, row.end);
                let end = marked.end.clamp(start, row.end);
                let underline = UnderlineStyle {
                    color: Some(style.color),
                    thickness: px(1.0),
                    wavy: false,
                };
                let runs: Vec<_> = [
                    run(start - row.start, style.color),
                    TextRun {
                        underline: Some(underline),
                        ..run(end - start, style.color)
                    },
                    run(row.end - end, style.color),
                ]
                .into_iter()
                .filter(|run| run.len > 0)
                .collect();
                let line = shape(one_line(&content[row.clone()]).into(), &runs);
                let room = bounds.size.width - line.width() - CURSOR_WIDTH;
                let from_the_right = rows.len() > 1 && reads_from_the_right(&content, row);
                Row::new(line, if from_the_right { room } else { px(0.) })
            };
            shown.iter().map(line).collect()
        };
        let completion = (!content.is_empty() && !input.completion.is_empty() && input.at_end())
            .then(|| {
                let text = SharedString::from(one_line(&input.completion));
                let run = run(text.len(), placeholder_color);
                shape(text, &[run])
            });

        let mut drawn = Drawn {
            text: content,
            bounds,
            scroll: point(px(0.), scroll.y),
            row_height,
            rows,
            first,
            lines,
        };
        if input.most_rows == 1 {
            let at = drawn.place_of(cursor).x;
            if input.follows_cursor {
                scroll.x = scrolled_to(at, at + CURSOR_WIDTH, bounds.size.width, scroll.x);
            }
            let width = drawn.lines.first().map_or(px(0.), |row| row.line.width());
            let hidden = width + CURSOR_WIDTH - bounds.size.width;
            drawn.scroll.x = scroll.x.min(hidden).max(px(0.));
        }
        let completion = completion.zip(drawn.lines.last()).map(|(rest, last)| {
            let row = drawn.rows.len() - 1;
            let after =
                point(last.left + last.line.width(), row_height * row as f32) - drawn.scroll;
            (bounds.origin + after, rest)
        });
        let selection = (first..first + drawn.lines.len())
            .flat_map(|row| {
                let range = drawn.rows.get(row).cloned().unwrap_or_default();
                let start = selected.start.max(range.start) - range.start;
                let end = selected.end.min(range.end).saturating_sub(range.start);
                let spans = drawn.line(row).map(|line| line.spans(start..end));
                let top = bounds.origin + point(px(0.), row_height * row as f32) - drawn.scroll;
                spans.unwrap_or_default().into_iter().map(move |span| {
                    let at = top + point(span.start, px(0.));
                    let size = size(span.end - span.start, row_height);
                    fill(Bounds::new(at, size), selection_color)
                })
            })
            .collect();
        let cursor = selected.is_empty().then(|| {
            let at = bounds.origin + drawn.place_of(cursor);
            fill(
                Bounds::new(at, size(CURSOR_WIDTH, row_height)),
                cursor_color,
            )
        });
        PrepaintState {
            drawn,
            completion,
            cursor,
            selection,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let drawn = &prepaint.drawn;
        let row_height = drawn.row_height;
        let mask = Some(gpui::ContentMask { bounds });
        window.with_content_mask(mask, |window| {
            for selection in prepaint.selection.drain(..) {
                window.paint_quad(selection);
            }
            let lines = drawn.lines.iter().enumerate().map(|(at, row)| {
                let top = row_height * (drawn.first + at) as f32;
                let origin = bounds.origin + point(row.left, top) - drawn.scroll;
                (origin, &row.line)
            });
            let completion = prepaint.completion.iter().map(|(at, rest)| (*at, rest));
            for (at, line) in lines.chain(completion) {
                let align = gpui::TextAlign::Left;
                if let Err(err) = line.paint(at, row_height, align, None, window, cx) {
                    log::error!("painting input text: {err:#}");
                }
            }
            if focus_handle.is_focused(window)
                && let Some(cursor) = prepaint.cursor.take()
            {
                window.paint_quad(cursor);
            }
        });
        self.input.update(cx, |input, _cx| {
            input.scroll = prepaint.drawn.scroll;
            input.drawn = Some(Drawn {
                text: prepaint.drawn.text.clone(),
                rows: prepaint.drawn.rows.clone(),
                lines: std::mem::take(&mut prepaint.drawn.lines),
                ..prepaint.drawn
            });
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .w_full()
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_scroll(cx.listener(Self::on_scroll))
            .child(TextElement { input: cx.entity() })
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub fn word_at(text: &str, at: usize) -> Range<usize> {
    let is_word = |part: &str| part.chars().any(char::is_alphanumeric);
    let mut before = 0..0;
    for (start, part) in text.split_word_bound_indices() {
        let range = start..start + part.len();
        if range.contains(&at) {
            let ends_here = at == start && !is_word(part) && is_word(&text[before.clone()]);
            return if ends_here { before } else { range };
        }
        before = range;
    }
    before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_double_click_takes_the_word() {
        let word = |text: &'static str, at| &text[word_at(text, at)];
        let text = "make it blue, please";
        assert_eq!(word(text, 0), "make");
        assert_eq!(word(text, 9), "blue");
        assert_eq!(word(text, 12), "blue");
        assert_eq!(word(text, 4), "make");
        assert_eq!(word(text, 13), " ");
        assert_eq!(word(text, text.len()), "please");
        assert_eq!(word("don't stop", 4), "don't");
        assert_eq!(word("كلمة طويلة هنا", "كلمة طو".len()), "طويلة");
        assert_eq!(word("", 0), "");
    }

    #[test]
    fn long_text_goes_on_in_the_next_row() {
        let every_four = |line: &str| (4..line.len()).step_by(4).collect();
        assert_eq!(wrap("\n", every_four), [0..0, 1..1]);
        assert_eq!(wrap("abcdef", every_four), [0..4, 4..6]);
        let rows = wrap("abcdef\n\ngh\n", every_four);
        assert_eq!(rows, [0..4, 4..6, 7..7, 8..10, 11..11]);
        let row = |index| row_of(&rows, index);
        assert_eq!([row(0), row(3), row(4), row(6)], [0, 0, 1, 1]);
        assert_eq!([row(7), row(8), row(10), row(11)], [2, 3, 3, 4]);
    }

    #[test]
    fn only_the_changed_lines_are_wrapped_again() {
        let every_four = |line: &str| (4..line.len()).step_by(4).collect::<Vec<_>>();
        let texts = [
            "",
            "abcdef",
            "abcdefgh\n",
            "x\nabcdefgh\n",
            "x\nabcdefgh\n\n",
            "x\nabcd\nefgh\n\n",
            "x\nabcdefghijk\n\n",
            "x\n\n\n",
            "\n\n",
            "\n",
            "one\ntwo words\nthree",
            "one\nthree",
            "three",
            "three\nthree",
            "three\nthree\nthree",
            "three\nthree",
        ];
        for before in texts {
            for after in texts {
                let rows = wrap_again(before, &wrap(before, every_four), after, every_four);
                assert_eq!(rows, wrap(after, every_four), "{before:?} to {after:?}");
            }
        }
        let long = "some words here\n".repeat(1000);
        let rows = wrap(&long, every_four);
        let more = format!("{long}x");
        let mut wrapped = 0;
        wrap_again(&long, &rows, &more, |line| {
            wrapped += 1;
            every_four(line)
        });
        assert_eq!(wrapped, 1);
    }

    #[test]
    fn the_cursor_stays_in_sight() {
        let room = px(100.);
        let to = |start: f32, scroll: f32| scrolled_to(px(start), px(start + 2.), room, px(scroll));
        assert_eq!(to(50., 0.), px(0.));
        assert_eq!(to(300., 0.), px(202.));
        assert_eq!(to(250., 202.), px(202.));
        assert_eq!(to(10., 202.), px(10.));
    }

    #[test]
    fn pasted_lines_are_kept_and_drawn_as_one() {
        let copied = "First line\r\n\r\n  second\nالثالث\r\n";
        let text = pasted(copied, "\n");
        assert_eq!(text, "First line\n\n  second\nالثالث");
        let drawn = one_line(&text);
        assert_eq!(drawn, "First line    second الثالث");
        assert_eq!(drawn.len(), text.len(), "the cursor stays in place");
        assert_eq!(pasted("one\ntwo\n", " "), "one two");
        assert_eq!(pasted("one\ntwo", "\\n"), "one\\ntwo");
    }
}
