//! Turning files into another kind, in the place of the rows: the original on the left, the
//! copy on the right, and what it can become below. The search field takes the kind too.

use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, App, Context, Entity, FontWeight, ObjectFit, PathPromptOptions, SharedString,
    Window, div, img, prelude::*, px, relative, rgb, rgba,
};
use lamhix_core::convert::{self, Kind, Target, Wish, compared, size};
use lamhix_core::{Action, Item};

use super::panel::{ActionPanel, PanelMode};
use super::view::{keycap, mark};
use super::{ChooseFiles, Launcher, PLACEHOLDER};
use crate::convert::{Conversion, Look, Part, State, Step};
use crate::theme;

/// The row that leads back to a conversion under way.
const GO_ON: &str = "convert-on";

#[cfg(target_os = "macos")]
const CHOOSE_KEY: &str = "⌘O";
#[cfg(not(target_os = "macos"))]
const CHOOSE_KEY: &str = "Ctrl O";

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// What the files can become, each the likeliest first.
struct Kinds {
    /// Other kinds of file.
    kinds: Vec<Target>,
    /// What else can be done with them.
    more: Vec<Target>,
    /// Kinds that are seldom wanted: only to be typed.
    rare: Vec<Target>,
}

fn sorted(conversion: &Conversion) -> Kinds {
    let first = conversion.files.first();
    let kind = first.and_then(|file| convert::kind(&file.path));
    let targets = conversion.targets.iter().copied();
    let (kinds, more): (Vec<_>, _) = targets.partition(|target| {
        use Target::*;
        !matches!(target, Smaller | NoDetails | Merged | Pages)
    });
    let is_rare = |target: &Target| target.is_rare(kind) && *target != conversion.wish.target;
    let (rare, kinds) = kinds.into_iter().partition(is_rare);
    Kinds { kinds, more, rare }
}

/// Sizes that are often asked for, for files like these.
fn limits(kind: Option<Kind>, target: Target, largest: u64) -> Vec<u64> {
    let of_kind: &[u64] = match (kind, target) {
        (_, Target::Gif | Target::Wav | Target::Flac | Target::Pdf | Target::Ico) => &[],
        (_, Target::Bmp | Target::Tiff | Target::NoDetails) => &[],
        (_, Target::Mp3 | Target::M4a | Target::Ogg | Target::Opus) => &[5, 10, 25],
        (Some(Kind::Sound), _) => &[5, 10, 25],
        (Some(Kind::Video), _) => &[8, 25, 50, 100],
        (Some(Kind::Picture), _) => {
            let sizes = [200_000, 500_000, 1_000_000, 2_000_000];
            return sizes.into_iter().filter(|size| *size < largest).collect();
        }
        _ => &[],
    };
    let sizes = of_kind.iter().map(|size| size * 1_000_000);
    sizes.filter(|size| *size < largest).collect()
}

impl Launcher {
    /// Open with `files`, or with nothing yet: they are chosen there.
    pub(super) fn show_conversion(mut files: Vec<PathBuf>, wish: Option<Wish>, cx: &mut App) {
        files.retain(|file| file.is_file());
        log::info!("files to convert: {}", files.len());
        let conversion = crate::convert::new(files, wish, cx);
        super::show(std::time::Instant::now(), cx);
        super::with_launcher(cx, move |launcher, window, cx| {
            launcher.uncover_search(window, cx);
            launcher.open_conversion(conversion.clone(), cx);
            // All is said: it only has to be done.
            if wish.is_some() {
                conversion.update(cx, |conversion, cx| conversion.start(false, cx));
            }
        });
    }

    pub(super) fn open_conversion(&mut self, open: Entity<Conversion>, cx: &mut Context<Self>) {
        let watch = cx.observe(&open, |_, _, cx| cx.notify());
        open.update(cx, |conversion, _| conversion.shown = true);
        self.panel = None;
        self.armed = None;
        self.output = None;
        // Nothing behind it answers to a key.
        self.items.clear();
        self.conversion = Some((open, watch));
        self.input.update(cx, |input, cx| {
            input.set_placeholder("Pick a kind, or type it: “mp4 under 25 mb”…");
            input.clear(cx);
        });
        log::info!("conversion opened");
        cx.notify();
    }

