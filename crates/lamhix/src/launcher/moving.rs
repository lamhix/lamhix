//! Settings to and from a file.

use std::time::Instant;

use gpui::{App, Context, PathPromptOptions, Window};
use lamhix_core::commands::Command;
use lamhix_core::transfer::{self, Bundle, Computer};
use lamhix_core::{Action, Item};

use super::Launcher;
use crate::catalog::Catalog;
use crate::dialog;

impl Launcher {
    /// Show rows under `title` once a file dialog is done. It took the focus, which hid the
    /// launcher; showing it clears the search, and that edit refreshes the rows, so these
    /// come after it.
    fn show_after_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        show: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        if !self.visible {
            self.show(Instant::now(), window, cx);
        }
        cx.defer_in(window, move |this, _, cx| show(this, cx));
    }

    /// Ask where to save everything the user set up, for another computer.
    pub(super) fn export_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = dirs::desktop_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let picked = dialog::save_file(&folder, transfer::FILE_NAME, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = picked.await else {
                this.update(cx, |_, cx| dialog::leave(cx)).ok();
                return;
            };
            this.update_in(cx, |this, window, cx| {
                let packed = this.with_computer(cx, |computer, catalog| {
                    let bundle = transfer::pack(computer, catalog.frecency.pinned())?;
                    bundle.save(&path)?;
                    Ok(bundle)
                });
                match &packed {
                    Ok(_) => log::info!("settings exported to {}", path.display()),
                    Err(err) => log::error!("could not export the settings: {err:#}"),
                }
                this.show_after_dialog(window, cx, move |this, cx| match packed {
                    Ok(bundle) => {
                        let mut lines = bundle.contents();
                        lines.push(
                            "Not your clipboard history. Snippets are plain text in the file: \
                             mind who you send it to"
                                .into(),
                        );
                        this.show_lines("Export Settings", lines, cx);
                        for item in &mut this.items {
                            item.kind = "In the file";
                        }
                        let path = path.to_string_lossy().into_owned();
                        let saved = Item::new(
                            "output:saved",
                            format!("Saved {}", lamhix_core::clipboard::file_name(&path)),
                            Action::Reveal(path),
                        )
                        .subtitle("Enter shows it. On the other computer, type import settings")
                        .kind("Export");
                        this.items.insert(0, saved);
                    }
                    Err(err) => this.show_lines(
                        "Export Settings",
                        vec![format!("Could not export: {err:#}")],
                        cx,
                    ),
                });
            })
            .ok();
        })
        .detach();
    }

    /// Pick a file of settings and show what is in it; Enter then brings it in.
    pub(super) fn import_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        };
        let picked = dialog::open_files(options, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(paths) = picked.await else {
                this.update(cx, |_, cx| dialog::leave(cx)).ok();
                return;
            };
            let Some(path) = paths.first() else { return };
            let read = Bundle::read(path);
            this.update_in(cx, |this, window, cx| {
                this.show_after_dialog(window, cx, move |this, cx| match read {
                    Ok(bundle) => {
                        this.show_lines("Import Settings", bundle.contents(), cx);
                        let about = if bundle.has_programs() {
                            "Scripts and extensions are programs: only from someone you trust. \
                             Esc cancels"
                        } else {
                            "What you have besides these stays. Esc cancels"
                        };
                        let all = Item::new(
                            "output:import",
                            "Bring all of this to this computer",
                            Action::Run(Command::ApplyImport),
                        )
                        .subtitle(about)
                        .kind("Import");
                        this.items.insert(0, all);
                        this.import = Some(bundle);
                    }
                    Err(err) => {
                        log::warn!("could not import settings: {err:#}");
                        this.show_lines(
                            "Import Settings",
                            vec![format!("Could not import: {err:#}")],
                            cx,
                        );
                    }
                });
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn apply_import(&mut self, cx: &mut Context<Self>) {
        let Some(bundle) = self.import.take() else {
            return;
        };
        let result = self.with_computer(cx, |computer, _| bundle.unpack(computer));
        let lines = match result {
            Ok(outcome) => {
                self.catalog.update(cx, |catalog, _| {
                    catalog.change_frecency(|frecency| {
                        for id in &outcome.pinned {
                            if !frecency.is_pinned(id) {
                                frecency.toggle_pin(id);
                            }
                        }
                    })
                });
                crate::config::reload(cx);
                crate::script_runner::reload_if_changed(cx);
                crate::plugin_host::reload_if_changed(cx);
                outcome.lines
            }
            Err(err) => vec![format!("Could not import: {err:#}")],
        };
        for line in &lines {
            log::info!("import: {line}");
        }
        self.show_lines("These are on this computer now", lines, cx);
    }

    fn with_computer<T>(
        &self,
        cx: &App,
        f: impl FnOnce(&Computer, &Catalog) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let settings =
            crate::config::path(cx).ok_or_else(|| anyhow::anyhow!("no settings folder"))?;
        let catalog = self.catalog.read(cx);
        let computer = Computer {
            settings: &settings,
            home: dirs::home_dir(),
            apps: &catalog.apps,
        };
        f(&computer, catalog)
    }

    /// Fill the rows with `lines` under `title` until the user types (like script output).
    fn show_lines(&mut self, title: &str, lines: Vec<String>, cx: &mut Context<Self>) {
        self.output = Some(title.to_string().into());
        self.panel = None;
        self.items = lines
            .into_iter()
            .enumerate()
            .map(|(i, line)| {
                Item::new(format!("output:{i}"), &line, Action::Copy(line.clone())).kind("Import")
            })
            .collect();
        self.selected = 0;
        cx.notify();
    }
}
