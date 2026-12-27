//! How large Lamhix is on X11: as large as the other programs there.
//!
//! Programs go by `Xft.dpi`, which desktops set and people with a bare window manager set
//! themselves. Where nobody did, they keep their usual size. GPUI measures the screen then
//! instead: on a laptop with small pixels Lamhix was half as large again as all else.

use x11rb::resource_manager;

/// What GPUI reads the size from, before anything else.
const SCALE: &str = "GPUI_X11_SCALE_FACTOR";

/// Tell GPUI the size, where it would measure the screen. Returns whether it did: then
/// [`forget`] takes it back once GPUI has started, or every program opened from here gets it.
pub fn tell() -> bool {
    let set = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    if set(SCALE) || set("WAYLAND_DISPLAY") || !set("DISPLAY") || has_dpi() {
        return false;
    }
    let scale = usual(std::env::var("GDK_SCALE").ok().as_deref());
    log::info!("no Xft.dpi here: scale {scale}, as other programs");
    // SAFETY: the program has just started, with no other thread that reads the environment.
    unsafe { std::env::set_var(SCALE, scale.to_string()) };
    true
}

/// Take back what [`tell`] set.
pub fn forget() {
    // SAFETY: nothing runs yet beside GPUI's own threads, which wait for work.
    unsafe { std::env::remove_var(SCALE) };
}

/// Whether the desktop, or the person, says how large things are.
fn has_dpi() -> bool {
    let Ok((x, _)) = x11rb::connect(None) else {
        return false;
    };
    resource_manager::new_from_default(&x).is_ok_and(|known| {
        let dpi = known.get_value::<f32>("Xft.dpi", "Xft.dpi");
        dpi.is_ok_and(|dpi| dpi.is_some())
    })
}

/// The size of programs without `Xft.dpi`: whole steps, for those who set `GDK_SCALE`.
fn usual(gdk_scale: Option<&str>) -> u32 {
    gdk_scale
        .and_then(|scale| scale.parse().ok())
        .filter(|scale| (1..=8).contains(scale))
        .unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::usual;

    #[test]
    fn the_usual_size_unless_told_otherwise() {
        assert_eq!(usual(None), 1);
        assert_eq!(usual(Some("2")), 2);
        assert_eq!(usual(Some("0")), 1);
        assert_eq!(usual(Some("large")), 1);
    }
}