    /// Back to the search. What is under way goes on.
    pub(super) fn close_conversion(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((conversion, _)) = self.conversion.take() else {
            return false;
        };
        let pictures = conversion.update(cx, |conversion, _| {
            conversion.shown = false;
            [conversion.before.clone(), conversion.after.clone()]
        });
        if !conversion.read(cx).is_busy() {
            for look in pictures.into_iter().flatten() {
                cx.drop_image(look.image, Some(window));
            }
        }
        self.input.update(cx, |input, cx| {
            input.set_placeholder(PLACEHOLDER);
            input.clear(cx);
        });
        self.refresh(cx);
        true
    }

    /// The way back to one that works while something else was searched.
    pub(super) fn offer_conversion(&mut self, query: &str, cx: &Context<Self>) {
        if !query.is_empty() {
            return;
        }
        let Some(conversion) = crate::convert::working(cx) else {
            return;
        };
        let conversion = conversion.read(cx);
        let title = match &conversion.files[..] {
            [one] => format!("Converting {}", name(&one.path)),
            more => format!("Converting {} files", more.len()),
        };
        let item = Item::new(GO_ON, title, Action::Convert(Vec::new(), None));
        let item = item
            .subtitle("It goes on. Enter shows how far it is")
            .kind("Files")
            .glyph(convert::icon());
        self.items.insert(0, item);
    }

    /// Something was typed: a kind, a size, or both.
    pub(super) fn conversion_typed(&mut self, cx: &mut Context<Self>) {
        let Some((conversion, _)) = &self.conversion else {
            return;
        };
        let text = self.input.read(cx).text().to_owned();
        if let Some(wish) = convert::understood(&text) {
            conversion.update(cx, |conversion, cx| conversion.choose(wish, cx));
        }
        cx.notify();
    }

    /// The arrow keys and Tab: another kind.
    pub(super) fn step_conversion(&mut self, by: isize, cx: &mut Context<Self>) -> bool {
        let Some((conversion, _)) = &self.conversion else {
            return false;
        };
        conversion.update(cx, |conversion, cx| {
            // As they are on the screen.
            let Kinds { kinds, more, .. } = sorted(conversion);
            let all = [kinds, more].concat();
            if all.is_empty() {
                return;
            }
            let at = all.iter().position(|it| *it == conversion.wish.target);
            let next = match at {
                Some(at) => (at as isize + by).rem_euclid(all.len() as isize) as usize,
                None => 0,
            };
            conversion.choose(Wish::new(all[next]), cx);
        });
        true
    }

