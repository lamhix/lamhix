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
        ToggleAutostart,
        Quit,
    }

    pub fn init(cx: &mut App) {
        let open = MenuItem::with_id("open", "Open Lamhix\tAlt+Space", true, None);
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

        let icon = match Icon::from_rgba(glance_icon(32), 32, 32) {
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

    /// The Lamhix mark, drawn in code: an eye-like glance, a blue-violet ring around a
    /// bright pupil. RGBA, straight alpha.
    pub(super) fn glance_icon(side: u32) -> Vec<u8> {
        let mut rgba = Vec::with_capacity((side * side * 4) as usize);
        let c = (side as f32 - 1.) / 2.;
        let outer = side as f32 / 2. - 0.5;
        for y in 0..side {
            for x in 0..side {
                let (dx, dy) = (x as f32 - c, y as f32 - c);
                let d = (dx * dx + dy * dy).sqrt();
                // Diagonal blue (#8ab4ff) to violet (#b18cff) gradient.
                let t = ((dx + dy) / (2. * outer) + 0.5).clamp(0., 1.);
                let lerp = |a: f32, b: f32| (a + (b - a) * t) as u8;
                let ring = (lerp(138., 177.), lerp(180., 140.), 255u8);
                let (r, g, b, a) = if d <= outer * 0.30 {
                    (255, 255, 255, 1.)
                } else if d <= outer * 0.52 {
                    (16, 17, 23, 1.)
                } else {
                    // Anti-aliased outer edge.
                    let alpha = (outer - d + 0.5).clamp(0., 1.);
                    (ring.0, ring.1, ring.2, alpha)
                };
                rgba.extend_from_slice(&[r, g, b, (a * 255.) as u8]);
            }
        }
        rgba
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    #[test]
    fn icon_is_square_rgba_with_transparent_corners() {
        let icon = super::windows_tray::glance_icon(32);
        assert_eq!(icon.len(), 32 * 32 * 4);
        assert_eq!(icon[3], 0, "top-left corner should be transparent");
        let centre = ((16 * 32 + 16) * 4) as usize;
        assert_eq!(&icon[centre..centre + 4], &[255, 255, 255, 255]);
    }
}
