//! The notification-area icon (Windows): open, rescan, start with Windows, quit.
//!
//! macOS (menu bar extra) and Linux (StatusNotifierItem) come later; there Lamhix runs
//! without one.

#[cfg(target_os = "windows")]
pub use windows_tray::{init, sync};

#[cfg(not(target_os = "windows"))]
pub fn init(_cx: &mut gpui::App) {}

/// Bring the menu's check marks in line after a change made elsewhere.
#[cfg(not(target_os = "windows"))]
pub fn sync(_cx: &mut gpui::App) {}

#[cfg(target_os = "windows")]
mod windows_tray {
    use std::time::Instant;

    use gpui::{App, Global};
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{
        Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    };

    use crate::{autostart, catalog, launcher};

    /// Keeps the icon in the notification area for as long as it lives.
    struct Tray {
        _icon: TrayIcon,
        autostart: CheckMenuItem,
    }
    impl Global for Tray {}

    enum TrayAction {
        Toggle(Instant),
        Rescan,
        Settings,
        ToggleAutostart,
        Quit,
    }

    pub fn init(cx: &mut App) {
        let open = MenuItem::with_id("open", "Open Lamhix\tAlt+Space", true, None);
        let settings = MenuItem::with_id("settings", "Settings…", true, None);
        let rescan = MenuItem::with_id("rescan", "Rescan apps", true, None);
        let autostart_item = CheckMenuItem::with_id(
            "autostart",
            "Start with Windows",
            true,
            autostart::is_enabled(),
            None,
        );
        let quit = MenuItem::with_id("quit", "Quit Lamhix", true, None);
        let menu = Menu::new();
        let built = menu.append_items(&[
            &open,
            &settings,
            &rescan,
            &PredefinedMenuItem::separator(),
            &autostart_item,
            &PredefinedMenuItem::separator(),
            &quit,
        ]);
        if let Err(err) = built {
            log::warn!("tray menu: {err}");
            return;
        }

        let icon = match Icon::from_rgba(MARK_32.to_vec(), 32, 32) {
            Ok(icon) => icon,
            Err(err) => {
                log::warn!("tray icon: {err}");
                return;
            }
        };
        let tray = match TrayIconBuilder::new()
            .with_tooltip("Lamhix: Alt+Space")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
        {
            Ok(tray) => tray,
            Err(err) => {
                log::warn!("could not add the tray icon: {err}");
                return;
            }
        };

        // Both handlers run on the tray's thread; hop to GPUI's through a channel.
        let (tx, rx) = async_channel::unbounded::<TrayAction>();
        let menu_tx = tx.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let action = match event.id.as_ref() {
                "open" => TrayAction::Toggle(Instant::now()),
                "rescan" => TrayAction::Rescan,
                "settings" => TrayAction::Settings,
                "autostart" => TrayAction::ToggleAutostart,
                "quit" => TrayAction::Quit,
                _ => return,
            };
            let _ = menu_tx.try_send(action);
        }));
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = tx.try_send(TrayAction::Toggle(Instant::now()));
            }
        }));

        cx.set_global(Tray {
            _icon: tray,
            autostart: autostart_item,
        });
        cx.spawn(async move |cx| {
            while let Ok(action) = rx.recv().await {
                cx.update(|cx| match action {
                    TrayAction::Toggle(at) => launcher::toggle(at, cx),
                    TrayAction::Settings => launcher::show_settings(cx),
                    TrayAction::Rescan => {
                        catalog::get(cx).update(cx, |_, cx| catalog::Catalog::rescan(cx))
                    }
                    TrayAction::ToggleAutostart => {
                        // The registry is the truth; the check mark follows it.
                        if let Err(err) = autostart::set_enabled(!autostart::is_enabled()) {
                            log::error!("could not change autostart: {err:#}");
                        }
                        sync(cx);
                    }
                    TrayAction::Quit => cx.quit(),
                });
            }
        })
        .detach();
    }

    /// Bring the menu's check marks in line after a change made elsewhere.
    pub fn sync(cx: &mut App) {
        if let Some(tray) = cx.try_global::<Tray>() {
            tray.autostart.set_checked(autostart::is_enabled());
        }
    }

    /// The Lamhix mark (assets/mark.svg rendered by tools/make-icons), RGBA, straight alpha.
    pub(super) const MARK_32: &[u8] = include_bytes!("../resources/tray-32.rgba");
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    #[test]
    fn icon_is_square_rgba_with_transparent_corners() {
        let icon = super::windows_tray::MARK_32;
        assert_eq!(icon.len(), 32 * 32 * 4);
        assert_eq!(icon[3], 0, "top-left corner should be transparent");
        let big_circle = (16 * 32 + 21) * 4;
        assert_eq!(icon[big_circle + 3], 255, "the big circle is opaque");
    }
}