    /// What Enter does now.
    pub(super) fn conversion_verb(&self, cx: &App) -> Option<&'static str> {
        let conversion = self.conversion.as_ref()?.0.read(cx);
        Some(match &conversion.state {
            _ if conversion.targets.is_empty() => "Choose files",
            State::Choosing => "Convert",
            State::NeedsFfmpeg => "Get it and convert",
            State::Getting(_) | State::Working => "Stop",
            State::Problem(_) => "Try again",
            State::Done => match (conversion.copies().len(), conversion.parts.len()) {
                (0, _) => "Try again",
                (_, 1) => "Open",
                _ => "Show in folder",
            },
        })
    }

    pub(super) fn conversion_label(&self) -> Option<SharedString> {
        self.conversion.as_ref().map(|_| "Convert".into())
    }

    pub(super) fn confirm_conversion(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((conversion, _)) = &self.conversion else {
            return false;
        };
        let conversion = conversion.clone();
        if conversion.read(cx).targets.is_empty() {
            self.pick_files_to_convert(cx);
            return true;
        }
        let copies = conversion.read(cx).copies();
        conversion.update(cx, |conversion, cx| match conversion.state {
            State::Getting(_) | State::Working => conversion.stop(cx),
            State::NeedsFfmpeg | State::Problem(_) => conversion.start(true, cx),
            State::Choosing => conversion.start(false, cx),
            State::Done if copies.is_empty() => conversion.start(false, cx),
            State::Done => {}
        });
        if let Some(first) = copies.first() {
            let alone = conversion.read(cx).parts.len() == 1;
            self.use_copy(first.clone(), alone, window, cx);
        }
        true
    }

    /// Open a copy, or show where it is.
    fn use_copy(&mut self, copy: PathBuf, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        let path = copy.to_string_lossy().into_owned();
        let action = match open {
            true => Action::Open(path),
            false => Action::Reveal(path),
        };
        let item = Item::new("converted", name(&copy), action.clone());
        self.perform(item, action, window, cx);
    }

    /// Whether Ctrl+K / Cmd+K has something to show.
    pub(super) fn has_actions(&self, cx: &App) -> bool {
        let conversion = self.conversion.as_ref();
        conversion.is_none_or(|(conversion, _)| !conversion.read(cx).copies().is_empty())
    }

    /// Ctrl+K / Cmd+K: what can be done with the copy, or the first of them.
    pub(super) fn open_conversion_panel(&mut self, cx: &mut Context<Self>) {
        let Some((conversion, _)) = &self.conversion else {
            return;
        };
        let Some(first) = conversion.read(cx).copies().into_iter().next() else {
            return;
        };
        let path = first.to_string_lossy().into_owned();
        let actions = vec![
            ("Open".into(), Action::Open(path.clone())),
            ("Show in folder".into(), Action::Reveal(path.clone())),
            ("Copy path".into(), Action::Copy(path)),
        ];
        let item = Item::new("converted", name(&first), actions[0].1.clone());
        self.panel = Some(ActionPanel::new(item, actions, PanelMode::Actions));
        cx.notify();
    }

    /// Ctrl+O / Cmd+O: other files, unless these are being converted.
    pub(super) fn choose_files(&mut self, _: &ChooseFiles, _: &mut Window, cx: &mut Context<Self>) {
        let open = self.conversion.as_ref();
        if open.is_some_and(|(conversion, _)| !conversion.read(cx).is_busy()) {
            self.pick_files_to_convert(cx);
        }
    }

    fn pick_files_to_convert(&mut self, cx: &mut Context<Self>) {
        let before = self.conversion.as_ref().map(|(it, _)| it.clone());
        let wish = before.as_ref().map(|it| it.read(cx).wish);
        // Something was typed before the files were there.
        let wish = wish.filter(|_| convert::understood(self.input.read(cx).text()).is_some());
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Convert".into()),
        };
        let picked = crate::dialog::open_files(options, cx);
        // Not a task of the window: on Linux that is gone while it is hidden.
        let app: &mut App = cx;
        app.spawn(async move |cx| {
            let picked = picked.await;
            cx.update(|cx| {
                if let Some(files) = picked {
                    return Self::show_conversion(files, wish, cx);
                }
                // As it was, with the files from before.
                super::show(std::time::Instant::now(), cx);
                if let Some(before) = before {
                    super::with_launcher(cx, |launcher, window, cx| {
                        launcher.uncover_search(window, cx);
                        launcher.open_conversion(before, cx);
                    });
                }
            });
        })
        .detach();
    }

    pub(super) fn render_conversion(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let conversion = self.conversion.as_ref()?.0.read(cx);
        let t = theme::get();
        if conversion.targets.is_empty() {
            let text = match conversion.files.is_empty() {
                true => "Select files in your file manager first, or choose them here",
                false => "These can't be turned into another kind together",
            };
            return Some(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_4()
                    .child(div().opacity(0.5).child(mark(48.)))
                    .child(div().text_color(rgb(t.muted)).child(text))
                    .child(
                        button("choose-files", true)
                            .child("Choose files…")
                            .child(keycap("enter"))
                            .on_click(cx.listener(|this, _, _, cx| this.pick_files_to_convert(cx))),
                    )
                    .into_any_element(),
            );
        }
        // Several that become one are one thing to look at, and so is one alone.
        let alone = conversion.files.len() == 1;
        let change = (!conversion.is_busy()).then(|| {
            button("change-files", false)
                .bg(rgb(theme::get().tile))
                .child("Choose files…")
                .child(keycap(CHOOSE_KEY))
                .on_click(cx.listener(|this, _, _, cx| this.pick_files_to_convert(cx)))
        });
        let main = match alone {
            true => render_cards(conversion, change).into_any_element(),
            false => render_list(conversion, change).into_any_element(),
        };
        Some(
            div()
                .flex_1()
                .min_h_0()
                .px_5()
                .py_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(main)
                .child(self.render_news(conversion, cx))
                .child(self.render_kinds(conversion, cx))
                .into_any_element(),
        )
    }

    /// Between the files and the kinds: what can be done now, or what is wrong.
    fn render_news(&self, conversion: &Conversion, cx: &Context<Self>) -> AnyElement {
        let t = theme::get();
        let row = div().flex_none().h(px(30.)).flex().items_center().gap_2();
        let text = |text: String| {
            div()
                .min_w_0()
                .truncate()
                .text_color(rgb(t.muted))
                .child(text)
        };
        let warn = |text: String| {
            div()
                .min_w_0()
                .truncate()
                .text_color(rgb(t.warn))
                .child(text)
        };
        let does = |id: &'static str, label: &'static str, main: bool| {
            button(id, main)
                .child(label)
                .when(main, |button| button.child(keycap("enter")))
        };
        let enter = cx.listener(|this, _: &gpui::ClickEvent, window, cx| {
            this.confirm_conversion(window, cx);
        });
        match &conversion.state {
            _ if !conversion.is_possible() => {
                let already = conversion.wish.is_already(&conversion.paths());
                let text = match (conversion.files.len(), already) {
                    (1, true) => "This file is that already",
                    (1, false) => "This file can't become that",
                    (_, true) => "These files are that already",
                    (_, false) => "These files can't become that",
                };
                row.child(warn(text.into()))
            }
            State::Choosing => row
                .child(does("convert", "Convert", true).on_click(enter))
                .child(text("The original stays as it is".into())),
            State::NeedsFfmpeg => row
                .child(does("get-ffmpeg", "Get it and convert", true).on_click(enter))
                .child(text(
                    "This takes FFmpeg, a free program. Lamhix gets it, once.".into(),
                )),
            State::Getting(far) => row
                .child(does("stop", "Stop", true).on_click(enter))
                .child(text(format!("Getting FFmpeg… {:.0}%", far * 100.))),
            State::Working => row
                .child(does("stop", "Stop", true).on_click(enter))
                .child(text(match conversion.parts.len() {
                    0 | 1 => "It goes on when you close this".into(),
                    all => {
                        let over =
                            |part: &&Part| matches!(part.step, Step::Done(_) | Step::Failed(_));
                        let over = conversion.parts.iter().filter(over).count();
                        format!("{over} of {all} are done")
                    }
                })),
            State::Problem(problem) => row
                .child(does("again", "Try again", true).on_click(enter))
                .child(warn(problem.clone())),
            State::Done => {
                let copies = conversion.copies();
                let Some(first) = copies.first().cloned() else {
                    let problem = conversion.parts.iter().find_map(|part| match &part.step {
                        Step::Failed(problem) => Some(problem.clone()),
                        _ => None,
                    });
                    return row
                        .child(warn(problem.unwrap_or_default()))
                        .into_any_element();
                };
                let one = conversion.parts.len() == 1;
                let (open, show) = (first.clone(), first);
                row.when(one, |row| {
                    row.child(does("open-copy", "Open", true).on_click(cx.listener(
                        move |this, _, window, cx| this.use_copy(open.clone(), true, window, cx),
                    )))
                })
                .child(
                    does("show-copy", "Show in folder", !one).on_click(cx.listener(
                        move |this, _, window, cx| this.use_copy(show.clone(), false, window, cx),
                    )),
                )
                .child(
                    does(
                        "copy-copy",
                        if self.copied_files {
                            "Copied ✓"
                        } else {
                            "Copy"
                        },
                        false,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        copy_files(&copies, cx);
                        this.copied_files = true;
                        cx.notify();
                    })),
                )
                .children((conversion.parts.len() > 1).then(|| text(summary(conversion))))
            }
        }
        .into_any_element()
    }

    fn render_kinds(
        &self,
        conversion: &Conversion,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = theme::get();
        let busy = conversion.is_busy();
        let wish = conversion.wish;
        let choose = |wish: Wish| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
                this.copied_files = false;
                if let Some((conversion, _)) = &this.conversion {
                    conversion.update(cx, |conversion, cx| conversion.choose(wish, cx));
                }
            })
        };
        let chip = move |id: (&'static str, usize), on: bool| {
            div()
                .id(id)
                .px_2p5()
                .py_1()
                .rounded(px(8.))
                .border_1()
                .text_size(px(12.5))
                .map(|chip| match on {
                    true => chip
                        .bg(rgba(t.selected))
                        .border_color(rgba(t.selected_border))
                        .text_color(rgb(t.accent)),
                    false => chip
                        .border_color(rgba(t.border))
                        .text_color(rgb(t.text))
                        .hover(|chip| chip.bg(rgba(theme::get().hover))),
                })
                .map(|chip| match busy {
                    true => chip.opacity(0.5),
                    false => chip.cursor_pointer(),
                })
        };
        // What the chips after it are.
        let row = |label: &'static str, chips: Vec<gpui::Stateful<gpui::Div>>, typed: Vec<&str>| {
            (!chips.is_empty()).then(|| {
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_none()
                            .w(px(76.))
                            .pt(px(5.))
                            .text_size(px(12.5))
                            .text_color(rgb(t.muted))
                            .child(label),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_wrap()
                            .gap_1p5()
                            .children(chips)
                            .when(!typed.is_empty(), |row| {
                                row.child(
                                    div()
                                        .pt(px(5.))
                                        .pl_1()
                                        .text_size(px(12.5))
                                        .text_color(rgb(t.faint))
                                        .child(format!("or type {}", typed.join(", "))),
                                )
                            }),
                    )
            })
        };
        let Kinds { kinds, more, rare } = sorted(conversion);
        let kinds = kinds.into_iter().enumerate().map(|(ix, target)| {
            chip(("kind", ix), target == wish.target)
                .child(target.title())
                .on_click(choose(Wish::new(target)))
        });
        let rare = rare.into_iter().map(Target::title).collect();
        let more = more.into_iter().enumerate().map(|(ix, target)| {
            chip(("more", ix), target == wish.target)
                .child(Wish::new(target).title())
                .on_click(choose(Wish::new(target)))
        });
        let largest = conversion.files.iter().map(|file| file.size).max();
        let kind = conversion
            .files
            .first()
            .and_then(|file| convert::kind(&file.path));
        let mut sizes = limits(kind, wish.target, largest.unwrap_or(0));
        // The one that was typed.
        let typed = wish.limit.filter(|limit| !sizes.contains(limit));
        sizes.extend(typed);
        let limited = sizes.iter().enumerate().map(|(ix, limit)| {
            let on = wish.limit == Some(*limit);
            let title = format!("Under {}", size(*limit));
            // Once more takes it back.
            let limit = (!on).then_some(*limit);
            chip(("limit", ix), on).child(title).on_click(choose(Wish {
                target: wish.target,
                limit,
            }))
        });
        let mut limited: Vec<_> = limited.collect();
        if !limited.is_empty() {
            let any = chip(("any-size", 0), wish.limit.is_none());
            let any = any.child("Any").on_click(choose(Wish::new(wish.target)));
            limited.insert(0, any);
        }
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .children(row("Convert to", kinds.collect(), rare))
            .children(row("Or", more.collect(), Vec::new()))
            .children(row("Size", limited, Vec::new()))
    }
}

