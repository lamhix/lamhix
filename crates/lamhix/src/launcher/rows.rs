//! One row of the results, with its icon and the letters that matched.

use std::ops::Range;

use gpui::{
    AnyElement, App, Context, FontWeight, HighlightStyle, ImageSource, MouseButton, MouseDownEvent,
    SharedString, StyledText, div, img, prelude::*, px, rgb, rgba, size, transparent_black,
};
use lamhix_core::{Glyph, results};

use super::view::keycap;
use super::{CLIP_ID, ICON_SIZE, Launcher, QUICK_PREFIX, ROW_HEIGHT};
use crate::settings_view::hotkey_caps;
use crate::theme;

impl Launcher {
    /// An SVG icon with as many pixels as it takes on this screen, so that it is sharp.
    fn draw_icon(
        &mut self,
        svg: &std::sync::Arc<str>,
        scale: f32,
        cx: &App,
    ) -> Option<ImageSource> {
        let width = (ICON_SIZE * scale).round() as i32;
        self.drawn
            .entry((svg.clone(), width))
            .or_insert_with(|| {
                let renderer = cx.svg_renderer();
                let pixels = size(gpui::DevicePixels(width), gpui::DevicePixels(width));
                renderer
                    .parse_svg(svg.as_bytes())
                    .and_then(|svg| renderer.render_parsed(&svg, gpui::SvgSize::Size(pixels)))
                    .inspect_err(|err| log::warn!("the icon of an extension: {err}"))
                    .ok()
                    .map(ImageSource::Render)
            })
            .clone()
    }

    pub(super) fn render_row(
        &mut self,
        ix: usize,
        query: &str,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let drawn = match self.items.get(ix).map(|item| &item.glyph) {
            Some(Glyph::Svg(svg)) => self.draw_icon(&svg.clone(), scale, cx),
            _ => None,
        };
        let Some(item) = self.items.get(ix) else {
            return div().into_any_element();
        };
        let selected = ix == self.selected;
        let armed = self.armed == Some(ix);
        let title: SharedString = item.title.clone().into();
        let highlight = HighlightStyle {
            color: Some(rgb(theme::get().accent).into()),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        let matched = if item.highlight {
            self.searcher
                .match_indices(results::highlight_query(query), &item.title)
        } else {
            Vec::new()
        };
        // Beside the preview there is room for the title and little more.
        let narrow = item.id.starts_with(CLIP_ID);
        let label = StyledText::new(title.clone()).with_highlights(
            char_ranges_to_byte_ranges(&item.title, &matched)
                .into_iter()
                .map(|range| (range, highlight)),
        );
        let icon = match &item.glyph {
            Glyph::App(id) => match self.icons.get(id) {
                Some(source) => img(source.clone())
                    .size(px(ICON_SIZE))
                    .flex_none()
                    .into_any_element(),
                None => letter_tile(&title).into_any_element(),
            },
            Glyph::Text(text) => glyph_tile(text.clone()).into_any_element(),
            Glyph::Svg(_) => match drawn {
                Some(source) => img(source)
                    .size(px(ICON_SIZE))
                    .flex_none()
                    .into_any_element(),
                None => glyph_tile("◆".into()).into_any_element(),
            },
            Glyph::Image(path) => img(path.clone())
                .size(px(ICON_SIZE))
                .flex_none()
                .rounded_md()
                .object_fit(gpui::ObjectFit::Cover)
                .image_cache(&self.pictures)
                .into_any_element(),
            Glyph::Color(color) => div()
                .size(px(ICON_SIZE))
                .flex_none()
                .rounded_md()
                .border_1()
                .border_color(rgba(theme::get().border))
                .bg(rgb(*color))
                .into_any_element(),
        };
        let accessory: Option<AnyElement> = if armed {
            Some(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(rgb(theme::get().warn))
                    .child("Press Enter again")
                    .into_any_element(),
            )
        } else if selected {
            Some(keycap("enter").into_any_element())
        } else if ix < 9 {
            Some(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(rgb(theme::get().faint))
                    .child(format!("{QUICK_PREFIX}{}", ix + 1))
                    .into_any_element(),
            )
        } else {
            None
        };
        let text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_0p5()
            .child(
                div()
                    .truncate()
                    .when(item.large, |title| {
                        title.text_size(px(18.)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(label),
            )
            .children(item.subtitle.clone().map(|subtitle| {
                div()
                    .truncate()
                    .text_xs()
                    .text_color(rgb(theme::get().muted))
                    .child(subtitle)
            }));
        let kind = match (item.pinned, narrow) {
            (true, true) => "★".to_string(),
            (true, false) => format!("★ {}", item.kind),
            (false, true) => String::new(),
            (false, false) => item.kind.to_string(),
        };

        div()
            .id(ix)
            .h(px(ROW_HEIGHT))
            .w_full()
            .px_2p5()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(10.))
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .hover(|row| row.bg(rgba(theme::get().hover)))
            .when(selected, |row| {
                row.bg(rgba(theme::get().selected))
                    .border_color(rgba(theme::get().selected_border))
            })
            .when(armed, |row| {
                row.bg(rgba(theme::get().warn_soft))
                    .border_color(rgba(theme::get().warn_border))
            })
            .on_click(cx.listener(move |this, _, window, cx| this.launch(ix, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.open_panel(ix, Some(event.position), cx)
                }),
            )
            .child(icon)
            .child(text)
            .children(
                item.hotkey
                    .as_deref()
                    .map(|keys| div().flex_none().child(hotkey_caps(keys))),
            )
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(rgb(theme::get().muted))
                    .child(kind),
            )
            .children(accessory)
            .into_any_element()
    }
}

/// Turn sorted char positions into merged byte ranges of `text`.
fn char_ranges_to_byte_ranges(text: &str, chars: &[u32]) -> Vec<Range<usize>> {
    let mut wanted = chars.iter().peekable();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for (char_ix, (byte_ix, ch)) in text.char_indices().enumerate() {
        if wanted.peek() != Some(&&(char_ix as u32)) {
            continue;
        }
        wanted.next();
        let end = byte_ix + ch.len_utf8();
        match ranges.last_mut() {
            Some(last) if last.end == byte_ix => last.end = end,
            _ => ranges.push(byte_ix..end),
        }
    }
    ranges
}

fn letter_tile(name: &str) -> impl IntoElement + use<> {
    let initial: SharedString = name
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default()
        .into();
    div()
        .size(px(ICON_SIZE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .bg(rgb(theme::get().tile))
        .text_color(rgb(theme::get().accent))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(initial)
}

fn glyph_tile(text: String) -> impl IntoElement {
    div()
        .size(px(ICON_SIZE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .bg(rgb(theme::get().tile))
        .text_color(rgb(theme::get().accent))
        .text_size(px(17.))
        .child(text)
}

#[cfg(test)]
mod tests {
    use super::char_ranges_to_byte_ranges;

    #[test]
    fn merges_adjacent_matches_into_byte_ranges() {
        assert_eq!(
            char_ranges_to_byte_ranges("Visual Studio Code", &[0, 1, 7, 14]),
            vec![0..2, 7..8, 14..15]
        );
        // Multi-byte characters: "é" is two bytes.
        assert_eq!(char_ranges_to_byte_ranges("Café", &[3]), vec![3..5]);
        assert!(char_ranges_to_byte_ranges("abc", &[]).is_empty());
    }
}
