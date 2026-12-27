//! How large Lamhix is on X11.
//!
//! Programs go by `Xft.dpi`, which desktops set and people with a bare window manager set
//! themselves. Where nobody did, GPUI makes things as large as on any other screen: on a
//! laptop with small pixels Lamhix was half as large again as all else. At the usual size it
//! was too small there. So it goes half the way.

use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::resource_manager;

/// What GPUI reads the size from, before anything else.
const SCALE: &str = "GPUI_X11_SCALE_FACTOR";

/// Tell GPUI the size, where it would measure the screen. Returns whether it did: then
/// [`forget`] takes it back once GPUI has started, or every program opened from here gets it.
pub fn tell() -> bool {
    let set = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    if set(SCALE) || set("WAYLAND_DISPLAY") || !set("DISPLAY") {
        return false;
    }
    let Some(screen) = screen_without_dpi() else {
        return false;
    };
    let chosen = std::env::var("GDK_SCALE").ok().as_deref().and_then(chosen);
    let scale = chosen.unwrap_or_else(|| fitting(screen));
    log::info!("no Xft.dpi here: scale {scale} for {screen:?}");
    // SAFETY: the program has just started, with no other thread that reads the environment.
    unsafe { std::env::set_var(SCALE, scale.to_string()) };
    true
}

/// Take back what [`tell`] set.
pub fn forget() {
    // SAFETY: nothing runs yet beside GPUI's own threads, which wait for work.
    unsafe { std::env::remove_var(SCALE) };
}

/// The main monitor: how many pixels it is wide, and how many millimetres.
#[derive(Clone, Copy, Debug, Default)]
struct Screen {
    pixels: u32,
    millimetres: u32,
    millimetres_high: u32,
}

/// `None` where the desktop, or the person, says how large things are.
fn screen_without_dpi() -> Option<Screen> {
    let (x, screen) = x11rb::connect(None).ok()?;
    let known = resource_manager::new_from_default(&x).ok()?;
    if let Ok(Some(_)) = known.get_value::<f32>("Xft.dpi", "Xft.dpi") {
        return None;
    }
    let root = x11rb::connection::Connection::setup(&x).roots[screen].root;
    let monitors = x.randr_get_monitors(root, true).ok();
    let monitors = monitors.and_then(|asked| asked.reply().ok());
    let monitors = monitors.map(|reply| reply.monitors).unwrap_or_default();
    let main = monitors.iter().find(|monitor| monitor.primary);
    let screen = main.or(monitors.first()).map(|monitor| Screen {
        pixels: monitor.width.into(),
        millimetres: monitor.width_in_millimeters,
        millimetres_high: monitor.height_in_millimeters,
    });
    Some(screen.unwrap_or_default())
}

/// What those who set `GDK_SCALE` want: whole steps.
fn chosen(gdk_scale: &str) -> Option<f32> {
    let scale = gdk_scale.parse::<u8>().ok()?;
    (1..=8).contains(&scale).then_some(scale.into())
}

/// Half the way from the usual size to what the pixels of this screen ask for, in quarters
/// as on Windows.
fn fitting(screen: Screen) -> f32 {
    let size = (screen.millimetres, screen.millimetres_high);
    // Some monitors give their shape in place of their size.
    let is_shape = [(160, 90), (160, 100), (16, 9), (16, 10)].contains(&size);
    if screen.millimetres == 0 || is_shape {
        return 1.;
    }
    let dense = screen.pixels as f32 * 25.4 / screen.millimetres as f32 / 96.;
    let scale = 1. + (dense - 1.) / 2.;
    ((scale * 4.).round() / 4.).clamp(1., 3.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn larger_where_pixels_are_small() {
        let scale = |pixels, millimetres, millimetres_high| {
            fitting(Screen {
                pixels,
                millimetres,
                millimetres_high,
            })
        };
        // Monitors of 24 and 27 inches.
        assert_eq!(scale(1920, 531, 299), 1.);
        assert_eq!(scale(2560, 597, 336), 1.);
        // Laptops of 16 and 14 inches, and one with twice the pixels.
        assert_eq!(scale(1920, 344, 215), 1.25);
        assert_eq!(scale(1920, 309, 174), 1.25);
        assert_eq!(scale(2880, 286, 179), 1.75);
        // Those that don't tell.
        assert_eq!(scale(1920, 0, 0), 1.);
        assert_eq!(scale(1920, 160, 90), 1.);
    }

    #[test]
    fn gdk_scale_counts() {
        assert_eq!(chosen("2"), Some(2.));
        assert_eq!(chosen("0"), None);
        assert_eq!(chosen("large"), None);
    }
}