/// How much was saved, of all together.
fn summary(conversion: &Conversion) -> String {
    let (mut before, mut after, mut failed) = (0, 0, 0);
    for part in &conversion.parts {
        match part.step {
            Step::Done(size) => {
                before += part.before;
                after += size;
            }
            _ => failed += 1,
        }
    }
    let mut text = compared(before, after).unwrap_or_default();
    let sizes = format!("{} → {}", size(before), size(after));
    text = [sizes, text].join("  ");
    if failed > 0 {
        text += &format!("  {failed} failed");
    }
    text
}

fn button(id: &'static str, main: bool) -> gpui::Stateful<gpui::Div> {
    let t = theme::get();
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .gap_1p5()
        .px_2p5()
        .py_1()
        .rounded(px(8.))
        .border_1()
        .text_size(px(12.5))
        .cursor_pointer()
        .map(|button| match main {
            true => button
                .bg(rgba(t.selected))
                .border_color(rgba(t.selected_border))
                .text_color(rgb(t.accent)),
            false => button
                .border_color(rgba(t.border))
                .text_color(rgb(t.muted))
                .hover(|button| button.bg(rgba(theme::get().hover))),
        })
}

/// A sheet with the ending on it, for what has no picture.
fn sheet(ending: &str, faint: bool) -> impl IntoElement + use<> {
    let t = theme::get();
    div()
        .w(px(74.))
        .h(px(92.))
        .rounded(px(10.))
        .border_1()
        .border_color(rgba(t.border))
        .when(faint, |sheet| sheet.border_dashed())
        .when(!faint, |sheet| sheet.bg(rgb(t.tile)))
        .flex()
        .items_center()
        .justify_center()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(if faint { t.faint } else { t.accent }))
        .child(ending.to_uppercase())
}

