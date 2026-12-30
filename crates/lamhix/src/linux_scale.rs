use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::resource_manager;

const SCALE: &str = "GPUI_X11_SCALE_FACTOR";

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

pub fn forget() {
    // SAFETY: nothing runs yet beside GPUI's own threads, which wait for work.
    unsafe { std::env::remove_var(SCALE) };
}

#[derive(Clone, Copy, Debug, Default)]
struct Screen {
    pixels: u32,
    millimetres: u32,
    millimetres_high: u32,
}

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

fn chosen(gdk_scale: &str) -> Option<f32> {
    let scale = gdk_scale.parse::<u8>().ok()?;
    (1..=8).contains(&scale).then_some(scale.into())
}

fn fitting(screen: Screen) -> f32 {
    let size = (screen.millimetres, screen.millimetres_high);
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
        assert_eq!(scale(1920, 531, 299), 1.);
        assert_eq!(scale(2560, 597, 336), 1.);
        assert_eq!(scale(1920, 344, 215), 1.25);
        assert_eq!(scale(1920, 309, 174), 1.25);
        assert_eq!(scale(2880, 286, 179), 1.75);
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
