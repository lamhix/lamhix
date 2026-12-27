//! The clipboard history: whose copies it lists, and the preview beside them.

use gpui::{AnyElement, App, Context, SharedString, Window, div, img, prelude::*, px, rgb, rgba};
use lamhix_core::clipboard::{self, ClipImage};
use lamhix_core::now_secs;

use super::view::keycap;
use super::{Launcher, NextList, PrevList, SelectNext, SelectPrev};
use crate::theme;

/// The list's width beside the preview.
pub(super) const CLIP_LIST_WIDTH: f32 = 300.;
const MAX_PREVIEWS: usize = 8;
const MAX_PREVIEW_CHARS: usize = 6000;
/// Under the names of files copied on another computer.
const STILL_THERE: &str = "Still on the other computer: fetched when you paste.";
const MAX_PREVIEW_FILES: usize = 8;

impl Launcher {
    /// The lists of the clipboard history, while more than one can be shown.
    fn clip_lists(&self, cx: &App) -> Vec<crate::devices::Paired> {
        if self.output.is_none() && clipboard::is_mode(self.input.read(cx).text()) {
            crate::devices::paired(cx)
        } else {
            Vec::new()
        }
    }

    fn show_list(&mut self, device: Option<String>, cx: &mut Context<Self>) {
        self.device = device;
        self.refresh(cx);
    }

    /// Tab: the rest of the name that is offered, the clipboard history's next list, or the
    /// next row where there is neither.
    pub(super) fn next_list(&mut self, _: &NextList, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(rest) = self.completion(cx) {
            self.input.update(cx, |input, cx| {
                input.set_text(&format!("{}{rest}", input.text()), cx)
            });
        } else if !self.step_chat(1, cx) && !self.step_list(1, cx) {
            self.select_next(&SelectNext, window, cx);
        }
    }

    pub(super) fn prev_list(&mut self, _: &PrevList, window: &mut Window, cx: &mut Context<Self>) {
        if !self.step_chat(-1, cx) && !self.step_list(-1, cx) {
            self.select_prev(&SelectPrev, window, cx);
        }
    }

    fn step_list(&mut self, by: isize, cx: &mut Context<Self>) -> bool {
        let devices = self.clip_lists(cx);
        if devices.is_empty() || self.panel.is_some() || self.chat.is_some() {
            return false;
        }
        let lists: Vec<Option<String>> = std::iter::once(None)
            .chain(devices.into_iter().map(|device| Some(device.id)))
            .collect();
        let now = lists.iter().position(|list| *list == self.device);
        let next = (now.unwrap_or(0) as isize + by).rem_euclid(lists.len() as isize);
        self.show_list(lists[next as usize].clone(), cx);
        true
    }

    /// Above the clipboard history: this computer, and each paired one.
    pub(super) fn render_lists(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let devices = self.clip_lists(cx);
        if devices.is_empty() || self.chat.is_some() {
            return None;
        }
        let t = theme::get();
        let tab = |ix: usize, name: String, connected: bool, id: Option<String>, here: bool| {
            div()
                .id(("clip-list", ix))
                .h(px(26.))
                .max_w(px(220.))
                .px_2p5()
                .flex()
                .items_center()
                .gap_1p5()
                .rounded(px(7.))
                .cursor_pointer()
                .text_color(rgb(if here { t.text } else { t.muted }))
                .when(here, |tab| tab.bg(rgba(t.selected)))
                .when(!here, |tab| tab.hover(|tab| tab.bg(rgba(t.hover))))
                .on_click(cx.listener(move |this, _, _, cx| this.show_list(id.clone(), cx)))
                .when(ix > 0, |tab| {
                    // Lit while it is connected.
                    let colour = if connected { t.fast } else { t.faint };
                    tab.child(
                        div()
                            .flex_none()
                            .size(px(6.))
                            .rounded_full()
                            .bg(rgb(colour)),
                    )
                })
                .child(div().truncate().child(name))
        };
        let mut tabs = vec![tab(
            0,
            "This computer".into(),
            true,
            None,
            self.device.is_none(),
        )];
        for (ix, device) in devices.into_iter().enumerate() {
            let here = self.device.as_ref() == Some(&device.id);
            tabs.push(tab(
                ix + 1,
                device.name,
                device.connected,
                Some(device.id),
                here,
            ));
        }
        Some(
            div()
                .h(px(38.))
                .flex_none()
                .px_3()
                .flex()
                .items_center()
                .gap_1()
                .border_b_1()
                .border_color(rgba(t.divider))
                .text_xs()
                .children(tabs)
                .child(div().flex_1())
                .child(keycap("Tab"))
                .into_any_element(),
        )
    }

    /// The selected copy in full, beside the clipboard history's list.
    pub(super) fn render_preview(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.chat.is_some() {
            return None;
        }
        let id = self.items.get(self.selected)?.id.clone();
        let clip = crate::clipboard_watch::clips(cx)
            .iter()
            .find(|clip| clip.id() == id)
            .or_else(|| crate::devices::clip(&id, cx))?
            .clone();
        let t = theme::get();
        let body: AnyElement = if let Some(path) = clip.image.as_ref().and_then(ClipImage::preview)
        {
            if !self.previews.contains(&path) {
                self.previews.push_back(path.clone());
                if self.previews.len() > MAX_PREVIEWS
                    && let Some(old) = self.previews.pop_front()
                {
                    let old = gpui::Resource::Path(old.into());
                    self.pictures
                        .update(cx, |pictures, cx| pictures.remove(&old, window, cx));
                }
            }
            div()
                .size_full()
                .p_3()
                .child(
                    img(path)
                        .size_full()
                        .object_fit(gpui::ObjectFit::ScaleDown)
                        .image_cache(&self.pictures),
                )
                .into_any_element()
        } else if !clip.files.is_empty() {
            let count = clip.remote.as_ref().map_or(clip.files.len(), |r| r.count);
            let more = count.saturating_sub(clip.files.len().min(MAX_PREVIEW_FILES));
            div()
                .p_4()
                .flex()
                .flex_col()
                .gap_2()
                .children(clip.files.iter().take(MAX_PREVIEW_FILES).map(|file| {
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .child(clipboard::file_name(file).to_string()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(rgb(t.muted))
                                .child(clipboard::folder(file).to_string()),
                        )
                }))
                .when(more > 0, |list| {
                    list.child(
                        div()
                            .text_xs()
                            .text_color(rgb(t.muted))
                            .child(format!("and {more} more")),
                    )
                })
                .when(clip.remote.is_some(), |list| {
                    list.child(
                        div()
                            .pt_2()
                            .text_xs()
                            .text_color(rgb(t.muted))
                            .child(STILL_THERE),
                    )
                })
                .into_any_element()
        } else {
            let mut text: String = clip.text.chars().take(MAX_PREVIEW_CHARS).collect();
            if text.len() < clip.text.len() {
                text.push('…');
            }
            div().p_4().child(text).into_any_element()
        };
        let pinned = if clip.pinned { " · pinned" } else { "" };
        Some(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .border_l_1()
                .border_color(rgba(t.divider))
                .child(
                    div()
                        // Its own per clip, so each starts from the top.
                        .id(SharedString::from(id))
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(body),
                )
                .child(
                    div()
                        .px_4()
                        .py_2()
                        .border_t_1()
                        .border_color(rgba(t.divider))
                        .text_xs()
                        .text_color(rgb(t.muted))
                        .child(format!(
                            "{} · {}{pinned}",
                            clip.size(),
                            clip.copied(now_secs())
                        )),
                )
                .into_any_element(),
        )
    }
}