/// One file as a card: how it looks, its name and size, and a line as long as it is large.
fn card(
    look: Option<&Look>,
    ending: &str,
    title: String,
    (about, less): (String, Option<String>),
    line: f32,
    faint: bool,
    change: Option<gpui::Stateful<gpui::Div>>,
) -> impl IntoElement + use<> {
    let t = theme::get();
    let picture = match look {
        Some(look) => img(look.image.clone())
            .max_w_full()
            .max_h_full()
            .object_fit(ObjectFit::Contain)
            .rounded(px(6.))
            .into_any_element(),
        None => sheet(ending, faint).into_any_element(),
    };
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded(px(12.))
        .border_1()
        .border_color(rgba(t.border))
        .bg(rgba(t.footer))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .child(picture),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().child(title))
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .text_xs()
                                .text_color(rgb(t.muted))
                                .child(div().truncate().child(about))
                                .children(less.map(|less| {
                                    // Larger is nothing to be glad about.
                                    let good = less.ends_with("smaller");
                                    div()
                                        .flex_none()
                                        .when(good, |less| {
                                            less.font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(t.accent))
                                        })
                                        .child(less)
                                })),
                        ),
                )
                .children(change),
        )
        .child(
            div()
                .flex_none()
                .h(px(4.))
                .w_full()
                .rounded_full()
                .bg(rgba(t.border))
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .w(relative(line.clamp(0., 1.)))
                        .bg(rgb(t.accent)),
                ),
        )
}

/// One file and its copy.
fn render_cards(
    conversion: &Conversion,
    change: Option<gpui::Stateful<gpui::Div>>,
) -> impl IntoElement + use<> {
    let t = theme::get();
    let original = &conversion.files[0];
    let points = |look: Option<&Look>| match look {
        Some(look) if look.size.0 > 0 => format!(" · {} × {}", look.size.0, look.size.1),
        _ => String::new(),
    };
    let before = conversion.before.as_ref();
    let left = card(
        before,
        &convert::ending(&original.path),
        name(&original.path),
        (size(original.size) + &points(before), None),
        1.,
        false,
        change,
    );
    let ending = conversion.wish.target.ending(&original.path);
    let part = conversion.parts.first();
    let far = conversion.progress();
    let after = conversion.after.as_ref();
    let right = match part.map(|part| (&part.step, part)) {
        Some((Step::Done(made), part)) => card(
            after,
            match ending.as_str() {
                _ if part.job.copy.is_dir() => "folder",
                ending => ending,
            },
            name(&part.job.copy),
            (size(*made) + &points(after), compared(part.before, *made)),
            *made as f32 / part.before.max(1) as f32,
            false,
            None,
        ),
        Some((Step::Failed(_), _)) => card(
            None,
            &ending,
            "Not converted".into(),
            (" ".into(), None),
            0.,
            true,
            None,
        ),
        Some((Step::Working(_), _)) => {
            let about = match far > 0. {
                true => format!("{:.0}%", far * 100.),
                false => "A moment…".into(),
            };
            card(
                None,
                &ending,
                "Converting…".into(),
                (about, None),
                far,
                true,
                None,
            )
        }
        _ => {
            let title = conversion.wish.title();
            let about = match &conversion.state {
                State::Getting(far) => getting(*far),
                _ => " ".into(),
            };
            card(None, &ending, title, (about, None), 0., true, None)
        }
    };
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .items_center()
        .gap_3()
        .child(left)
        .child(
            div()
                .flex_none()
                .text_size(px(20.))
                .text_color(rgb(t.accent))
                .child("→"),
        )
        .child(right)
}

fn getting(far: f32) -> String {
    format!("Getting ready… {:.0}%", far * 100.)
}

/// Several files, a row for each.
fn render_list(
    conversion: &Conversion,
    change: Option<gpui::Stateful<gpui::Div>>,
) -> impl IntoElement + use<> {
    let t = theme::get();
    let joins = conversion.wish.target.joins(&conversion.files[0].path);
    let rows = conversion.files.iter().enumerate().map(|(ix, file)| {
        let part = match joins {
            true => None,
            false => conversion.parts.get(ix),
        };
        let (right, colour, line) = match part.map(|part| (&part.step, part)) {
            Some((Step::Done(made), part)) => {
                let less = compared(part.before, *made).map(|less| format!(" · {less}"));
                let text = format!(
                    "{} · {}{}",
                    name(&part.job.copy),
                    size(*made),
                    less.unwrap_or_default()
                );
                (text, t.text, 1.)
            }
            Some((Step::Failed(problem), _)) => (problem.clone(), t.warn, 0.),
            Some((Step::Working(far), _)) => {
                let far = far.unwrap_or(0.);
                ("Converting…".to_string(), t.muted, far)
            }
            Some((Step::Waiting, _)) => ("Waiting".to_string(), t.faint, 0.),
            None => (String::new(), t.faint, 0.),
        };
        div()
            .relative()
            .flex()
            .items_center()
            .gap_3()
            .h(px(32.))
            .px_3()
            .when(ix > 0, |row| row.border_t_1().border_color(rgba(t.divider)))
            .child(
                div()
                    .w(relative(0.42))
                    .min_w_0()
                    .truncate()
                    .child(name(&file.path)),
            )
            .child(
                div()
                    .w(px(64.))
                    .flex_none()
                    .text_right()
                    .text_xs()
                    .text_color(rgb(t.muted))
                    .child(size(file.size)),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(if line >= 1. { t.accent } else { t.faint }))
                    .child("→"),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(colour))
                    .child(right),
            )
            .when(line > 0. && line < 1., |row| {
                row.child(
                    div()
                        .absolute()
                        .left_0()
                        .bottom_0()
                        .h(px(2.))
                        .w(relative(line))
                        .bg(rgb(t.accent)),
                )
            })
    });
    let rows: Vec<_> = rows.collect();
    // All of them become one.
    let joined = joins.then(|| {
        let part = conversion.parts.first();
        let text = match part.map(|part| (&part.step, part)) {
            Some((Step::Done(made), part)) => format!("{} · {}", name(&part.job.copy), size(*made)),
            Some((Step::Working(_) | Step::Waiting, _)) => "Converting…".into(),
            Some((Step::Failed(problem), _)) => problem.clone(),
            None => conversion.wish.title(),
        };
        div()
            .flex_none()
            .px_3()
            .py_2()
            .border_t_1()
            .border_color(rgba(t.divider))
            .text_color(rgb(t.accent))
            .truncate()
            .child(format!("→  {text}"))
    });
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .rounded(px(12.))
        .border_1()
        .border_color(rgba(t.border))
        .bg(rgba(t.footer))
        .overflow_hidden()
        .child(
            div()
                .flex_none()
                .h(px(40.))
                .pl_3()
                .pr_2()
                .flex()
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(rgba(t.divider))
                .text_color(rgb(t.muted))
                .child(format!("{} files", conversion.files.len()))
                .children(change),
        )
        .child(
            div()
                .id("files-to-convert")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(rows),
        )
        .children(joined)
}

fn copy_files(files: &[PathBuf], cx: &mut App) {
    let files: Vec<String> = files
        .iter()
        .map(|file| file.display().to_string())
        .collect();
    #[cfg(all(unix, not(target_os = "macos")))]
    if crate::native::copy_as_files(&files) {
        return;
    }
    crate::native::write_files(&files, cx);
}
